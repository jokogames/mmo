//! The ground of the planets and the moons, made of voxels, streamed: each body is a cube blown up
//! into a sphere, every face a quadtree of square chunks of [`CHUNK`] by [`CHUNK`] columns of
//! blocks. Near the camera the chunks split into four, their blocks half as big, down to half a
//! metre; far off they merge back, down to six chunks for a whole world. Nothing of it is kept:
//! chunks are built in the background from the body's seed (`mmo_protocol::terrain`) when the
//! camera comes near, and dropped when it goes.
//!
//! A chunk is shown once it is built; until all four children of a chunk are, the chunk itself
//! stays in their place, so the ground never shows a hole. The columns along a chunk's edges go
//! down a few blocks, to close the steps where a finer chunk meets a coarser one.
//!
//! Chunks are placed like everything else in space, from a 64-bit place ([`WorldPos`]): the body's
//! centre plus the chunk's centre turned with the body. Their vertices are relative to that
//! centre, small enough for 32-bit floats to keep to the centimetre.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::math::{DQuat, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::PlanetKind;
use mmo_protocol::nav::{Body, Frame, Site, Way};
use mmo_protocol::terrain::{CHUNK, Terrain, face_direction, noise};

use crate::graphics::Graphics;
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Focus, Origin, Step, WorldPos, dvec, v3};
use crate::{InGame, Screen, Session};

/// A chunk splits when the camera is nearer than some times its width (`Graphics::ground_split`); it
/// merges back this much beyond (the gap keeps it from flickering between the two).
const MERGE: f64 = 0.3;
/// Frames before a new chunk takes the place of a coarser one: its mesh is on the GPU by then.
const SETTLE: u32 = 3;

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

/// A body's ground: its shape, and the chunks built or being built.
#[derive(Component)]
pub struct Ground {
    body: Body,
    pub terrain: Terrain,
    material: Handle<StandardMaterial>,
    deepest: u8,
    chunks: HashMap<Node, Slot>,
    /// The chunks the quadtree held last time, split or not.
    tree: HashSet<Node>,
}

impl Ground {
    pub fn new(body: Body, terrain: Terrain, material: Handle<StandardMaterial>) -> Self {
        Self {
            body,
            terrain,
            material,
            deepest: terrain.deepest(),
            chunks: HashMap::new(),
            tree: HashSet::new(),
        }
    }
}

enum Slot {
    Building(Task<ChunkMesh>),
    /// On the GPU, and for how many frames.
    Ready(Entity, u32),
}

/// One square of a cube's face, at a level of the quadtree: level 0 is the whole face.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Node {
    face: u8,
    level: u8,
    x: u32,
    y: u32,
}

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

    /// The direction from the body's centre through a point of the chunk, `i` and `j` counted in
    /// columns from its corner (they may stray past its edges).
    fn direction(self, i: f64, j: f64) -> DVec3 {
        let size = 2.0 / (1u64 << self.level) as f64;
        let s = -1.0 + (self.x as f64 + i / CHUNK as f64) * size;
        let t = -1.0 + (self.y as f64 + j / CHUNK as f64) * size;
        dvec(face_direction(self.face, s, t))
    }

    /// The direction through its middle.
    fn middle(self) -> DVec3 {
        self.direction(CHUNK as f64 / 2.0, CHUNK as f64 / 2.0)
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

/// How much higher the relief is drawn on a chunk of a level: far off, where a chunk's columns are
/// tens of kilometres wide, the ranges are raised for the world's relief to be seen from space;
/// near the ground, as it is.
fn lift(level: u8) -> f64 {
    match level {
        0 => 24.0,
        1 => 16.0,
        2 => 10.0,
        3 => 6.0,
        4 => 3.5,
        5 => 2.0,
        6 => 1.4,
        _ => 1.0,
    }
}

/// Builds a chunk: the columns of its blocks, coloured: the top of each, and its sides where the
/// next column is lower.
fn build_chunk(terrain: Terrain, node: Node) -> ChunkMesh {
    let n = CHUNK as usize;
    let side = n + 2;
    let block = terrain.block(node.level);
    // The columns, and one more all round: how high each one's top is, and its ground.
    let mut columns = Vec::with_capacity(side * side);
    for j in 0..side {
        for i in 0..side {
            let column = |k: u32, i: usize| i64::from(k * CHUNK) + i as i64 - 1;
            let (dir, top, ground) =
                terrain.column(node.level, node.face, column(node.x, i), column(node.y, j));
            let lifted = lift(node.level);
            columns.push((dvec(dir), top * lifted, ground));
        }
    }
    let at = |i: usize, j: usize| (j + 1) * side + i + 1;
    // The corners between columns.
    let corners: Vec<DVec3> = (0..=n)
        .flat_map(|j| (0..=n).map(move |i| (i, j)))
        .map(|(i, j)| node.direction(i as f64, j as f64))
        .collect();
    let corner = |i: usize, j: usize| corners[j * (n + 1) + i];
    let (middle, height, _) = columns[at(n / 2, n / 2)];
    let center = middle * (terrain.radius + height);

    let mut mesh = ChunkMesh {
        center,
        positions: Vec::with_capacity(n * n * 5),
        normals: Vec::with_capacity(n * n * 5),
        colors: Vec::with_capacity(n * n * 5),
        indices: Vec::with_capacity(n * n * 8),
    };
    let mut quad = |corners: [DVec3; 4], normal: DVec3, color: [f32; 4]| {
        let first = mesh.positions.len() as u32;
        for p in corners {
            mesh.positions.push((p - center).as_vec3().to_array());
            mesh.normals.push(normal.as_vec3().to_array());
            mesh.colors.push(color);
        }
        mesh.indices
            .extend([0, 1, 2, 0, 2, 3].map(|k: u32| first + k));
    };
    let spacing = node.width(terrain.radius) / n as f64;
    for j in 0..n {
        for i in 0..n {
            let k = at(i, j);
            let (dir, top, ground) = columns[k];
            let across = (columns[k + 1].2 - columns[k - 1].2) / (2.0 * spacing);
            let up = (columns[k + side].2 - columns[k - side].2) / (2.0 * spacing);
            let slope = 1.0 / (1.0 + across * across + up * up).sqrt();
            let mut color = ground_color(&terrain, dir, ground, slope);
            // Each block a shade of its own.
            let cell = IVec3::new(
                (node.x * CHUNK) as i32 + i as i32,
                (node.y * CHUNK) as i32 + j as i32,
                i32::from(node.face),
            );
            let shade = 0.93 + (crate::voxel::hash(cell, 7) % 1_000) as f32 * 0.00014;
            for c in &mut color[..3] {
                *c *= shade;
            }
            // Counter-clockwise seen from outside.
            let around = [
                corner(i, j),
                corner(i + 1, j),
                corner(i + 1, j + 1),
                corner(i, j + 1),
            ];
            let high = terrain.radius + top;
            // Far off, the tops are lit as the slope they make together, for the relief to be
            // seen from space; near, each block is flat.
            let lit = if node.level < 6 {
                let along = (around[1] - around[0]).normalize_or_zero();
                let side_way = (around[3] - around[0]).normalize_or_zero();
                let di = (columns[k + 1].1 - columns[k - 1].1) / (2.0 * spacing);
                let dj = (columns[k + side].1 - columns[k - side].1) / (2.0 * spacing);
                let slope = (dir - along * di - side_way * dj).normalize_or(dir);
                let near = f64::from(node.level) / 6.0;
                (slope * (1.0 - near) + dir * near).normalize_or(dir)
            } else {
                dir
            };
            quad(around.map(|c| c * high), lit, color);
            // Its sides, each with the column next to it, down to that one's top. At the chunk's
            // edge, a skirt goes on below, deeper than any step to a coarser neighbour: lit as the
            // ground on top, for the seam not to be seen.
            let sides = [
                (0, 1, k - side, j == 0),
                (1, 2, k + 1, i == n - 1),
                (2, 3, k + side, j == n - 1),
                (3, 0, k - 1, i == 0),
            ];
            let dark = [color[0] * 0.82, color[1] * 0.82, color[2] * 0.82, 1.0];
            for (a, b, next, edge) in sides {
                let (_, low, _) = columns[next];
                let (a, b) = (around[a], around[b]);
                let level = |h: f64| terrain.radius + h;
                let low = low.min(top);
                if low < top {
                    let out = (b - a).cross(dir).normalize_or(dir);
                    let low = level(low);
                    quad([a * low, b * low, b * high, a * high], out, dark);
                }
                if edge {
                    let (low, deep) = (level(low), level(low - 3.0 * block));
                    quad([a * deep, b * deep, b * low, a * low], dir, color);
                }
            }
        }
    }
    mesh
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
            // In the world's own colour: darker in the lowlands, rusty in places.
            let of = |k: f32| terrain.tint.map(|c| (c * k).min(0.9));
            let c = mix(of(0.5), of(1.35), band(h, -0.6, 0.7));
            let rust = mix(of(1.0), [0.36, 0.2, 0.12], 0.45);
            let c = mix(
                c,
                rust,
                band(patches(terrain.seed ^ 0x0C4E, dir, 12.0), 0.1, 0.4),
            );
            mix(c, of(0.36), steep)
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
        // Bands of clouds along its parallels, waving.
        PlanetKind::GasGiant => {
            let wave = patches(terrain.seed ^ 0xBA5D, dir, 5.0) * 0.22;
            let y = (dir.y + wave) * 11.0;
            let bands = 0.5 + 0.35 * y.sin() + 0.15 * (y * 2.7 + 1.0).sin();
            let of = |k: f32| terrain.tint.map(|c| (c * k).min(0.95));
            mix(of(0.72), of(1.2), bands as f32)
        }
    };
    // A fine grain of light and shade, so even a plain is not one flat colour.
    let grain = 1.0
        + patches(terrain.seed ^ 0x6EA1, dir, 900.0) as f32 * 0.3
        + patches(terrain.seed ^ 0x6EA2, dir, 4_000.0) as f32 * 0.3
        + patches(terrain.seed ^ 0x6EA3, dir, terrain.radius / 60.0) as f32 * 0.3;
    [c[0] * grain, c[1] * grain, c[2] * grain, 1.0]
}

/// Smooth patches over the sphere, about -0.5 to 0.5, `scale` across a whole planet.
fn patches(seed: u64, dir: DVec3, scale: f64) -> f64 {
    noise(seed, v3(dir * scale)) * 0.5 + noise(seed.wrapping_add(1), v3(dir * scale * 2.7)) * 0.25
}

fn to_mesh(chunk: &mut ChunkMesh) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        std::mem::take(&mut chunk.positions),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, std::mem::take(&mut chunk.normals))
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, std::mem::take(&mut chunk.colors))
    .with_inserted_indices(Indices::U32(std::mem::take(&mut chunk.indices)))
}

/// Where the camera is from a body's centre, to choose the chunks: in the body's own frame, how far
/// it sees.
struct Eye {
    /// Brought down to the mean radius plus its height over the ground there.
    at: DVec3,
    /// The angle, seen from the body's centre, beyond which its ground is below the horizon.
    horizon: f64,
}

impl Eye {
    fn new(terrain: &Terrain, camera: DVec3) -> Self {
        let up = camera.normalize_or(DVec3::Y);
        let far = camera.length();
        let radius = terrain.radius;
        // How high over the ground there, when that matters.
        let high = if far < radius * 1.2 {
            far - radius - terrain.height(v3(up))
        } else {
            far - radius
        };
        let low = radius - terrain.max_height();
        let horizon =
            (low / far.max(low)).acos() + (low / (radius + terrain.max_height())).min(1.0).acos();
        Eye {
            at: up * (radius + high.max(1.0)),
            horizon,
        }
    }
}

/// The chunks the camera wants: split where it is near, merged where it is far or where the body
/// itself hides them.
fn wanted(
    node: Node,
    eyes: &[Eye],
    radius: f64,
    deepest: u8,
    split: f64,
    before: &HashSet<Node>,
    tree: &mut HashSet<Node>,
) {
    tree.insert(node);
    if node.level >= deepest {
        return;
    }
    let middle = node.middle();
    let width = node.width(radius);
    let was_split = before.contains(&node.children()[0]);
    let reach = split + if was_split { MERGE } else { 0.0 };
    let splits = eyes.iter().any(|eye| {
        eye.at.distance(middle * radius) < reach * width
            && eye.at.angle_between(middle) < eye.horizon + width / radius
    });
    if splits {
        for child in node.children() {
            wanted(child, eyes, radius, deepest, split, before, tree);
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
        Some(Slot::Ready(entity, age)) if *age >= SETTLE => Some(*entity),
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
    cosmos: Res<Cosmos>,
    (origin, focus, graphics): (Res<Origin>, Res<Focus>, Res<Graphics>),
    places: Query<&WorldPos, Without<Ground>>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, With<MainCamera>>,
    flown: Query<&Ship, With<Helmed>>,
    mut planets: Query<(Entity, &WorldPos, &mut Ground)>,
    mut visibility: Query<&mut Visibility, With<Chunk>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    // (The scene as it was last drawn is around the focus, which has moved on since, as the bodies
    // have: both now.)
    let around = focus
        .0
        .and_then(|e| places.get(e).ok())
        .map_or(origin.0, |at| at.0);
    let camera_at = around + camera.translation().as_dvec3();
    let now = session.universe_time(&time);
    let landing = flown.single().ok().and_then(|ship| match ship.warp?.way {
        Way::Land { site } => Some(site),
        _ => None,
    });
    let split = graphics.ground_split();
    let (most_building, most_new) = graphics.ground_speed();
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

    let mut new = 0;
    for (planet, at, mut ground) in &mut planets {
        let spin = spin_of(&cosmos, ground.body, now);
        let local = camera_in_planet(camera_at, at.0, spin);
        let radius = ground.terrain.radius;

        let mut eyes = vec![Eye::new(&ground.terrain, local)];
        // Where the player's ship is about to land, the ground is made ready on the way down.
        if let Some(site) = landing
            && let Frame::Ground { body, .. } = site
            && let Some((_, body, _)) = cosmos.nav.body(body)
            && body == ground.body
        {
            let down = dvec(Site::new(ground.terrain, site).up());
            let top = radius + ground.terrain.top(v3(down)) + 4.0;
            eyes.push(Eye::new(&ground.terrain, down * top));
        }
        let mut tree = HashSet::new();
        for root in Node::roots() {
            wanted(
                root,
                &eyes,
                radius,
                ground.deepest,
                split,
                &ground.tree,
                &mut tree,
            );
        }

        // Chunks no longer wanted are dropped (and their building with them).
        let ground = &mut *ground;
        ground.chunks.retain(|node, slot| {
            let keep = tree.contains(node);
            if !keep && let Slot::Ready(entity, _) = slot {
                commands.entity(*entity).despawn();
            }
            keep
        });

        // Chunks built since last time are spawned, hidden until shown.
        for (node, slot) in &mut ground.chunks {
            let task = match slot {
                Slot::Building(task) => task,
                Slot::Ready(_, age) => {
                    *age = age.saturating_add(1);
                    continue;
                }
            };
            if new == most_new || !task.is_finished() {
                continue;
            }
            new += 1;
            let mut chunk = block_on(&mut *task);
            in_flight -= 1;
            let mesh = meshes.add(to_mesh(&mut chunk));
            let mut entity = commands.spawn((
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
            ));
            if node.level + graphics.ground_shadows() <= ground.deepest {
                entity.insert(bevy::light::NotShadowCaster);
            }
            *slot = Slot::Ready(entity.id(), 0);
        }

        // Missing chunks are started, coarse ones first, then the nearest.
        let mut missing: Vec<Node> = tree
            .iter()
            .filter(|node| !ground.chunks.contains_key(node))
            .copied()
            .collect();
        missing.sort_by(|a, b| {
            a.level.cmp(&b.level).then_with(|| {
                let far = |n: &Node| {
                    let at = n.middle() * radius;
                    eyes.iter()
                        .map(|eye| eye.at.distance_squared(at))
                        .fold(f64::INFINITY, f64::min)
                };
                far(a).total_cmp(&far(b))
            })
        });
        for node in missing {
            if in_flight >= most_building {
                break;
            }
            // A chunk waits for its parent: a coarse cover first, then finer.
            if let Some(parent) = node.parent()
                && !matches!(ground.chunks.get(&parent), Some(Slot::Ready(..)))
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
            if let Slot::Ready(entity, _) = slot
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

/// How far a body of the system shown has turned on itself: in 64 bits, as its ground is placed by it
/// to the centimetre.
pub fn spin_of(cosmos: &Cosmos, body: Body, now: f64) -> DQuat {
    let known = match body {
        Body::Planet(i) => i < cosmos.system().planets.len(),
        Body::Moon(i) => i < cosmos.nav.moons(cosmos.shown).len(),
    };
    // (A planet of the system just left, until it is taken down.)
    if known {
        DQuat::from_array(cosmos.nav.body_spin(cosmos.shown, body, now))
    } else {
        DQuat::IDENTITY
    }
}

/// Chunks ride with their planet, turning with it.
fn place_chunks(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    planets: Query<(&Ground, &WorldPos), Without<Chunk>>,
    mut chunks: Query<(&Chunk, &mut WorldPos, &mut Transform)>,
) {
    let now = session.universe_time(&time);
    for (chunk, mut position, mut transform) in &mut chunks {
        let Ok((ground, at)) = planets.get(chunk.planet) else {
            continue;
        };
        let spin = spin_of(&cosmos, ground.body, now);
        position.0 = at.0 + spin * chunk.center;
        transform.rotation = spin.as_quat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxima_b() -> Terrain {
        Terrain::of(&mmo_protocol::nav::proxima().planets[1])
    }

    fn tree(terrain: &Terrain, camera: DVec3) -> HashSet<Node> {
        let mut tree = HashSet::new();
        let eye = Eye::new(terrain, camera);
        for root in Node::roots() {
            wanted(
                root,
                std::slice::from_ref(&eye),
                terrain.radius,
                terrain.deepest(),
                Graphics::default().ground_split(),
                &HashSet::new(),
                &mut tree,
            );
        }
        tree
    }

    #[test]
    fn every_face_of_the_blocks_looks_out() {
        let terrain = proxima_b();
        let deep = Node {
            face: 2,
            level: terrain.deepest(),
            x: 200_000,
            y: 310_000,
        };
        for node in Node::roots().chain([deep]) {
            let chunk = build_chunk(terrain, node);
            assert!(chunk.positions.len() >= (CHUNK * CHUNK * 4) as usize);
            for t in chunk.indices.chunks(3) {
                let [a, b, c] =
                    [t[0], t[1], t[2]].map(|k| Vec3::from(chunk.positions[k as usize]).as_dvec3());
                let normal = Vec3::from(chunk.normals[t[0] as usize]).as_dvec3();
                let face = (b - a).cross(c - a).normalize();
                // (A skirt is upright and lit as the ground on top: it faces out of the chunk.)
                let skirt = face.dot(normal).abs() < 0.1 && face.dot(a + b + c) > 0.0;
                assert!(
                    skirt || face.dot(normal) > 0.9,
                    "{node:?}: {}",
                    face.dot(normal)
                );
            }
        }
    }

    #[test]
    fn faces_meet_at_their_edges() {
        // The corner directions of neighbouring faces agree.
        let corners: Vec<DVec3> = Node::roots()
            .flat_map(|n| {
                [(0.0, 0.0), (32.0, 0.0), (0.0, 32.0), (32.0, 32.0)].map(|(i, j)| n.direction(i, j))
            })
            .collect();
        for c in &corners {
            let same = corners.iter().filter(|d| d.distance(*c) < 1e-9).count();
            assert_eq!(same, 3, "a cube's corner is shared by three faces");
        }
    }

    #[test]
    fn a_world_weighs_nothing_from_afar_and_shows_its_blocks_underfoot() {
        let terrain = proxima_b();
        let leaves = |tree: &HashSet<Node>| {
            tree.iter()
                .filter(|n| !tree.contains(&n.children()[0]))
                .count()
        };
        assert_eq!(tree(&terrain, DVec3::Y * terrain.radius * 50.0).len(), 6);
        for up in [DVec3::Y, DVec3::new(0.3, 0.5, -0.8).normalize()] {
            // Standing on it.
            let ground = terrain.radius + terrain.top(v3(up));
            let standing = tree(&terrain, up * (ground + 1.7));
            let finest = standing.iter().map(|n| n.level).max().unwrap();
            assert_eq!(finest, terrain.deepest());
            assert!(leaves(&standing) < 650, "{} chunks", leaves(&standing));
            let orbit = tree(&terrain, up * (terrain.radius + 400_000.0));
            assert!(leaves(&orbit) < 250, "{} chunks", leaves(&orbit));
        }
    }

    /// The ground drawn and the ground walked on are the same, away from the frame's origin too.
    #[test]
    fn feet_stand_on_the_blocks_drawn() {
        let terrain = proxima_b();
        let frame = Frame::Ground {
            body: 31,
            face: 0,
            cell: [4_273_203, 12_096_889],
        };
        let site = Site::new(terrain, frame);
        for (x, z) in [(5.5f32, 0.0f32), (5.5, -30.0), (5.5, -60.2), (300.0, 200.0)] {
            let (foot, turn) = site.placed();
            let (foot, turn) = (dvec(foot), DQuat::from_array(turn));
            let feet = foot + turn * DVec3::new(x.into(), site.height(x, z).into(), z.into());
            let (face, cell) = terrain.cell_of(v3(feet.normalize()));
            for up in 0..4 {
                let level = terrain.deepest() - up;
                let columns = cell.map(|c| c >> up);
                let node = Node {
                    face,
                    level,
                    x: columns[0] / CHUNK,
                    y: columns[1] / CHUNK,
                };
                let chunk = build_chunk(terrain, node);
                let nearest = chunk
                    .positions
                    .iter()
                    .zip(&chunk.normals)
                    .filter(|(_, n)| Vec3::from(**n).as_dvec3().dot(feet.normalize()) > 0.9)
                    .map(|(p, _)| chunk.center + Vec3::from(*p).as_dvec3())
                    .min_by(|a, b| a.distance(feet).total_cmp(&b.distance(feet)))
                    .unwrap();
                println!(
                    "{x} {z}: feet {:.2}, level -{up} drawn {:.2} at {:.2}",
                    feet.length() - terrain.radius,
                    nearest.length() - terrain.radius,
                    nearest.distance(feet)
                );
                if up == 0 {
                    assert!((nearest.length() - feet.length()).abs() < 1.1);
                }
            }
        }
    }
}
