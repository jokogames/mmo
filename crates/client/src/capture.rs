//! `--capture <file.png>`: connects, waits a moment in the game, saves a screenshot and quits.
//! For checking what the game looks like without anyone at the keyboard. `--scenario` sets the
//! scene:
//!
//! - `arrival`: the picture at 1.6 s, with the objective's message and the journal's notice.
//! - `port`: the player further in the hangar, looking along the ships.
//! - `resume`: nothing done: wherever the player of that name was left.
//! - `sky`: the view tilted up, at the night sky over the deck.
//! - `journal`: the journal open; `places`: the navigation open, on foot.
//! - `build`: build mode, the Compas over the promenade, a small column of gold set before it.
//! - `ship`: a small ship started with the Compas on the first pad and built voxel by voxel, then
//!   seen from the deck.
//! - `launch`: the player runs the guided way to their shuttle and takes its controls: the
//!   picture as it leaves the hangar by itself.
//! - `mine`: the same, then the shuttle carried to the asteroid's face (here only), its laser on.
//! - `trip`: nothing but a right click on the first bookmark: the autopilot takes the player from
//!   where they stand to the ground there. A picture at each step (`<file>-<step>.png`), the last
//!   once the autopilot is off.
//!   `trip:<beacon>` goes to another place (`trip:0` home, from a world's ground).
//! - `from:x,y,z,yaw,pitch`: the station seen from a point outside.
//! - `ground`: for a player left on a world, a run of some 60 m over it.
//! - `board`: the player walks (runs) the guided way from the arrival point to the ship; how long
//!   it took and whether the quest was done are printed. The picture is taken at the ship.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use crate::journal::Journal;
use crate::player::{Autopilot, CameraRig, Player};
use crate::station::Deck;
use crate::travel::Phase;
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

/// What a scenario needs of the ships: the connection, the controls.
#[derive(bevy::ecs::system::SystemParam)]
struct Pilot<'w> {
    connection: Option<Res<'w, crate::net::Connection>>,
    helm: Option<ResMut<'w, crate::ship::Helm>>,
    travel: Option<ResMut<'w, crate::travel::Autopilot>>,
    cosmos: Res<'w, crate::space::Cosmos>,
    panel: ResMut<'w, crate::travel::NavPanel>,
    passage: Res<'w, crate::travel::Passage>,
}

/// Where a travel scenario goes: the beacon, by its English name.
fn destination(scenario: &str) -> &'static str {
    match scenario {
        "warp" | "portal" | "stop" | "stopped" => "Jupiter's portal",
        "saturn" => "Saturn",
        _ => "Proxima Centauri",
    }
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (scenario, trip, capture)
                .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        );
    }
}

/// Seconds after arrival (the loading screen gone) when the picture is taken.
fn after(scenario: &CaptureScenario) -> f64 {
    match scenario.name.as_deref() {
        Some("board") => 30.0,
        Some("launch" | "mine") => 120.0,
        Some(
            "warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "return" | "panel"
            | "tunnel" | "stop" | "stopped",
        ) => 600.0,
        Some(s) if s.starts_with("trip") => 900.0,
        Some("ground") => 14.0,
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
    let done =
        (scenario.name.as_deref() == Some("board") && scenario.step >= 3) || scenario.step >= 9;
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

/// The whole trip to the first bookmark, the autopilot alone at work.
#[allow(clippy::too_many_arguments)]
fn trip(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    cosmos: Res<crate::space::Cosmos>,
    wanted: Res<Capture>,
    passage: Res<crate::travel::Passage>,
    panel: Res<crate::travel::NavPanel>,
    mut scenario: ResMut<CaptureScenario>,
    mut travel: ResMut<crate::travel::Autopilot>,
    players: Query<(&crate::player::Footing, &Transform), With<Player>>,
    flown: Query<&crate::ship::Ship, With<crate::ship::Helmed>>,
    mut taken: Local<Vec<String>>,
    mut since: Local<f64>,
) {
    let Some(to) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("trip"))
    else {
        return;
    };
    let to = to.strip_prefix(':').and_then(|id| id.parse().ok());
    if scenario.step >= 8 {
        return;
    }
    let now = time.elapsed_secs_f64();
    let elapsed = now - arrived.0;
    let (Ok((footing, at)), Some(&to)) =
        (players.single(), to.as_ref().or(panel.bookmarks.first()))
    else {
        return;
    };
    if scenario.step == 0 {
        if elapsed > 2.0 {
            println!("travel: off to {to} from {:?}", at.translation);
            travel.engage_on_foot(&cosmos, to, footing.frame, now);
            scenario.step = 1;
        }
        return;
    }
    let universe = session.universe_time(&time);
    let warp = flown.single().ok().and_then(|s| s.warp);
    let high = warp.and_then(|w| cosmos.nav.altitude(&w, universe));
    let step = match (&travel.phase, high) {
        (_, Some(high)) => [
            4_000_000.0,
            600_000.0,
            90_000.0,
            12_000.0,
            1_500.0,
            120.0,
            15.0,
        ]
        .iter()
        .rposition(|h| high < *h)
        .map(|k| format!("down{k}")),
        (Phase::Walking, _) => Some(format!("walk{}", ((elapsed - 2.0) / 8.0) as u32)),
        (Phase::Warping, _) => warp
            .filter(|w| universe > w.start + w.duration * 0.93)
            .map(|w| format!("boost{}", w.to)),
        _ if passage.in_tunnel(now - 1.2) => Some("tunnel".into()),
        (Phase::Idle, _) => {
            if *since == 0.0 {
                println!(
                    "travel: autopilot off after {:.1} s, the player at {:?} in {:?}",
                    elapsed - 2.0,
                    at.translation,
                    footing.frame
                );
                *since = now;
            }
            if now - *since > 6.0 {
                scenario.step = 9;
            }
            (now - *since > 2.0).then(|| "there".into())
        }
        _ => None,
    };
    if let (Some(step), Some(path)) = (step, &wanted.0)
        && !taken.contains(&step)
    {
        println!("travel: {step} at {:.1} s", elapsed - 2.0);
        let path = path.replace(".png", &format!("-{step}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        taken.push(step);
    }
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

/// The way on foot from where the player stands to the hangar's entrance (none from the hangar).
fn to_entrance(deck: &Deck, from: Vec3) -> Vec<Vec3> {
    if mmo_protocol::rules::in_hangar(from.to_array()) {
        return Vec::new();
    }
    let entrance = mmo_protocol::rules::ENTRANCE;
    deck.walk([from.x, from.z], [entrance[0], entrance[2]])
        .into_iter()
        .map(|p| Vec3::new(p[0], 0.0, p[1]))
        .collect()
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
            transform.translation = Vec3::new(-20.0, 0.0, -100.0);
            player.heading = 0.0;
            rig.yaw = 0.25;
            rig.pitch = -0.12;
            rig.distance = 5.0;
            wanted.step = 1;
        }
        (Some(name), 0) if name.starts_with("from:") && elapsed > 1.0 => {
            let v: Vec<f32> = name[5..]
                .split(',')
                .filter_map(|n| n.parse().ok())
                .collect();
            if let (&[x, y, z, yaw, pitch], Some(mut compas)) = (v.as_slice(), compas) {
                compas.fly_out(Vec3::new(x, y, z));
                rig.yaw = yaw;
                rig.pitch = pitch;
            }
            wanted.step = 1;
        }
        (Some("ground"), 0) if elapsed > 2.0 => {
            let ahead = Quat::from_rotation_y(player.heading) * Vec3::NEG_Z;
            autopilot.0 = Some(transform.translation + ahead * 60.0);
            rig.yaw = player.heading + 0.5;
            rig.pitch = -0.15;
            println!("travel: from {:?}", transform.translation);
            wanted.step = 1;
        }
        (Some("ground"), 1) if elapsed > 13.0 => {
            println!("travel: to {:?}", transform.translation);
            wanted.step = 2;
        }
        (Some("sky"), 0) if elapsed > 1.0 => {
            transform.translation = Vec3::new(10.0, 0.0, -32.0);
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
        (Some("ship"), 0) if elapsed > 1.0 => {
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
        (Some("ship"), 1) => {
            let Some((ship, mut body, _)) = ships
                .iter_mut()
                .find(|(s, _, _)| !s.starter && s.owner == session.name)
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
            *started = elapsed;
            wanted.step = 2;
        }
        (
            Some(
                "launch" | "mine" | "warp" | "portal" | "saturn" | "proxima" | "proxima-end"
                | "return" | "panel" | "tunnel" | "stop" | "stopped",
            ),
            0,
        ) if elapsed > 1.0 => {
            // The guided way to the hangar, then its lanes to the pad, clear of the ships.
            let pad = session
                .welcome
                .ships
                .iter()
                .find(|s| s.starter && s.owner == session.name)
                .and_then(|s| s.home);
            *route = to_entrance(&deck, transform.translation);
            if let Some(pad) = pad {
                route.extend(
                    mmo_protocol::rules::walk_to_pad(pad)
                        .into_iter()
                        .map(Vec3::from_array),
                );
            }
            *started = elapsed;
            wanted.step = 1;
        }
        (
            Some(
                "launch" | "mine" | "warp" | "portal" | "saturn" | "proxima" | "proxima-end"
                | "return" | "panel" | "tunnel" | "stop" | "stopped",
            ),
            1,
        ) => {
            // Running the guided way to the shuttle, then F.
            while let Some(next) = route.first().copied() {
                if transform.translation.with_y(0.0).distance(next) < 0.6 {
                    route.remove(0);
                } else {
                    break;
                }
            }
            autopilot.0 = route.first().copied();
            rig.yaw += (player.heading - rig.yaw) * 0.1;
            if route.is_empty() {
                autopilot.0 = None;
                let own = ships
                    .iter()
                    .find(|(s, _, _)| s.starter && s.owner == session.name)
                    .map(|(s, _, _)| s.id);
                if let (Some(id), Some(connection), Some(helm)) =
                    (own, &pilot.connection, pilot.helm.as_mut())
                {
                    println!("launch: at the shuttle after {:.1} s", elapsed - *started);
                    helm.ask(connection, id);
                }
                *started = elapsed;
                wanted.step = 2;
            } else if elapsed - *started > 60.0 {
                println!("launch: the shuttle was not reached in 60 s");
                wanted.step = 9;
            }
        }
        (
            Some(
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "return"
                | "panel" | "tunnel" | "stop" | "stopped"),
            ),
            2,
        ) => {
            let (Some(helm), Some(travel)) = (pilot.helm.as_mut(), pilot.travel.as_mut()) else {
                return;
            };
            let t = elapsed - *started;
            if helm.ship.is_none() || helm.launching() > 0 {
                if t > 40.0 {
                    println!("travel: not out of the hangar");
                    wanted.step = 9;
                }
                return;
            }
            let to = destination(name);
            let id = pilot.cosmos.nav.beacons.iter().position(|b| b.en == to);
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            if let (Some(id), Some((ship, _, at))) = (id, flown) {
                if name == "panel" {
                    // The navigation list open, Proxima picked in it.
                    pilot.panel.open = true;
                    pilot.panel.picked = Some(id as u16);
                    *started = elapsed;
                    wanted.step = 4;
                    return;
                }
                println!("travel: autopilot to {to} after {t:.1} s");
                travel.engage(
                    &pilot.cosmos,
                    id as u16,
                    ship.frame,
                    at.translation,
                    elapsed,
                );
                *started = elapsed;
                wanted.step = 3;
            }
        }
        (
            Some(
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "return"
                | "panel" | "tunnel" | "stop" | "stopped"),
            ),
            3,
        ) => {
            let Some(travel) = pilot.travel.as_ref() else {
                return;
            };
            let t = elapsed - *started;
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            let warping = flown.is_some_and(|(s, _, _)| s.warp.is_some());
            let phase = travel.phase.clone();
            let shown = pilot.cosmos.shown;
            let done = match name {
                // Well into the warp.
                "warp" => warping && t > 40.0,
                // Out of the warp, the ring ahead.
                "portal" => !travel.engaged() && t > 5.0,
                // Between the two portals.
                "tunnel" => pilot.passage.in_tunnel(time.elapsed_secs_f64() - 1.2),
                // Stopped in the middle of the way.
                "stop" | "stopped" => flown.is_some_and(|(s, _, _)| {
                    matches!(s.frame, mmo_protocol::nav::Frame::Open { .. })
                }),
                // Out of the portal, at Proxima.
                "proxima" => shown == mmo_protocol::nav::PROXIMA && !warping,
                _ => !travel.engaged() && t > 5.0,
            };
            let universe = session.universe_time(&time);
            if name.starts_with("stop")
                && flown.is_some_and(|(s, _, _)| {
                    s.warp
                        .is_some_and(|w| universe > w.start + w.duration * 0.5)
                })
                && let Some(helm) = pilot.helm.as_mut()
            {
                helm.stop = true;
            }
            if done
                && name == "return"
                && shown == mmo_protocol::nav::PROXIMA
                && let (Some(travel), Some((ship, _, at))) = (pilot.travel.as_mut(), flown)
            {
                // There, and now back to the station.
                println!("travel: at Proxima after {t:.1} s, back to the station");
                travel.engage(&pilot.cosmos, 0, ship.frame, at.translation, elapsed);
                *started = elapsed;
                return;
            }
            if done {
                println!("travel: {name} after {t:.1} s ({phase:?})");
                *started = elapsed;
                wanted.step = 4;
            } else if t > 240.0 {
                println!("travel: {name} not reached ({phase:?})");
                wanted.step = 9;
            }
        }
        (Some("warp" | "tunnel"), 4) => wanted.step = 9,
        (Some("stop"), 4) if elapsed - *started > 3.0 => {
            // Then on again from there, to the end.
            let flown = ships
                .iter()
                .find(|(s, _, _)| s.starter && s.owner == session.name);
            let id = pilot
                .cosmos
                .nav
                .beacons
                .iter()
                .position(|b| b.en == "Jupiter");
            if let (Some(travel), Some((ship, _, at)), Some(id)) =
                (pilot.travel.as_mut(), flown, id)
            {
                println!("travel: stopped at {:?}, on to Jupiter", ship.frame);
                travel.engage(
                    &pilot.cosmos,
                    id as u16,
                    ship.frame,
                    at.translation,
                    elapsed,
                );
                *started = elapsed;
                wanted.step = 5;
            }
        }
        (Some("stop"), 5) if elapsed - *started > 5.0 => {
            if pilot.travel.as_ref().is_some_and(|t| !t.engaged()) {
                println!("travel: at Jupiter after {:.1} s", elapsed - *started);
                wanted.step = 9;
            }
        }
        (
            Some("portal" | "saturn" | "proxima" | "proxima-end" | "return" | "stopped" | "panel"),
            4,
        ) if elapsed - *started > 3.0 => {
            wanted.step = 9;
        }
        (Some(name @ ("launch" | "mine")), 2) => {
            let launch_only = name == "launch";
            let Some(helm) = pilot.helm.as_mut() else {
                return;
            };
            let t = elapsed - *started;
            if helm.ship.is_none() {
                if t > 8.0 {
                    println!("launch: the controls were not given");
                    wanted.step = 9;
                }
                return;
            }
            // The picture of the launch as it leaves by the mouth.
            if launch_only && helm.launching() <= 2 && t > 4.5 {
                println!("launch: leaving the hangar after {t:.1} s");
                wanted.step = 9;
            }
            if !launch_only && helm.launching() == 0 {
                // Carried to the asteroid's face (here only: the server keeps where it was).
                let rock = Vec3::from_array(mmo_protocol::rules::ASTEROID_CENTER);
                let spot = rock + Vec3::new(0.25, -0.55, 0.8).normalize() * 480.0;
                helm.teleport = Some(Transform::from_translation(spot).looking_at(rock, Vec3::Y));
                helm.fire = true;
                *started = elapsed;
                wanted.step = 3;
            }
        }
        (Some("mine"), 3) if elapsed - *started > 2.5 => {
            wanted.step = 9;
        }
        (Some("journal"), 0) if elapsed > 1.0 => {
            journal.open = true;
            wanted.step = 1;
        }
        (Some("places"), 0) if elapsed > 1.0 => {
            pilot.panel.open = true;
            pilot.panel.picked = Some(4);
            wanted.step = 1;
        }
        (Some("board"), 0) if elapsed > 1.0 => {
            let boarding = crate::journal::own_boarding_spot(&session);
            let pad = boarding - Vec3::X * 5.5;
            *route = to_entrance(&deck, transform.translation);
            route.extend(
                mmo_protocol::rules::walk_to_pad(pad.to_array())
                    .into_iter()
                    .map(Vec3::from_array),
            );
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
