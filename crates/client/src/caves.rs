//! The caves of the worlds one walks on (`mmo_protocol::caves`): those near the player are built in
//! the background, cell by cell from the world's seed, and shown as voxel bodies one walks in.
//! Glowing crystals and a few lights show the way under the rock. E on a vein of ore takes it out
//! (the server checks it, and tells everyone: the cell is gone for all).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::caves::{self, Cave, HALF, HIGH, LOW, ORES, Ore, Shape, Stone};
use mmo_protocol::nav::{Frame, Site, Way};
use mmo_protocol::rules::GATHER_REACH;
use mmo_protocol::terrain::Terrain;
use mmo_protocol::{ClientMessage, ServerMessage};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::system::SystemThing;
use crate::voxel::{AIR, Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen, Session};

pub struct CavesPlugin;

impl Plugin for CavesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Caves>()
            .init_resource::<CaveNews>()
            .add_systems(OnEnter(Screen::Playing), (start, spawn_hint))
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (settle, receive, gather)
                    .chain()
                    .in_set(Step::Late)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How near the player a cave is built, metres.
const NEAR: f64 = 420.0;
/// And dropped beyond this.
const FAR: f64 = 560.0;

/// The caves near the player: being built, and built.
#[derive(Resource, Default)]
pub struct Caves {
    /// The site they are seen from, and the entity placed at it that holds them.
    site: Option<Site>,
    root: Option<Entity>,
    building: HashMap<Frame, Task<(Shape, Grid)>>,
    built: HashMap<Frame, Entity>,
    /// The ore taken out so far, by cave.
    gathered: HashMap<Frame, HashSet<[i32; 3]>>,
    /// Where the nearest cave is, in the world's view (for the captures).
    pub nearest: Option<Vec3>,
}

/// What the server says of the caves, waiting to be applied.
#[derive(Resource, Default)]
pub struct CaveNews(pub Vec<ServerMessage>);

/// A cave built, and its shape (to work out what is behind the ore taken out).
#[derive(Component)]
pub struct CaveBody {
    pub frame: Frame,
    shape: Shape,
}

impl CaveBody {
    /// Where one stands in its great hall, in the cave's frame.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn hall(&self) -> Vec3 {
        Vec3::from_array(self.shape.hall().map(|v| v as f32))
    }
}

fn start(session: Res<Session>, mut caves: ResMut<Caves>) {
    caves.gathered = session
        .welcome
        .gathered
        .iter()
        .map(|(cave, cells)| (*cave, cells.iter().copied().collect()))
        .collect();
}

fn forget(mut caves: ResMut<Caves>) {
    *caves = Caves::default();
}

/// The cave's paints, in the order of [`voxel_of`]: three rocks of the world's colour, the ores,
/// two crystals.
fn paints(terrain: &Terrain, grid: &mut Grid) {
    let tint = terrain.tint;
    let rock = |k: f32| [tint[0] * k + 0.02, tint[1] * k + 0.02, tint[2] * k + 0.025];
    for k in [0.28, 0.4, 0.55] {
        grid.paint(rock(k), Finish::Matte);
    }
    for ore in ORES {
        let finish = match ore {
            Ore::Copper | Ore::Cobalt => Finish::Polished,
            _ => Finish::Metal,
        };
        grid.paint(ore.color(), finish);
    }
    let hue = (terrain.seed % 3) as usize;
    let [a, b] = [
        [[0.2, 1.6, 2.4], [1.6, 0.4, 2.4]],
        [[0.4, 2.4, 1.0], [2.2, 1.4, 0.3]],
        [[1.0, 0.5, 2.6], [0.3, 1.8, 2.2]],
    ][hue];
    grid.paint(a, Finish::Glow);
    grid.paint(b, Finish::Glow);
}

fn voxel_of(stone: Stone) -> Voxel {
    match stone {
        Stone::Rock(k) => 1 + k.min(2),
        Stone::Ore(ore) => 4 + ORES.iter().position(|o| *o == ore).unwrap_or(0) as Voxel,
        Stone::Crystal(k) => 9 + (k & 1),
    }
}

/// The ore a voxel of a cave is, if it is.
fn ore_of(voxel: Voxel) -> Option<Ore> {
    ORES.get((voxel as usize).wrapping_sub(4)).copied()
}

/// A cave, cell by cell. Deep in the rock all is the same rock (nobody sees it), but what is
/// near the air shows its veins and shades.
fn build(terrain: Terrain, cave: Cave, gathered: HashSet<[i32; 3]>) -> (Shape, Grid) {
    let shape = Shape::new(&terrain, cave);
    let mut grid = Grid::new(mmo_protocol::terrain::BLOCK as f32);
    paints(&terrain, &mut grid);
    let side = (2 * HALF) as usize;
    let index = |x: i32, z: i32| (x + HALF) as usize * side + (z + HALF) as usize;
    // Each column: its ground, the rock's top, the hollow's height.
    let mut columns: Vec<Option<(f64, f64, f64)>> = vec![None; side * side];
    for x in -HALF..HALF {
        for z in -HALF..HALF {
            let [cx, _, cz] = Shape::center([x, 0, z]);
            let ground = shape.ground(cx, cz);
            if let Some(top) = shape.top(cx, cz, ground) {
                columns[index(x, z)] = Some((ground, top, shape.hollow(cx, cz)));
            }
        }
    }
    let block = mmo_protocol::terrain::BLOCK;
    for x in -HALF..HALF {
        for z in -HALF..HALF {
            let Some((ground, top, hollow)) = columns[index(x, z)] else {
                continue;
            };
            // The air near this column: its own, and its neighbours', and the open sky over the
            // hill and its sides.
            let mut near_air: Vec<(f64, f64)> = vec![(top - 1.2, f64::INFINITY)];
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let (a, b) = (x + dx, z + dz);
                    if a < -HALF || b < -HALF || a >= HALF || b >= HALF {
                        near_air.push((f64::NEG_INFINITY, f64::INFINITY));
                        continue;
                    }
                    match columns[index(a, b)] {
                        None => near_air.push((f64::NEG_INFINITY, f64::INFINITY)),
                        Some((g, t, h)) => {
                            near_air.push((t - 1.2, f64::INFINITY));
                            if h > 0.0 {
                                let floor = g + block;
                                near_air.push((floor - 1.2, floor + h + 1.2));
                            }
                        }
                    }
                }
            }
            for y in LOW..HIGH {
                let cell = [x, y, z];
                let cy = Shape::center(cell)[1];
                if cy < ground - 1.5 || cy > top {
                    continue;
                }
                let shows = near_air.iter().any(|(lo, hi)| cy > *lo && cy < *hi);
                let stone = if shows {
                    shape.stone_in(cell, ground, top, hollow)
                } else {
                    Some(Stone::Rock(1))
                };
                if let Some(stone) = stone
                    && !gathered.contains(&cell)
                {
                    grid.set(IVec3::from_array(cell), voxel_of(stone));
                }
            }
        }
    }
    (shape, grid)
}

/// The ground the player is on, or is landing on.
pub fn ground_frame(
    flown: &Query<&Ship, With<Helmed>>,
    walkers: &Query<&Footing, With<Player>>,
) -> Option<Frame> {
    match flown.single() {
        Ok(ship) => match ship.warp.map(|w| w.way) {
            Some(Way::Land { site } | Way::Climb { site }) => Some(site),
            Some(Way::Boost) => None,
            None => Some(ship.frame),
        },
        Err(_) => walkers.single().ok().map(|f| f.frame),
    }
    .filter(|f| matches!(f, Frame::Ground { .. }))
}

/// The caves near the player are there, built in the background; those far are dropped.
#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    mut caves: ResMut<Caves>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
    players: Query<&Transform, With<Player>>,
    cameras: Query<&GlobalTransform, With<crate::sky::MainCamera>>,
    roots: Query<&GlobalTransform>,
) {
    let caves = &mut *caves;
    let frame = ground_frame(&flown, &walkers);
    let world = frame.and_then(|frame| {
        let Frame::Ground { body, .. } = frame else {
            return None;
        };
        let (system, _, terrain) = cosmos.nav.body(body)?;
        (system == cosmos.shown && caves::has_caves(&terrain)).then_some((body, frame, terrain))
    });
    if caves.site.as_ref().map(|s| s.frame) != world.map(|w| w.1) {
        if let Some(root) = caves.root.take() {
            commands.entity(root).try_despawn();
        }
        caves.built.clear();
        caves.building.clear();
        caves.site = world.map(|(_, frame, terrain)| Site::new(terrain, frame));
    }
    let (Some((body, frame, terrain)), Some(site)) = (world, caves.site.as_ref()) else {
        return;
    };
    let root = *caves.root.get_or_insert_with(|| {
        let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
        commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id()
    });
    // Where the view is, on the world (the player, but for a capture's camera).
    let here = match (cameras.single(), roots.get(root)) {
        (Ok(camera), Ok(place)) => place
            .affine()
            .inverse()
            .transform_point3(camera.translation()),
        _ => players.single().map_or(Vec3::ZERO, |t| t.translation),
    };
    if !here.is_finite() || here.length() > 20_000.0 {
        return;
    }
    let Frame::Ground { face, cell, .. } = site.frame_under(here.x, here.z) else {
        return;
    };
    let n = Terrain::columns(terrain.deepest());
    let across = |k: u32| (f64::from(k) + 0.5) / f64::from(n) * 2.0 - 1.0;
    let dir = mmo_protocol::terrain::face_direction(face, across(cell[0]), across(cell[1]));
    if let Ok(place) = roots.get(root) {
        caves.nearest = caves::caves_near(&terrain, body, dir, 3_000.0)
            .iter()
            .filter_map(|c| site.seen_from_here(c.frame))
            .map(|(at, _)| Vec3::from_array(at))
            .min_by(|a, b| a.distance(here).total_cmp(&b.distance(here)))
            .map(|at| place.transform_point(at));
    }
    let near = caves::caves_near(&terrain, body, dir, NEAR);
    let far: HashSet<Frame> = caves::caves_near(&terrain, body, dir, FAR)
        .into_iter()
        .map(|c| c.frame)
        .collect();
    caves.built.retain(|cave, entity| {
        let keep = far.contains(cave);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    caves.building.retain(|cave, _| far.contains(cave));
    let pool = AsyncComputeTaskPool::get();
    for cave in near {
        if caves.built.contains_key(&cave.frame) || caves.building.contains_key(&cave.frame) {
            continue;
        }
        let gathered = caves.gathered.get(&cave.frame).cloned().unwrap_or_default();
        caves.building.insert(
            cave.frame,
            pool.spawn(async move { build(terrain, cave, gathered) }),
        );
    }
    let done: Vec<Frame> = caves
        .building
        .iter_mut()
        .filter_map(|(cave, task)| task.is_finished().then_some(*cave))
        .collect();
    for cave in done {
        let Some(task) = caves.building.remove(&cave) else {
            continue;
        };
        let (shape, grid) = block_on(future::poll_once(task)).expect("finished");
        let Some((at, turn)) = site.seen_from_here(cave) else {
            continue;
        };
        let lights = shape.lights();
        let glow = {
            let [r, g, b, _] = grid.color(9);
            Color::linear_rgb(r, g, b)
        };
        let entity = commands
            .spawn((
                CaveBody { frame: cave, shape },
                VoxelBody::new(grid),
                Transform::from_translation(Vec3::from_array(at))
                    .with_rotation(Quat::from_array(turn).normalize()),
                Visibility::default(),
                ChildOf(root),
            ))
            .with_children(|inside| {
                for light in lights {
                    inside.spawn((
                        PointLight {
                            color: glow,
                            intensity: 60_000.0,
                            range: 22.0,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(Vec3::from_array(light.map(|v| v as f32))),
                    ));
                }
            })
            .id();
        caves.built.insert(cave, entity);
    }
}

/// Ore taken out, by anyone: the cell is gone, and what was behind it shows.
fn receive(
    mut news: ResMut<CaveNews>,
    mut caves: ResMut<Caves>,
    mut bodies: Query<(&CaveBody, &mut VoxelBody)>,
    me: Res<Session>,
    mut autopilot: ResMut<crate::travel::Autopilot>,
    time: Res<Time>,
) {
    for message in news.0.drain(..) {
        let ServerMessage::Gathered { cave, at, by, ore } = message else {
            continue;
        };
        caves.gathered.entry(cave).or_default().insert(at);
        if by == me.name {
            let said = format!("+{} {}", ore.worth(), ore.name(french()));
            autopilot.notice = Some((said, time.elapsed_secs_f64() + 2.5));
        }
        let Some((body, mut voxels)) = bodies.iter_mut().find(|(b, _)| b.frame == cave) else {
            continue;
        };
        voxels.set(IVec3::from_array(at), AIR);
        let taken = caves.gathered.get(&cave);
        for d in [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ] {
            let next = IVec3::from_array(at) + d;
            if voxels.grid.get(next) == AIR || taken.is_some_and(|t| t.contains(&next.to_array())) {
                continue;
            }
            if let Some(stone) = body.shape.stone(next.to_array()) {
                let voxel = voxel_of(stone);
                if voxels.grid.get(next) != voxel {
                    voxels.set(next, voxel);
                }
            }
        }
    }
}

#[derive(Component)]
struct GatherHint;
#[derive(Component)]
struct GatherText;

fn spawn_hint(mut commands: Commands) {
    use crate::ui::{self, BRIGHT};
    commands.spawn((
        InGame,
        GatherHint,
        ui::Asks(KeyCode::KeyE),
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(58.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
            },
            ui::paper(BRIGHT),
            children![(GatherText, ui::label("", 14.0, 600, BRIGHT))],
        )],
    ));
}

/// E on a vein of ore within reach: asked of the server.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn gather(
    keys: Res<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    compas: Option<Res<crate::compas::Compas>>,
    helm: Res<Helm>,
    connection: Option<Res<Connection>>,
    players: Query<&Transform, With<Player>>,
    bodies: Query<(&CaveBody, &VoxelBody, &Transform), Without<Player>>,
    mut hints: Query<&mut Visibility, With<GatherHint>>,
    mut texts: Query<&mut Text, With<GatherText>>,
) {
    let building = compas.is_some_and(|c| c.active);
    let aimed = match (building, helm.ship, players.single()) {
        (false, None, Ok(at)) => {
            let look =
                Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch) * Vec3::NEG_Z;
            let eyes = at.translation + Vec3::Y * 1.5;
            let from = eyes - look * rig.distance;
            bodies.iter().find_map(|(cave, body, place)| {
                let back = place.compute_affine().inverse();
                let (local, dir) = (back.transform_point3(from), back.transform_vector3(look));
                let (cell, _) = body.grid.raycast(local, dir, rig.distance + GATHER_REACH)?;
                let ore = ore_of(body.grid.get(cell))?;
                let middle = place.transform_point(body.grid.center(cell));
                (middle.distance(eyes) < GATHER_REACH - 0.3).then_some((cave.frame, cell, ore))
            })
        }
        _ => None,
    };
    for mut hint in &mut hints {
        hint.set_if_neq(crate::ui::shown(aimed.is_some()));
    }
    if let Some((_, _, ore)) = aimed {
        for mut text in &mut texts {
            crate::ui::set_text(
                &mut text,
                format!(
                    "{}{} : {} (+{})",
                    crate::ui::press("E"),
                    t("take out", "extraire"),
                    ore.name(french()),
                    ore.worth()
                ),
            );
        }
    }
    if let (Some((cave, cell, _)), true, Some(connection)) =
        (aimed, keys.just_pressed(KeyCode::KeyE), &connection)
    {
        connection.send(ClientMessage::Gather {
            cave,
            at: cell.to_array(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stone_has_its_paint_and_ores_are_known_by_it() {
        let mut grid = Grid::new(0.5);
        let terrain = mmo_protocol::nav::Nav::new()
            .beacons
            .iter()
            .enumerate()
            .find_map(|(id, _)| mmo_protocol::nav::Nav::new().body(id as u32))
            .unwrap()
            .2;
        paints(&terrain, &mut grid);
        for ore in ORES {
            let voxel = voxel_of(Stone::Ore(ore));
            assert_eq!(ore_of(voxel), Some(ore));
            assert!(grid.paint_count() as Voxel >= voxel);
        }
        for stone in [
            Stone::Rock(0),
            Stone::Rock(2),
            Stone::Crystal(0),
            Stone::Crystal(1),
        ] {
            assert_eq!(ore_of(voxel_of(stone)), None);
            assert!(grid.paint_count() as Voxel >= voxel_of(stone));
        }
    }
}
