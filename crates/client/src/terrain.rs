//! The ground of the planets, streamed: each planet is a cube blown up into a sphere, every face a
//! quadtree of square chunks. Near the camera the chunks split into four, finer and finer; far
//! off they merge back, down to six chunks for the whole planet. Chunks are built in the
//! background, from `mmo_protocol::terrain`, so no frame waits on them.
//!
//! A chunk is shown once it is built; until all four children of a chunk are, the chunk itself
//! stays in their place, so the ground never shows a hole. Skirts hang from every chunk's edges to
//! hide the cracks where a finer chunk meets a coarser one.
//!
//! Chunks are placed like everything else in space, from a 64-bit place ([`WorldPos`]): the planet's
//! centre plus the chunk's centre turned with the planet. Their vertices are relative to that
//! centre, small enough for 32-bit floats to keep to the centimetre.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::math::{DQuat, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::PlanetKind;
use mmo_protocol::terrain::{Terrain, noise};

use crate::sky::MainCamera;
use crate::space::{Origin, Step, WorldPos, v3};
use crate::system::{PlanetBody, planet_spin};
use crate::{InGame, Screen, Session};

/// Quads along a chunk's side.
const QUADS: u32 = 32;
/// A chunk splits when the camera is nearer than this many times its width; it merges back
/// beyond the second figure (the gap keeps it from flickering between the two).
const SPLIT: f64 = 2.4;
const MERGE: f64 = 2.8;
/// The finest spacing between vertices, metres: the quadtree goes no deeper.
const FINEST: f64 = 12.0;
/// Chunks being built at once, at most.
const IN_FLIGHT: usize = 24;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (stream_ground, place_chunks)
                .chain()
                .in_set(Step::Late)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// A planet's ground: its shape, and the chunks built or being built.
#[derive(Component)]
pub struct Ground {
    pub terrain: Terrain,
    material: Handle<StandardMaterial>,
    deepest: u8,
    chunks: HashMap<Node, Slot>,
    /// The chunks the quadtree held last time, split or not.
    tree: HashSet<Node>,
}

impl Ground {
    pub fn new(terrain: Terrain, material: Handle<StandardMaterial>) -> Self {
        // Deep enough that the finest chunks have vertices about FINEST apart.
        let face = terrain.radius * std::f64::consts::FRAC_PI_2;
        let deepest = (face / (QUADS as f64 * FINEST))
            .log2()
            .ceil()
            .clamp(0.0, 20.0) as u8;
        Self {
            terrain,
            material,
            deepest,
            chunks: HashMap::new(),
            tree: HashSet::new(),
        }
    }

    /// The height of what is underfoot in direction `dir` (in the planet's own frame).
    #[allow(dead_code)] // For landing, with the ship.
    pub fn height(&self, dir: DVec3) -> f64 {
        self.terrain.height(v3(dir.normalize()))
    }
}

enum Slot {
    Building(Task<ChunkMesh>),
    Ready(Entity),
}

/// One square of a cube's face, at a level of the quadtree: level 0 is the whole face.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Node {
    face: u8,
    level: u8,
    x: u32,
    y: u32,
}

/// The faces of the cube: outward normal, then the two axes across it (their cross product is the
/// normal, so triangles laid along them face out).
const FACES: [(DVec3, DVec3, DVec3); 6] = [
    (DVec3::X, DVec3::NEG_Z, DVec3::Y),
    (DVec3::NEG_X, DVec3::Z, DVec3::Y),
    (DVec3::Y, DVec3::X, DVec3::NEG_Z),
    (DVec3::NEG_Y, DVec3::X, DVec3::Z),
    (DVec3::Z, DVec3::X, DVec3::Y),
    (DVec3::NEG_Z, DVec3::NEG_X, DVec3::Y),
];

impl Node {
    fn roots() -> impl Iterator<Item = Node> {
        (0..6).map(|face| Node {
            face,
            level: 0,
            x: 0,
            y: 0,
        })
    }

    fn children(self) -> [Node; 4] {
        let child = |dx, dy| Node {
            face: self.face,
            level: self.level + 1,
            x: self.x * 2 + dx,
            y: self.y * 2 + dy,
        };
        [child(0, 0), child(1, 0), child(0, 1), child(1, 1)]
    }

    fn parent(self) -> Option<Node> {
        (self.level > 0).then(|| Node {
            face: self.face,
            level: self.level - 1,
            x: self.x / 2,
            y: self.y / 2,
        })
    }

    /// The direction from the planet's centre through a point of the chunk, `i` and `j` counted
    /// in quads from its corner (they may stray past its edges).
    fn direction(self, i: f64, j: f64) -> DVec3 {
        let (normal, u, v) = FACES[self.face as usize];
        let size = 2.0 / (1u64 << self.level) as f64;
        let s = -1.0 + (self.x as f64 + i / QUADS as f64) * size;
        let t = -1.0 + (self.y as f64 + j / QUADS as f64) * size;
        // Warped so the chunks are of about the same size all over the sphere, not crowded at the
        // cube's corners.
        let warp = |a: f64| (a * std::f64::consts::FRAC_PI_4).tan();
        (normal + u * warp(s) + v * warp(t)).normalize()
    }

    /// About how wide the chunk is on the ground, metres.
    fn width(self, radius: f64) -> f64 {
        radius * std::f64::consts::FRAC_PI_2 / (1u64 << self.level) as f64
    }
}

/// A chunk's mesh, as built in the background.
struct ChunkMesh {
    /// Its centre, from the planet's, in the planet's own frame.
    center: DVec3,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// A chunk on screen.
#[derive(Component)]
pub struct Chunk {
    planet: Entity,
    center: DVec3,
}

/// Builds a chunk: its ground sampled on a grid one quad wider all round than the chunk (the ring
/// outside gives the edge normals, so they match the neighbours'), coloured, with its skirts.
fn build_chunk(terrain: Terrain, node: Node) -> ChunkMesh {
    let n = QUADS as usize;
    let side = n + 3;
    let mut ground = Vec::with_capacity(side * side);
    let mut directions = Vec::with_capacity(side * side);
    let mut elevations = Vec::with_capacity(side * side);
    for j in 0..side {
        for i in 0..side {
            let dir = node.direction(i as f64 - 1.0, j as f64 - 1.0);
            let elevation = terrain.elevation(v3(dir));
            let height = if terrain.ocean {
                elevation.max(0.0)
            } else {
                elevation
            };
            ground.push(dir * (terrain.radius + height));
            directions.push(dir);
            elevations.push(elevation);
        }
    }
    let at = |i: usize, j: usize| (j + 1) * side + (i + 1);
    let center = ground[at(n / 2, n / 2)];

    let count = (n + 1) * (n + 1) + 4 * (n + 1);
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    for j in 0..=n {
        for i in 0..=n {
            let k = at(i, j);
            let across = ground[k + 1] - ground[k - 1];
            let up = ground[k + side] - ground[k - side];
            let normal = across.cross(up).normalize_or(directions[k]);
            positions.push((ground[k] - center).as_vec3().to_array());
            normals.push(normal.as_vec3().to_array());
            let slope = normal.dot(directions[k]);
            colors.push(ground_color(&terrain, directions[k], elevations[k], slope));
        }
    }

    let row = n as u32 + 1;
    let mut indices = Vec::with_capacity(n * n * 6 + 4 * n * 6);
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * row + i;
            indices.extend_from_slice(&[a, a + 1, a + row + 1, a, a + row + 1, a + row]);
        }
    }

    // Skirts: each edge copied, hung below the ground, and joined to it. Deep enough to cover the
    // step to a coarser neighbour.
    let drop = node.width(terrain.radius) / QUADS as f64 * 3.0 + 30.0;
    let edges: [Vec<u32>; 4] = [
        (0..row).collect(),
        (0..row).map(|i| n as u32 * row + i).collect(),
        (0..row).map(|j| j * row).collect(),
        (0..row).map(|j| j * row + n as u32).collect(),
    ];
    for edge in edges {
        let first = positions.len() as u32;
        for &v in &edge {
            let (i, j) = ((v % row) as usize, (v / row) as usize);
            let k = at(i, j);
            positions.push(
                (ground[k] - directions[k] * drop - center)
                    .as_vec3()
                    .to_array(),
            );
            normals.push(normals[v as usize]);
            colors.push(colors[v as usize]);
        }
        for w in 0..edge.len() as u32 - 1 {
            let (top, next) = (edge[w as usize], edge[w as usize + 1]);
            let (low, low_next) = (first + w, first + w + 1);
            indices.extend_from_slice(&[top, low, low_next, top, low_next, next]);
        }
    }

    ChunkMesh {
        center,
        positions,
        normals,
        colors,
        indices,
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn band(x: f64, low: f64, high: f64) -> f32 {
    ((x - low) / (high - low)).clamp(0.0, 1.0) as f32
}

/// The colour of the ground (linear RGB): by what the world is, how high, how steep (`slope`
/// is 1 on the flat, less on a slope) and how near a pole.
fn ground_color(terrain: &Terrain, dir: DVec3, elevation: f64, slope: f64) -> [f32; 4] {
    let h = elevation / terrain.relief;
    let polar = dir.y.abs();
    let steep = band(slope, 0.93, 0.75);
    let c = match terrain.kind {
        PlanetKind::Viable => {
            if elevation < 0.0 {
                mix([0.02, 0.16, 0.24], [0.005, 0.03, 0.12], band(-h, 0.0, 0.25))
            } else {
                let sand = [0.55, 0.48, 0.3];
                let grass = [0.05, 0.16, 0.035];
                let forest = [0.025, 0.09, 0.025];
                let dry = [0.24, 0.2, 0.11];
                let rock = [0.18, 0.16, 0.14];
                let snow = [0.85, 0.88, 0.92];
                // Rain falls unevenly: wide wet and dry regions, forests and steppes in patches.
                let wet = patches(terrain.seed ^ 0x5EED, dir, 30.0)
                    + patches(terrain.seed ^ 0xF0E5, dir, 180.0) * 0.6;
                let mut c = mix(sand, grass, band(elevation, 15.0, 80.0));
                c = mix(
                    c,
                    forest,
                    band(wet, -0.1, 0.15) * (1.0 - band(polar, 0.5, 0.7)),
                );
                c = mix(c, dry, band(-wet, 0.0, 0.3).max(band(h, 0.25, 0.45)));
                c = mix(c, rock, steep.max(band(h, 0.45, 0.6)));
                let snow_line = 0.75 - 0.7 * polar * polar;
                mix(
                    c,
                    snow,
                    band(h, snow_line, snow_line + 0.08) * (1.0 - steep * 0.6),
                )
            }
        }
        PlanetKind::Rocky => {
            let low = [0.17, 0.13, 0.1];
            let high = [0.5, 0.43, 0.36];
            let c = mix(low, high, band(h, -0.6, 0.7));
            let c = mix(
                c,
                [0.36, 0.2, 0.12],
                band(patches(terrain.seed ^ 0x0C4E, dir, 12.0), 0.1, 0.4),
            );
            mix(c, [0.12, 0.1, 0.09], steep)
        }
        PlanetKind::Molten => {
            let basalt = [0.06, 0.05, 0.045];
            let lava = [1.0, 0.32, 0.04];
            let c = mix(lava, basalt, band(h, -0.45, -0.25));
            mix(c, [0.03, 0.025, 0.02], steep)
        }
        PlanetKind::Ice => {
            let c = mix([0.45, 0.6, 0.75], [0.85, 0.9, 0.95], band(h, -0.5, 0.4));
            mix(c, [0.3, 0.42, 0.55], steep)
        }
        PlanetKind::GasGiant => [0.5, 0.5, 0.5],
    };
    // A fine grain of light and shade, so even a plain is not one flat colour.
    let grain = 1.0
        + patches(terrain.seed ^ 0x6EA1, dir, 900.0) as f32 * 0.3
        + patches(terrain.seed ^ 0x6EA2, dir, 4_000.0) as f32 * 0.3;
    [c[0] * grain, c[1] * grain, c[2] * grain, 1.0]
}

/// Smooth patches over the sphere, about -0.5 to 0.5, `scale` across a whole planet.
fn patches(seed: u64, dir: DVec3, scale: f64) -> f64 {
    noise(seed, v3(dir * scale)) * 0.5 + noise(seed.wrapping_add(1), v3(dir * scale * 2.7)) * 0.25
}

fn to_mesh(chunk: &mut ChunkMesh) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        std::mem::take(&mut chunk.positions),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, std::mem::take(&mut chunk.normals))
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, std::mem::take(&mut chunk.colors))
    .with_inserted_indices(Indices::U32(std::mem::take(&mut chunk.indices)))
}

/// The chunks the camera wants: split where it is near, merged where it is far.
fn wanted(
    node: Node,
    camera: DVec3,
    radius: f64,
    deepest: u8,
    before: &HashSet<Node>,
    tree: &mut HashSet<Node>,
) {
    tree.insert(node);
    if node.level >= deepest {
        return;
    }
    let distance = camera.distance(node.direction(QUADS as f64 / 2.0, QUADS as f64 / 2.0) * radius);
    let was_split = before.contains(&node.children()[0]);
    let reach = if was_split { MERGE } else { SPLIT };
    if distance < reach * node.width(radius) {
        for child in node.children() {
            wanted(child, camera, radius, deepest, before, tree);
        }
    }
}

/// What to show for `node`: itself or finer chunks under it, all built; `None` when neither it
/// nor a full cover of finer chunks is ready yet.
fn shown(
    node: Node,
    tree: &HashSet<Node>,
    chunks: &HashMap<Node, Slot>,
    out: &mut Vec<Entity>,
) -> bool {
    let ready = match chunks.get(&node) {
        Some(Slot::Ready(entity)) => Some(*entity),
        _ => None,
    };
    let split = tree.contains(&node.children()[0]);
    if split {
        let mark = out.len();
        if node
            .children()
            .iter()
            .all(|child| shown(*child, tree, chunks, out))
        {
            return true;
        }
        out.truncate(mark);
    }
    match ready {
        Some(entity) => {
            out.push(entity);
            true
        }
        None => false,
    }
}

/// Where the camera is from a planet's centre, in the planet's own (turning) frame.
fn camera_in_planet(camera: DVec3, planet: DVec3, spin: DQuat) -> DVec3 {
    spin.inverse() * (camera - planet)
}

#[allow(clippy::too_many_arguments)]
fn stream_ground(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    origin: Res<Origin>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, With<MainCamera>>,
    mut planets: Query<(Entity, &PlanetBody, &WorldPos, &mut Ground)>,
    mut visibility: Query<&mut Visibility, With<Chunk>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let camera_at = origin.0 + camera.translation().as_dvec3();
    let now = session.universe_time(&time);
    let pool = AsyncComputeTaskPool::get();
    let mut in_flight = planets
        .iter()
        .map(|(.., g)| {
            g.chunks
                .values()
                .filter(|s| matches!(s, Slot::Building(_)))
                .count()
        })
        .sum::<usize>();

    for (planet, body, at, mut ground) in &mut planets {
        let spin = planet_spin(&body.0, now);
        let local = camera_in_planet(camera_at, at.0, spin);
        let radius = ground.terrain.radius;

        let mut tree = HashSet::new();
        for root in Node::roots() {
            wanted(root, local, radius, ground.deepest, &ground.tree, &mut tree);
        }

        // Chunks no longer wanted are dropped (and their building with them).
        let ground = &mut *ground;
        ground.chunks.retain(|node, slot| {
            let keep = tree.contains(node);
            if !keep && let Slot::Ready(entity) = slot {
                commands.entity(*entity).despawn();
            }
            keep
        });

        // Chunks built since last time are spawned, hidden until shown.
        for slot in ground.chunks.values_mut() {
            let Slot::Building(task) = slot else {
                continue;
            };
            if !task.is_finished() {
                continue;
            }
            let mut chunk = block_on(&mut *task);
            in_flight -= 1;
            let mesh = meshes.add(to_mesh(&mut chunk));
            let entity = commands
                .spawn((
                    InGame,
                    crate::system::SystemThing,
                    Chunk {
                        planet,
                        center: chunk.center,
                    },
                    Mesh3d(mesh),
                    MeshMaterial3d(ground.material.clone()),
                    WorldPos(at.0 + spin * chunk.center),
                    Transform::from_rotation(spin.as_quat()),
                    Visibility::Hidden,
                ))
                .id();
            *slot = Slot::Ready(entity);
        }

        // Missing chunks are started, coarse ones first, then the nearest.
        let mut missing: Vec<Node> = tree
            .iter()
            .filter(|node| !ground.chunks.contains_key(node))
            .copied()
            .collect();
        missing.sort_by(|a, b| {
            a.level.cmp(&b.level).then_with(|| {
                let da = local.distance_squared(a.direction(16.0, 16.0) * radius);
                let db = local.distance_squared(b.direction(16.0, 16.0) * radius);
                da.total_cmp(&db)
            })
        });
        for node in missing {
            if in_flight >= IN_FLIGHT {
                break;
            }
            // A chunk waits for its parent: a coarse cover first, then finer.
            if let Some(parent) = node.parent()
                && !matches!(ground.chunks.get(&parent), Some(Slot::Ready(_)))
            {
                continue;
            }
            let terrain = ground.terrain;
            ground.chunks.insert(
                node,
                Slot::Building(pool.spawn(async move { build_chunk(terrain, node) })),
            );
            in_flight += 1;
        }

        // What is shown: the wanted chunks where built, their parents in their place where not.
        let mut show = Vec::new();
        for root in Node::roots() {
            shown(root, &tree, &ground.chunks, &mut show);
        }
        let show: HashSet<Entity> = show.into_iter().collect();
        for slot in ground.chunks.values() {
            if let Slot::Ready(entity) = slot
                && let Ok(mut v) = visibility.get_mut(*entity)
            {
                let wanted = if show.contains(entity) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                v.set_if_neq(wanted);
            }
        }
        ground.tree = tree;
    }
}

/// Chunks ride with their planet, turning with it.
fn place_chunks(
    time: Res<Time>,
    session: Res<Session>,
    planets: Query<(&PlanetBody, &WorldPos), Without<Chunk>>,
    mut chunks: Query<(&Chunk, &mut WorldPos, &mut Transform)>,
) {
    let now = session.universe_time(&time);
    for (chunk, mut position, mut transform) in &mut chunks {
        let Ok((body, at)) = planets.get(chunk.planet) else {
            continue;
        };
        let spin = planet_spin(&body.0, now);
        position.0 = at.0 + spin * chunk.center;
        transform.rotation = spin.as_quat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::procgen::home_system;

    fn viable() -> Terrain {
        let system = home_system(1234, 0);
        let planet = system
            .planets
            .iter()
            .find(|p| p.kind == PlanetKind::Viable)
            .unwrap();
        Terrain::of(planet).unwrap()
    }

    #[test]
    fn neighbouring_chunks_meet_edge_to_edge() {
        let terrain = viable();
        let left = Node {
            face: 4,
            level: 5,
            x: 10,
            y: 7,
        };
        let right = Node { x: 11, ..left };
        let a = build_chunk(terrain, left);
        let b = build_chunk(terrain, right);
        let row = QUADS as usize + 1;
        for j in 0..row {
            let on_a = a.center + Vec3::from(a.positions[j * row + QUADS as usize]).as_dvec3();
            let on_b = b.center + Vec3::from(b.positions[j * row]).as_dvec3();
            assert!(on_a.distance(on_b) < 0.05, "{}", on_a.distance(on_b));
            let na = Vec3::from(a.normals[j * row + QUADS as usize]);
            let nb = Vec3::from(b.normals[j * row]);
            assert!(na.dot(nb) > 0.999);
        }
    }

    #[test]
    fn faces_meet_at_their_edges_and_triangles_face_out() {
        // The six faces cover the sphere: the corner directions of neighbouring faces agree.
        let corners: Vec<DVec3> = Node::roots()
            .flat_map(|n| {
                [(0.0, 0.0), (32.0, 0.0), (0.0, 32.0), (32.0, 32.0)].map(|(i, j)| n.direction(i, j))
            })
            .collect();
        for c in &corners {
            let same = corners.iter().filter(|d| d.distance(*c) < 1e-9).count();
            assert_eq!(same, 3, "a cube's corner is shared by three faces");
        }
        let terrain = viable();
        for root in Node::roots() {
            let chunk = build_chunk(terrain, root);
            let p = |k: u32| chunk.center + Vec3::from(chunk.positions[k as usize]).as_dvec3();
            let [a, b, c] = [chunk.indices[0], chunk.indices[1], chunk.indices[2]].map(p);
            assert!((b - a).cross(c - a).dot(a) > 0.0, "face {}", root.face);
        }
    }

    #[test]
    fn the_quadtree_is_fine_near_the_camera_and_coarse_far_away() {
        let terrain = viable();
        let deepest = Ground::new(terrain, Handle::default()).deepest;
        let camera = DVec3::Y * (terrain.radius + 20_000.0);
        let mut tree = HashSet::new();
        for root in Node::roots() {
            wanted(
                root,
                camera,
                terrain.radius,
                deepest,
                &HashSet::new(),
                &mut tree,
            );
        }
        let leaves: Vec<&Node> = tree
            .iter()
            .filter(|n| !tree.contains(&n.children()[0]))
            .collect();
        let finest = leaves.iter().map(|n| n.level).max().unwrap();
        assert!(finest >= 9, "finest level {finest}");
        assert!(leaves.len() < 600, "{} chunks", leaves.len());
        let far = DVec3::Y * terrain.radius * 50.0;
        let mut tree = HashSet::new();
        for root in Node::roots() {
            wanted(
                root,
                far,
                terrain.radius,
                deepest,
                &HashSet::new(),
                &mut tree,
            );
        }
        assert_eq!(tree.len(), 6);
    }
}
