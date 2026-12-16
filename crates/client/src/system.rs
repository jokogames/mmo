//! The star system the player is in, at real scale: its star, its planets on their Kepler orbits
//! around the universe clock, turning in their own day, and the star's light; in the solar system
//! its main moons, its planets' rings and its belts of asteroids, drawn simply; the portals; the
//! beacons ships warp to (their frames: see `mmo_protocol::nav`), and the stars near enough to
//! stand out of the sky's map.
//!
//! Only one system is drawn at a time: going through a portal, the one left is taken down and the
//! other set up.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mmo_protocol::nav::{self, Anchor, BELTS, Belt, Body, MOONS};
use mmo_protocol::terrain::Terrain;
use mmo_protocol::{Planet, PlanetKind};

use crate::atmosphere::Atmospheres;
use crate::blocks::{self, Blocks};
use crate::graphics::{DrawnIf, Param};
use crate::space::{Cosmos, Gravity, Rails, Step, WorldPos, WorldVel, dvec};
use crate::terrain::{Ground, spin_of};
use crate::{InGame, Screen, Session};

pub struct SystemPlugin;

impl Plugin for SystemPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>()
            .add_systems(OnEnter(Screen::Playing), spawn_system)
            .add_systems(
                Update,
                (
                    switch_system.before(Step::Rails),
                    turn_bodies.in_set(Step::Late),
                    spin_portals,
                )
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                (aim_starlight, place_far_stars)
                    .after(crate::player::follow_camera)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Whatever belongs to the star system drawn: taken down when another is.
#[derive(Component)]
pub struct SystemThing;

#[derive(Component)]
pub struct Star;

/// A planet: its description, and its index in the system.
#[derive(Component)]
#[allow(dead_code)]
pub struct PlanetBody(pub Planet, pub usize);

/// A beacon's frame, or a point of open space's: ships there are its children.
#[derive(Component)]
pub struct ShipFrame;

/// A portal's ring, turning on itself.
#[derive(Component)]
struct PortalRing;

/// A star of another system, seen far off in this one's sky: which way, and how big it is drawn.
#[derive(Component)]
struct FarStar(Vec3);

#[derive(Component)]
struct Starlight;

/// A star system's body that turns on itself.
#[derive(Component)]
struct Turning(Body);

/// The system drawn now, the entity of each beacon frame in it, and those of the points of open
/// space and of grounds where ships and people are (see `ship::place_in_frames`).
#[derive(Resource, Default)]
pub struct Frames {
    pub drawn: Option<usize>,
    pub beacons: HashMap<u16, Entity>,
    pub open: HashMap<nav::Frame, Entity>,
}

fn rgb(c: [f32; 3]) -> Color {
    Color::linear_rgb(c[0], c[1], c[2])
}

/// How far the stars of other systems are drawn (within the sky), and the angle each one's disc
/// spans there.
const FAR_STARS: f32 = 1.0e14;

#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn switch_system(
    mut commands: Commands,
    cosmos: Res<Cosmos>,
    frames: Res<Frames>,
    things: Query<Entity, With<SystemThing>>,
    ships: Query<
        Entity,
        (
            Or<(With<crate::ship::Ship>, With<crate::player::Footing>)>,
            With<ChildOf>,
        ),
    >,
    session: Res<Session>,
    time: Res<Time>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
    atmospheres: Atmospheres,
) {
    if frames.drawn.is_none_or(|d| d == cosmos.shown) {
        return;
    }
    // The ships (and people) at its beacons are not taken down with them (they are hung again elsewhere).
    for ship in &ships {
        commands.entity(ship).remove::<ChildOf>();
    }
    for thing in &things {
        commands.entity(thing).despawn();
    }
    spawn_system(
        commands,
        session,
        cosmos,
        time,
        meshes,
        materials,
        atmospheres,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_system(
    mut commands: Commands,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut atmospheres: Atmospheres,
) {
    let shown = cosmos.shown;
    let system = cosmos.system();
    let now = session.universe_time(&time);
    let star_color = rgb(system.star.color);
    let star_radius = system.star.radius as f32;
    let mut frames = Frames {
        drawn: Some(shown),
        beacons: HashMap::new(),
        open: HashMap::new(),
    };

    // The star; its corona is the lens's.
    let star = commands
        .spawn((
            InGame,
            SystemThing,
            Star,
            Gravity {
                mu: system.star.mu(),
                radius: system.star.radius,
            },
            WorldPos(DVec3::ZERO),
            WorldVel(DVec3::ZERO),
            Mesh3d(meshes.add(blocks::ball(star_radius, 34, 0.55).mesh())),
            MeshMaterial3d(materials.add(StandardMaterial {
                // (Far brighter than white: the lens darkens for it, see `lens.rs`.)
                base_color: Color::LinearRgba(star_color.to_linear() * STAR_LIGHT),
                unlit: true,
                ..default()
            })),
            Transform::default(),
            Visibility::default(),
            // (It is what gives the light: it would shade everything.)
            bevy::light::NotShadowCaster,
        ))
        .id();

    commands.spawn((
        InGame,
        SystemThing,
        Starlight,
        DirectionalLight {
            color: star_color,
            illuminance: 9_000.0,
            // The station's hull stands between the Sun and its deck: without shadows the Sun
            // would light everything aboard from beneath.
            shadow_maps_enabled: true,
            ..default()
        },
        bevy::light::CascadeShadowConfigBuilder {
            num_cascades: 2,
            first_cascade_far_bound: 40.0,
            maximum_distance: 250.0,
            ..default()
        }
        .build(),
        Transform::default(),
    ));

    for (index, planet) in system.planets.iter().enumerate() {
        let radius = planet.radius as f32;
        let state = system.planet_state(index, now);
        let mut body = commands.spawn((
            InGame,
            SystemThing,
            PlanetBody(planet.clone(), index),
            Gravity {
                mu: planet.mu(),
                radius: planet.radius,
            },
            Rails::Planet(index),
            WorldPos(dvec(state.position)),
            WorldVel(dvec(state.velocity)),
            Transform::default(),
            Visibility::default(),
        ));
        // Its ground, streamed in chunks of blocks (see terrain.rs), coloured block by block.
        body.insert((
            Turning(Body::Planet(index)),
            Ground::new(
                Body::Planet(index),
                Terrain::of(planet),
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    perceptual_roughness: 0.9,
                    // Lava glows a little on the night side.
                    emissive: if planet.kind == PlanetKind::Molten {
                        LinearRgba::rgb(0.12, 0.03, 0.0)
                    } else {
                        LinearRgba::BLACK
                    },
                    ..default()
                }),
            ),
        ));
        let air = atmospheres.add(planet, &mut meshes);
        body.with_children(|body| {
            for shell in air {
                body.spawn(shell);
            }
        });

        // Its rings: not turning with its day, tilted with its equator.
        if let Some(ring) = nav::ring(shown, index) {
            commands.spawn((
                InGame,
                SystemThing,
                Rails::Planet(index),
                WorldPos(dvec(state.position)),
                Mesh3d(meshes.add(ring_mesh(radius, &ring, index))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 1.0,
                    cull_mode: None,
                    ..default()
                })),
                Transform::from_rotation(Quat::from_rotation_x(nav::tilt(shown, index) as f32)),
                bevy::light::NotShadowCaster,
                DrawnIf(Param::Rings),
            ));
        }
    }

    // The moons: grounds of their own.
    if shown == nav::SOL {
        let ground = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.95,
            ..default()
        });
        for (index, moon) in MOONS.iter().enumerate() {
            commands.spawn((
                InGame,
                SystemThing,
                Rails::Moon(index),
                WorldPos(dvec(cosmos.nav.moon_position(index, now))),
                Turning(Body::Moon(index)),
                Ground::new(
                    Body::Moon(index),
                    Terrain::of_moon(index, moon),
                    ground.clone(),
                ),
                Transform::default(),
                Visibility::default(),
            ));
        }
        // The belts: clouds of points around the Sun (the Trojans around Jupiter's L4 and L5).
        let jupiter = system.planet_state(nav::JUPITER, now);
        commands.entity(star).with_children(|star| {
            for (i, belt) in BELTS.iter().enumerate() {
                star.spawn((
                    Mesh3d(meshes.add(belt_mesh(belt, &jupiter, i as u64))),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color: rgb(belt.color),
                        emissive: rgb(belt.color).to_linear() * 0.6,
                        unlit: true,
                        ..default()
                    })),
                    Transform::default(),
                    bevy::light::NotShadowCaster,
                    DrawnIf(Param::Belts),
                ));
            }
        });
    }

    // The beacons' frames; among a belt's beacon, its rocks; at a portal's, its ring.
    let rock = meshes.add(blocks::ball(1.0, 7, 0.5).mesh());
    let rock_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.29, 0.27),
        perceptual_roughness: 0.95,
        ..default()
    });
    for (id, beacon) in cosmos.nav.beacons.iter().enumerate() {
        if beacon.system != shown || beacon.anchor == Anchor::Station {
            continue;
        }
        let id = id as u16;
        let (at, turn) = cosmos.nav.frame_at(nav::Frame::Beacon(id), now);
        let mut frame = commands.spawn((
            InGame,
            SystemThing,
            ShipFrame,
            Rails::Frame(nav::Frame::Beacon(id)),
            WorldPos(dvec(at)),
            Transform::from_rotation(crate::space::dquat(turn)),
            Visibility::default(),
        ));
        match beacon.anchor {
            Anchor::Belt(belt) => {
                frame.with_children(|field| {
                    for (center, radius) in belt_rocks(belt) {
                        field.spawn((
                            Mesh3d(rock.clone()),
                            MeshMaterial3d(rock_material.clone()),
                            Transform::from_translation(center).with_scale(Vec3::new(
                                radius,
                                radius * 0.8,
                                radius * 0.9,
                            )),
                        ));
                    }
                });
            }
            Anchor::Portal(_) => {
                frame.with_children(|frame| spawn_portal(frame, &mut meshes, &mut materials));
            }
            _ => {}
        }
        frames.beacons.insert(id, frame.id());
    }

    // The stars of the neighbouring systems.
    let sphere = meshes.add(blocks::ball(1.0, 5, 0.0).mesh());
    for (_, at, radius, color) in nav::neighbours(shown) {
        let at = DVec3::from_array(at);
        // As big as it truly looks, but no smaller than a bright point.
        let angle = (radius / at.length()).max(4.0e-4) as f32;
        commands.spawn((
            InGame,
            SystemThing,
            FarStar(at.normalize().as_vec3()),
            Mesh3d(sphere.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: rgb(color),
                emissive: rgb(color).to_linear() * 40.0,
                unlit: true,
                ..default()
            })),
            Transform::from_scale(Vec3::splat(FAR_STARS * angle)),
            bevy::light::NotShadowCaster,
        ));
    }
    commands.insert_resource(frames);
}

/// How much brighter than white a star is drawn.
const STAR_LIGHT: f32 = 14.0;

/// A portal: a dark ring tens of kilometres wide, made of blocks, its neon edges, struts that show
/// it turning, and the shimmer across its middle.
fn spawn_portal(
    frame: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let r = nav::PORTAL_RADIUS;
    let tube = nav::PORTAL_TUBE;
    // Blocks of a fifth of the tube: some 280 m.
    let size = tube / 5.0;
    let hull = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        metallic: 0.8,
        perceptual_roughness: 0.35,
        ..default()
    });
    let neon = |c: [f32; 3], k: f32| StandardMaterial {
        base_color: rgb(c),
        emissive: LinearRgba::rgb(c[0] * k, c[1] * k, c[2] * k),
        unlit: true,
        ..default()
    };
    let cyan = materials.add(neon([0.3, 1.0, 1.0], 6.0));
    let magenta = materials.add(neon([1.0, 0.3, 0.9], 5.0));
    let parts = portal_blocks(r, tube, size);
    frame
        .spawn((PortalRing, Transform::default(), Visibility::default()))
        .with_children(|ring| {
            for (part, material) in parts.iter().zip([hull, cyan, magenta]) {
                ring.spawn((Mesh3d(meshes.add(part.mesh())), MeshMaterial3d(material)));
            }
        });
    spawn_relays(frame, meshes, materials);
    // The shimmer across its middle: faint, added light.
    frame.spawn((
        Mesh3d(meshes.add(Circle::new(r - tube))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.3, 0.8, 1.0, 0.1),
            emissive: LinearRgba::rgb(0.05, 0.25, 0.4),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
        bevy::light::NotShadowCaster,
    ));
}

/// The relays round a portal, where ships come out of ultra-boost: each a gate of blocks turned to the
/// portal, lit cyan or magenta, and a lane of lights leading on from it into the ring.
fn spawn_relays(
    frame: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let hull = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        metallic: 0.5,
        perceptual_roughness: 0.4,
        ..default()
    });
    let mut neon = |c: [f32; 3], k: f32| {
        materials.add(StandardMaterial {
            base_color: Color::linear_rgb(c[0] * k, c[1] * k, c[2] * k),
            unlit: true,
            ..default()
        })
    };
    let lights = [
        neon([0.25, 0.95, 1.0], 3.2),
        neon([1.0, 0.28, 0.85], 2.8),
        neon([1.0, 0.82, 0.5], 2.4),
    ];
    let [body, rim, beads] = relay_blocks().map(|b| meshes.add(b.mesh()));
    let lane = meshes.add(lane_blocks().mesh());
    for (k, at) in nav::relays().into_iter().enumerate() {
        let out = Vec3::from_array(at).normalize_or(Vec3::Z);
        let gate = Transform::from_translation(out * nav::RELAY_GATE)
            .looking_to(-out, out.any_orthonormal_vector());
        let light = lights[k % 2].clone();
        frame
            .spawn((gate, Visibility::default()))
            .with_children(|relay| {
                relay
                    .spawn((
                        PortalRing,
                        Transform::from_rotation(Quat::from_rotation_z(k as f32)),
                        Visibility::default(),
                    ))
                    .with_children(|ring| {
                        ring.spawn((Mesh3d(body.clone()), MeshMaterial3d(hull.clone())));
                        ring.spawn((Mesh3d(rim.clone()), MeshMaterial3d(light.clone())));
                        ring.spawn((Mesh3d(beads.clone()), MeshMaterial3d(lights[2].clone())));
                    });
                relay.spawn((
                    Mesh3d(lane.clone()),
                    MeshMaterial3d(light),
                    bevy::light::NotShadowCaster,
                    DrawnIf(Param::Lanes),
                ));
            });
    }
}

/// A relay's blocks, its gate in the xy plane: the ring with its four arms, its lit inner rim, and
/// the lamps at the arms' ends.
fn relay_blocks() -> [Blocks; 3] {
    let size = 36.0;
    let r = nav::RELAY_RADIUS;
    let mut parts = [Blocks::new(size), Blocks::new(size), Blocks::new(size)];
    let reach = (r * 1.7 / size) as i32;
    for y in -reach..reach {
        for x in -reach..reach {
            let flat = (Vec2::new(x as f32, y as f32) + 0.5) * size;
            let off = flat.length() - r;
            let along = flat.abs().max_element();
            let aside = flat.abs().min_element();
            for z in -4..4 {
                let deep = (z as f32 + 0.5).abs() * size;
                let at = IVec3::new(x, y, z);
                let shade = 0.16 + (crate::voxel::hash(at, 9) % 100) as f32 * 0.0008;
                if (0.0..40.0).contains(&off) && deep < 60.0 {
                    parts[1].add(at, [1.0; 3]);
                } else if (40.0..170.0).contains(&off) && deep < 130.0 - off * 0.3 {
                    parts[0].add(at, [shade, shade * 1.05, shade * 1.15]);
                } else if off > 160.0 && aside < 60.0 && deep < 70.0 && along < r * 1.5 {
                    parts[0].add(at, [shade * 0.6, shade * 0.62, shade * 0.7]);
                } else if aside < 80.0 && deep < 80.0 && (r * 1.5..r * 1.58).contains(&along) {
                    parts[2].add(at, [1.0; 3]);
                }
            }
        }
    }
    parts
}

/// The lights from a relay's gate toward the portal (-z), four lines of them drawing together.
fn lane_blocks() -> Blocks {
    let size = 45.0;
    let mut lane = Blocks::new(size);
    for k in 1..=18 {
        let ahead = k as f32 * 900.0;
        let wide = nav::RELAY_RADIUS * (1.0 - k as f32 * 0.03);
        for quarter in 0..4 {
            let a = (quarter as f32 + 0.5) * std::f32::consts::FRAC_PI_2;
            let at = Vec3::new(a.cos() * wide, a.sin() * wide, -ahead) / size;
            let at = at.floor().as_ivec3();
            for z in 0..3 {
                lane.add(at + IVec3::Z * z, [1.0; 3]);
            }
        }
    }
    lane
}

/// A portal's blocks: its hull with the struts round it, its cyan light, its magenta one.
fn portal_blocks(r: f32, tube: f32, size: f32) -> [Blocks; 3] {
    let mut parts = [Blocks::new(size), Blocks::new(size), Blocks::new(size)];
    let reach = ((r + tube * 3.2) / size).ceil() as i32;
    let deep = (tube * 1.4 / size).ceil() as i32;
    for y in -reach..=reach {
        for x in -reach..=reach {
            let flat = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * size;
            let off = flat.length() - r;
            if off < -tube * 1.2 || off > tube * 3.2 {
                continue;
            }
            // How far from the middle of the nearest of the sixteen struts, along the ring.
            let turn = flat.y.atan2(flat.x) / std::f32::consts::TAU * 16.0;
            let aside = (turn - turn.round()).abs() / 16.0 * std::f32::consts::TAU * r;
            let strut = (turn.round() as i32).rem_euclid(16);
            for z in -deep..deep {
                let at = IVec3::new(x, y, z);
                let depth = (z as f32 + 0.5) * size;
                let in_tube = off * off + depth * depth < tube * tube;
                let in_strut =
                    aside < tube * 0.7 && off.abs() < tube * 2.4 && depth.abs() < tube * 1.2;
                let lit_tip =
                    aside < tube * 0.35 && (2.4..3.0).contains(&(off / tube)) && depth.abs() < tube;
                // The inner edge of the ring, lit: cyan on one side, magenta on the other.
                let edge = in_tube && off < -tube * 0.66 && !in_strut;
                if lit_tip {
                    parts[1 + strut as usize % 2].add(at, [1.0; 3]);
                } else if edge {
                    parts[if z >= 0 { 1 } else { 2 }].add(at, [1.0; 3]);
                } else if in_tube || in_strut {
                    let k = 0.75 + (crate::voxel::hash(at, 3) % 100) as f32 * 0.005;
                    parts[0].add(at, [0.022 * k, 0.028 * k, 0.04 * k]);
                }
            }
        }
    }
    parts
}

/// The portals' rings turn on themselves.
fn spin_portals(time: Res<Time>, mut rings: Query<&mut Transform, With<PortalRing>>) {
    for mut ring in &mut rings {
        ring.rotate_z(nav::PORTAL_SPIN * time.delta_secs());
    }
}

/// A planet's rings: an annulus in its equator (the mesh's xz plane), banded, more or less opaque.
fn ring_mesh(radius: f32, ring: &nav::Ring, seed: usize) -> Mesh {
    let steps = 256;
    let bands = 48;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for b in 0..bands {
        let t = b as f32 / bands as f32;
        let r = radius * (ring.inner + (ring.outer - ring.inner) * t);
        // Bands of their own; Saturn's Cassini division a gap.
        let wave = 0.75 + 0.25 * ((t * 37.0 + seed as f32).sin() * (t * 11.0).cos());
        let gap = if seed == nav::SATURN && (0.64..0.69).contains(&t) {
            0.1
        } else {
            1.0
        };
        let edge = ((t + 0.5 / bands as f32) * 12.0)
            .min((1.0 - t) * 12.0)
            .min(1.0);
        let alpha = ring.alpha * wave * gap * edge;
        let next = radius * (ring.inner + (ring.outer - ring.inner) * (t + 1.0 / bands as f32));
        // Tile by tile, each a shade of its own.
        for s in 0..steps {
            let tile = IVec3::new(b, s, seed as i32);
            let k = 0.86 + (crate::voxel::hash(tile, 9) % 100) as f32 * 0.0028;
            let first = positions.len() as u32;
            for (r, s) in [(r, s), (next, s), (next, s + 1), (r, s + 1)] {
                let a = s as f32 / steps as f32 * std::f32::consts::TAU;
                positions.push([r * a.cos(), 0.0, r * a.sin()]);
                let c = ring.color.map(|c| c * k);
                colors.push([c[0], c[1], c[2], alpha]);
            }
            indices.extend([0, 3, 1, 1, 3, 2].map(|k: u32| first + k));
        }
    }
    let normals = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// A small, fast, repeatable random number from 0 to 1.
fn random(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*state >> 40) as f32) / (1u64 << 24) as f32
}

/// A belt as points around the star: metres from it, in the game's frame.
fn belt_mesh(belt: &nav::BeltShape, jupiter: &mmo_protocol::orbit::State, seed: u64) -> Mesh {
    let mut state = 0x5eed_0000 + seed;
    let mut points = Vec::with_capacity(belt.points);
    let j = DVec3::from_array(jupiter.position);
    let l4 = DVec3::from_array(nav::lagrange_four(jupiter.position, jupiter.velocity));
    // L5 is L4 mirrored across Jupiter's line.
    let along = j.normalize();
    let l5 = 2.0 * along * l4.dot(along) - l4;
    for i in 0..belt.points {
        let r = belt.inner + (belt.outer - belt.inner) * random(&mut state) as f64;
        let r = r * mmo_protocol::orbit::AU;
        let a = match belt.belt {
            Belt::Trojans => {
                // Gathered around L4 or L5, spread along the orbit.
                let center = if i % 2 == 0 { l4 } else { l5 };
                let base = (-center.z).atan2(center.x);
                base + (random(&mut state) as f64 - 0.5) * 0.9
            }
            _ => random(&mut state) as f64 * std::f64::consts::TAU,
        };
        let h = (random(&mut state) as f64 - 0.5) * 2.0 * belt.thickness * r;
        points.push(Vec3::new(
            (r * a.cos()) as f32,
            h as f32,
            (-r * a.sin()) as f32,
        ));
    }
    Mesh::new(
        PrimitiveTopology::PointList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
}

/// The rocks around a belt's beacon, in its frame: where each is and how big, the nearest a few
/// kilometres off. The same for everyone (and for the collisions).
pub fn belt_rocks(belt: Belt) -> Vec<(Vec3, f32)> {
    let mut state = 0xb017_0000
        + match belt {
            Belt::Main => 1,
            Belt::Trojans => 2,
            Belt::Kuiper => 3,
        };
    let mut rocks = Vec::new();
    while rocks.len() < 240 {
        let p = Vec3::new(
            random(&mut state) - 0.5,
            (random(&mut state) - 0.5) * 0.4,
            random(&mut state) - 0.5,
        ) * 80_000.0;
        if p.length() < 4_000.0 {
            continue;
        }
        let size = random(&mut state);
        rocks.push((p, 40.0 + 900.0 * size * size * size));
    }
    rocks
}

/// Planets and moons turn on themselves, each in its own day.
fn turn_bodies(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut bodies: Query<(&Turning, &mut Transform)>,
) {
    let now = session.universe_time(&time);
    for (turning, mut transform) in &mut bodies {
        transform.rotation = spin_of(&cosmos, turning.0, now).as_quat();
    }
}

/// The star is a point, but a directional light aimed from it at what the camera looks at lights
/// everything there as the star would.
fn aim_starlight(
    stars: Query<&Transform, (With<Star>, Without<Starlight>)>,
    mut light: Query<&mut Transform, With<Starlight>>,
) {
    let (Ok(star), Ok(mut light)) = (stars.single(), light.single_mut()) else {
        return;
    };
    // What the camera looks at is rendered at the origin.
    let direction = (-star.translation).normalize_or(Vec3::NEG_Z);
    *light = Transform::default().looking_to(direction, direction.any_orthonormal_vector());
}

/// The stars of other systems stay where they are in the sky, whatever the camera does.
fn place_far_stars(
    camera: Query<&Transform, (With<crate::sky::MainCamera>, Without<FarStar>)>,
    mut stars: Query<(&FarStar, &mut Transform)>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for (star, mut at) in &mut stars {
        at.translation = camera.translation + star.0 * FAR_STARS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belt_rocks_keep_clear_of_the_arrival() {
        for belt in [Belt::Main, Belt::Trojans, Belt::Kuiper] {
            let rocks = belt_rocks(belt);
            assert_eq!(rocks.len(), 240);
            assert!(rocks.iter().all(|(p, r)| p.length() - r > 2_000.0));
        }
    }

    #[test]
    fn a_relay_is_open_in_its_middle() {
        let parts = relay_blocks();
        for part in parts.iter().chain([&lane_blocks()]) {
            assert!((8..9_000).contains(&part.len()), "{}", part.len());
            let clear = |p: Vec3| p.truncate().length() > nav::RELAY_RADIUS * 0.42;
            assert!(part.middles().all(clear));
        }
    }

    #[test]
    fn a_portal_is_made_of_blocks_and_open_in_its_middle() {
        let (r, tube) = (nav::PORTAL_RADIUS, nav::PORTAL_TUBE);
        let parts = portal_blocks(r, tube, tube / 5.0);
        for part in &parts {
            assert!((500..120_000).contains(&part.len()), "{}", part.len());
            assert!(
                part.middles()
                    .all(|p| p.truncate().length() > r - tube * 1.2)
            );
        }
    }
}
