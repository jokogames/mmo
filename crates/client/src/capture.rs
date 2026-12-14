//! `--capture <file.png>`: connects, waits a moment in the game, saves a screenshot and quits.
//! For checking what the game looks like without anyone at the keyboard. `--scenario` sets the
//! scene:
//!
//! - `arrival`: the picture at 1.6 s, with the objective's message and the journal's notice.
//! - `port`: the player at the spaceport's entrance, looking at their ship.
//! - `sky`: the view tilted up, at the night sky over the deck.
//! - `journal`: the journal open.
//! - `build`: build mode, the Compas over the promenade, a small column of gold set before it.
//! - `ship`: a small ship started with the Compas on the first pad and built voxel by voxel, then
//!   seen from the deck.
//! - `ship-fly`: the same ship, its controls taken: it rises, flies out of the spaceport's mouth
//!   and on at full thrust; the picture from behind it, its place and speed printed.
//! - `board`: the player walks (runs) the guided way from the arrival point to the ship; how long
//!   it took and whether the quest was done are printed. The picture is taken at the ship.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use crate::journal::Journal;
use crate::player::{Autopilot, CameraRig, Player};
use crate::station::{ARRIVAL, Deck};
use crate::{Screen, Session};

#[derive(Resource)]
pub struct Capture(pub Option<String>);

#[derive(Resource)]
pub struct CaptureScenario {
    pub name: Option<String>,
    pub step: u32,
}

type ShipsInScene<'w, 's> = Query<
    'w,
    's,
    (
        &'static crate::ship::Ship,
        &'static mut crate::voxel::VoxelBody,
        &'static Transform,
    ),
    (Without<Player>, Without<crate::station::Insides>),
>;

/// What a scenario needs of the ships: the connection, the controls, the sticks.
#[derive(bevy::ecs::system::SystemParam)]
struct Pilot<'w> {
    connection: Option<Res<'w, crate::net::Connection>>,
    helm: Option<ResMut<'w, crate::ship::Helm>>,
    sticks: ResMut<'w, crate::ship::HelmInput>,
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (scenario, capture).run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        );
    }
}

/// Seconds after arrival (the loading screen gone) when the picture is taken.
fn after(scenario: &CaptureScenario) -> f64 {
    match scenario.name.as_deref() {
        Some("board") => 30.0,
        Some("arrival") => 1.6,
        _ => 14.0,
    }
}

fn capture(
    mut commands: Commands,
    mut wanted: ResMut<Capture>,
    scenario: Res<CaptureScenario>,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    mut frames: Local<std::collections::VecDeque<f64>>,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    frames.push_back(elapsed);
    while frames.front().is_some_and(|t| elapsed - t > 2.0) {
        frames.pop_front();
    }
    let done = scenario.name.as_deref() == Some("board") && scenario.step >= 3;
    if elapsed < after(&scenario) && !done {
        return;
    }
    let Some(path) = wanted.0.take() else {
        return;
    };
    println!(
        "capture: {:.0} frames a second over the last two, the last {:.0} ms",
        frames.len() as f64 / 2.0,
        time.delta_secs() * 1000.0
    );
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}

/// A small ship, as a player would set it voxel by voxel around its core: a fuselage tapering to
/// the nose (-z), swept wings, a canopy, engines glowing at the tail. Its voxels and paints.
pub fn little_ship(grid: &crate::voxel::Grid) -> Vec<(IVec3, crate::voxel::Voxel)> {
    use crate::voxel::Finish;
    let pick = |finish: Finish, k: usize| {
        let paints = grid.paints_of(finish);
        paints.get(k).or(paints.last()).copied().unwrap_or(1)
    };
    let (hull, trim, glass, light) = (
        pick(Finish::Polished, 0),
        pick(Finish::Metal, 0),
        pick(Finish::Glass, 0),
        pick(Finish::Glow, 0),
    );
    let mut voxels = Vec::new();
    for z in -14..=10 {
        // Wide at the back, a point at the nose.
        let t = (z + 14) as f32 / 24.0;
        let (w, h) = (1.0 + 3.0 * t.sqrt(), 0.8 + 1.8 * t.sqrt());
        for y in -3i32..=3 {
            for x in -4i32..=4 {
                let (fx, fy) = (x as f32 / w, y as f32 / h);
                if fx * fx + fy * fy > 1.0 || (x, y, z) == (0, 0, 0) {
                    continue;
                }
                let paint = if y >= 1 && (-8..=-2).contains(&z) {
                    glass
                } else if z == 10 && y.abs() <= 1 && x.abs() >= 1 {
                    light
                } else if y == 0 && x.abs() as f32 >= w - 1.0 {
                    trim
                } else {
                    hull
                };
                voxels.push((IVec3::new(x, y, z), paint));
            }
        }
    }
    // Swept wings, gilded at their tips.
    for z in 0..=9 {
        let span = 4 + (z * 4) / 3;
        for x in 4..=span {
            for side in [-1, 1] {
                let paint = if x >= span - 1 { trim } else { hull };
                voxels.push((IVec3::new(x * side, -1, z), paint));
            }
        }
    }
    // A fin.
    for z in 5..=10 {
        for y in 3..=(3 + (z - 5) / 2 + 1) {
            voxels.push((IVec3::new(0, y, z), trim));
        }
    }
    voxels
}

#[allow(clippy::too_many_arguments)]
fn scenario(
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    mut wanted: ResMut<CaptureScenario>,
    deck: Res<Deck>,
    rig: Option<ResMut<CameraRig>>,
    autopilot: Option<ResMut<Autopilot>>,
    journal: Option<ResMut<Journal>>,
    mut players: Query<(&mut Player, &mut Transform)>,
    compas: Option<ResMut<crate::compas::Compas>>,
    mut insides: Query<&mut crate::voxel::VoxelBody, With<crate::station::Insides>>,
    mut ships: ShipsInScene,
    mut route: Local<Vec<Vec3>>,
    mut started: Local<f64>,
    mut pilot: Pilot,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    let (Some(mut rig), Some(mut autopilot), Some(mut journal), Ok((mut player, mut transform))) =
        (rig, autopilot, journal, players.single_mut())
    else {
        return;
    };
    match (wanted.name.as_deref(), wanted.step) {
        (Some("port"), 0) if elapsed > 1.0 => {
            transform.translation = Vec3::new(4.0, 0.0, -114.0);
            player.heading = 0.0;
            rig.yaw = 0.25;
            rig.pitch = -0.12;
            rig.distance = 5.0;
            wanted.step = 1;
        }
        (Some("sky"), 0) if elapsed > 1.0 => {
            transform.translation = Vec3::new(6.0, 0.0, -50.0);
            rig.pitch = 0.85;
            rig.distance = 3.0;
            wanted.step = 1;
        }
        (Some(name), 0) if name.starts_with("at:") && elapsed > 1.0 => {
            // `at:x,z,yaw,pitch,distance`: the player placed there, the view set so.
            let v: Vec<f32> = name[3..]
                .split(',')
                .filter_map(|n| n.parse().ok())
                .collect();
            if v.len() == 5 {
                transform.translation = Vec3::new(v[0], 0.0, v[1]);
                player.heading = v[2];
                rig.yaw = v[2];
                rig.pitch = v[3];
                rig.distance = v[4];
            }
            wanted.step = 1;
        }
        (Some("build"), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body)) = (compas, insides.single_mut()) {
                transform.translation = Vec3::new(6.0, 0.0, -36.0);
                compas.fly_out(Vec3::new(4.5, 2.2, -42.0));
                rig.yaw = 0.0;
                rig.pitch = -0.3;
                // A column of gold, voxel by voxel, as a player would set it.
                for y in 0..10 {
                    for x in 16..19 {
                        for z in -186..-183 {
                            body.set(IVec3::new(x, y, z), 7);
                        }
                    }
                }
            }
            wanted.step = 1;
        }
        (Some("ship" | "ship-fly"), 0) if elapsed > 1.0 => {
            // On the first pad, a step up off the deck: the ship rests on its lowest voxels.
            transform.translation = Vec3::new(10.0, 0.0, -141.0);
            player.heading = 0.5;
            rig.yaw = 0.45;
            rig.pitch = -0.3;
            rig.distance = 3.5;
            if let Some(connection) = &pilot.connection {
                connection.send(mmo_protocol::ClientMessage::NewShip {
                    place: crate::ship::place_of(&Transform::from_xyz(6.125, 0.875, -150.125)),
                });
            }
            wanted.step = 1;
        }
        (Some(name @ ("ship" | "ship-fly")), 1) => {
            let fly = name == "ship-fly";
            let Some((ship, mut body, _)) =
                ships.iter_mut().find(|(s, _, _)| s.owner == session.name)
            else {
                return;
            };
            let id = ship.id;
            for (at, voxel) in little_ship(&body.grid) {
                body.set(at, voxel);
                if let Some(connection) = &pilot.connection {
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: at.to_array(),
                            voxel,
                            ship: Some(id),
                        },
                    });
                }
            }
            if fly && let (Some(connection), Some(helm)) = (&pilot.connection, pilot.helm.as_mut())
            {
                helm.ask(connection, id);
            }
            *started = elapsed;
            wanted.step = 2;
        }
        (Some("ship-fly"), 2) => {
            let Some(helm) = pilot.helm.as_ref() else {
                return;
            };
            if helm.ship.is_none() {
                return;
            }
            // Up off the pad, out through the mouth, then on at full thrust, banking.
            let t = elapsed - *started;
            pilot.sticks.0 = Some(if t < 2.5 {
                (Vec3::Y, Vec3::ZERO, false)
            } else if t < 7.0 {
                (Vec3::NEG_Z, Vec3::ZERO, false)
            } else {
                (Vec3::NEG_Z, Vec3::new(0.05, 0.08, 0.25), true)
            });
            if let Some((_, _, at)) = ships.iter().find(|(s, _, _)| s.owner == session.name)
                && elapsed > after(&wanted) - 0.1
            {
                println!(
                    "ship-fly: at {:.0?} in the station's frame, {:.0} m/s",
                    at.translation,
                    helm.speed()
                );
                wanted.step = 3;
            }
        }
        (Some("journal"), 0) if elapsed > 1.0 => {
            journal.open = true;
            wanted.step = 1;
        }
        (Some("board"), 0) if elapsed > 1.0 => {
            let boarding = crate::journal::own_boarding_spot(&session);
            *route = deck.path(ARRIVAL, boarding);
            route.push(boarding);
            *started = elapsed;
            wanted.step = 1;
        }
        (Some("board"), 1) => {
            // Along the guided way, one cell's centre after another.
            while let Some(next) = route.first().copied() {
                if transform.translation.with_y(0.0).distance(next) < 0.6 {
                    route.remove(0);
                } else {
                    break;
                }
            }
            autopilot.0 = route.first().copied();
            let heading = player.heading;
            rig.yaw += (heading - rig.yaw) * 0.1;
            if journal.quests.iter().all(|q| q.done) {
                println!(
                    "board: quest done after {:.1} s of running, at {:.1} m from the ramp's foot",
                    elapsed - *started,
                    transform
                        .translation
                        .distance(crate::journal::own_boarding_spot(&session))
                );
                autopilot.0 = None;
                wanted.step = 2;
            } else if elapsed - *started > 25.0 {
                println!("board: the ship was not reached in 25 s");
                autopilot.0 = None;
                wanted.step = 3;
            }
        }
        // A moment for the message, then the picture.
        (Some("board"), 2)
            if journal
                .done_at
                .is_some_and(|(at, _)| time.elapsed_secs_f64() - at > 1.0) =>
        {
            wanted.step = 3;
        }
        _ => {}
    }
}
