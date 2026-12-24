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
//! - `logic`: the same, before a row of logic voxels linked together and a door, its activator
//!   turned on (all taken away again on the server just before the picture).
//!   `logic-near`: close by, a second row over it left unlinked, the lasers firing up.
//! - `laser`: a ship in the hangar before a pulling laser (`laser-push`: a pushing one); how far
//!   it went is printed.
//! - `drone`: a mining drone set in the hangar and turned on, followed on its round: a picture at
//!   each step (`<file>-<step>.png`), the last once it is back and unloaded; what of the station
//!   it went through is printed.
//! - `ship`: a small ship started with the Compas on the first pad and built voxel by voxel, then
//!   seen from the deck.
//! - `launch`: the player runs the guided way to their shuttle and takes its controls: the
//!   picture as it leaves the hangar by itself.
//! - `mine`: the same, then the shuttle carried to the asteroid's face (here only), its laser on.
//! - `trip`: nothing but a right click on the first bookmark: the autopilot takes the player from
//!   where they stand to the ground there. A picture at each step (`<file>-<step>.png`), the last
//!   once the autopilot is off.
//!   `trip:<beacon>` goes to another place (`trip:0` home, from a world's ground), by its number
//!   or a part of its English name.
//! - `platform` (`--name Special`): Special's platform: a picture (`<file>-<step>.png`) from where
//!   one arrives, from over it, and at each experiment, its activators turned.
//! - `views:<file>`: one picture (`<file>-<name>.png`) from each view a file lists (see `views`).
//! - `from:x,y,z,yaw,pitch`: the station seen from a point outside.
//! - `ground`: for a player left on a world, a run of some 60 m over it.
//! - `board`: the player walks (runs) the guided way from the arrival point to the ship; how long
//!   it took and whether the quest was done are printed. The picture is taken at the ship.
//!
//! `--watch <file.png>`, with any of them: every frame is compared with the ones before and after
//! it; what shows, or is gone, for one frame only (a blink, a flash) is printed, and the frame
//! saved as `<file>-blink<n>.png`, the one before it as `<file>-blink<n>-before.png`.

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
        "leap" => "Sirius",
        _ => "Proxima Centauri",
    }
}

/// What to open over the picture (`--show`): `settings:<page>`, `materials:<family>` (build mode,
/// the catalogue open), `nav:<tab>[,<beacon>]` (0 the system, 1 the bookmarks, 2 the
/// stars; the beacon picked, else the first bookmark), `menu:x,y` or
/// `infos:x,y` (a right click there), `pause` (the menu of Escape).
#[derive(Resource)]
pub struct Show(pub Option<String>);

/// Where to save the frames that blink (`--watch`).
#[derive(Resource)]
pub struct Watch(pub Option<String>);

/// A frame seen by the watch: when, a pixel in sixteen of it, their brightness, and the picture.
struct Seen {
    at: f64,
    light: Vec<u8>,
    image: Image,
}

#[derive(Resource, Default)]
struct Frames {
    last: std::collections::VecDeque<Seen>,
    /// The mean brightness when it was last printed.
    told: f32,
    blinks: usize,
}

/// A pixel changed by so much, and back within so much, blinks; so many of them (a share of the
/// picture) make a blink worth telling.
const BLINK: u8 = 26;
const BACK: u8 = 9;
const BLINKING: f32 = 0.002;

fn watch_frames(
    mut commands: Commands,
    watched: Res<Watch>,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
) {
    let at = time.elapsed_secs_f64() - arrived.0;
    if watched.0.is_none() || at < 1.0 {
        return;
    }
    commands.spawn(Screenshot::primary_window()).observe(
        move |shot: On<ScreenshotCaptured>, watched: Res<Watch>, mut frames: ResMut<Frames>| {
            let image = &shot.image;
            let Some(data) = &image.data else {
                return;
            };
            let light: Vec<u8> = data
                .chunks_exact(image.width() as usize * 4)
                .step_by(4)
                .flat_map(|line| line.as_chunks::<16>().0)
                .map(|p| ((u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])) / 3) as u8)
                .collect();
            let mean = light.iter().map(|v| f32::from(*v)).sum::<f32>() / light.len() as f32;
            if (mean - frames.told).abs() > 12.0 {
                println!("watch: at {at:.2} s, the picture's brightness is {mean:.0}");
                frames.told = mean;
            }
            frames.last.push_back(Seen {
                at,
                light,
                image: image.clone(),
            });
            if frames.last.len() < 3 {
                return;
            }
            let [before, now, after] = [0, 1, 2].map(|k| &frames.last[k]);
            let blinking = (before.light.iter().zip(&now.light).zip(&after.light))
                .filter(|((a, b), c)| a.abs_diff(**b) > BLINK && a.abs_diff(**c) < BACK)
                .count();
            let share = blinking as f32 / now.light.len() as f32;
            if share > BLINKING {
                println!(
                    "watch: a blink at {:.2} s, {:.1} % of the picture",
                    now.at,
                    share * 100.0
                );
                if frames.blinks < 12
                    && let Some(path) = &watched.0
                {
                    for (seen, what) in [(before, "-before"), (now, "")] {
                        let name = format!("-blink{}{what}.png", frames.blinks);
                        if let Ok(picture) = seen.image.clone().try_into_dynamic() {
                            picture.to_rgb8().save(path.replace(".png", &name)).ok();
                        }
                    }
                }
                frames.blinks += 1;
            }
            frames.last.pop_front();
        },
    );
}

pub struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>().add_systems(
            Update,
            watch_frames.run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        );
        app.add_systems(
            Update,
            (
                scenario,
                trip,
                drone,
                (platform, views).before(crate::space::Step::Physics),
                build_house,
                open_over,
                capture,
            )
                .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
        )
        .add_systems(
            PostUpdate,
            (watch, watch_drone)
                .after(crate::player::follow_camera)
                .before(TransformSystems::Propagate)
                .run_if(in_state(Screen::Playing)),
        );
    }
}

/// `base`: the view before the nearest base.
/// `cave`, `cave-out`: in the nearest cave's great hall, or over its hill.
/// `wild:<size>[:<plan>]`: on the ground of a world, the view beside its nearest creature of that
/// size (0 to 2), of that plan if given (`flyer`, `crab`...), the one looked at first kept.
#[allow(clippy::too_many_arguments)]
fn watch(
    scenario: Res<CaptureScenario>,
    caves: Query<(&GlobalTransform, &crate::caves::CaveBody)>,
    known: Res<crate::caves::Caves>,
    creatures: Query<(Entity, &crate::fauna::Creature, &GlobalTransform)>,
    fauna: Res<crate::fauna::Fauna>,
    bases: Query<(&crate::ship::Ship, &GlobalTransform)>,
    mut cameras: Query<&mut Transform, With<crate::sky::MainCamera>>,
    mut kept: Local<Option<Entity>>,
) {
    // In the nearest cave's great hall, or over the cave.
    if let (Some(view @ ("cave" | "cave-out")), Ok(mut camera)) =
        (scenario.name.as_deref(), cameras.single_mut())
    {
        let from = camera.translation;
        // (Not before it is placed: a new body is at the origin for a frame.)
        if let Some((at, cave)) = caves
            .iter()
            .filter(|(at, _)| at.translation() != Vec3::ZERO)
            .min_by(|a, b| {
                a.0.translation()
                    .distance(from)
                    .total_cmp(&b.0.translation().distance(from))
            })
        {
            let (up, right) = (*at.up(), *at.right());
            let middle = at.translation();
            *camera = if view == "cave" {
                let hall = at.transform_point(cave.hall());
                Transform::from_translation(hall + up * 1.7 + right * 4.0)
                    .looking_at(hall + up * 1.2 - right * 6.0, up)
            } else {
                Transform::from_translation(middle + up * 45.0 + *at.back() * 75.0)
                    .looking_at(middle + up * 8.0, up)
            };
        } else if let Some(there) = known.nearest {
            // Over to it, for it to be built.
            *camera = Transform::from_translation(there + (from - there).normalize() * 60.0)
                .looking_at(there, Vec3::Y);
        }
        return;
    }
    if let Some(name) = scenario.name.as_deref()
        && name.starts_with("base")
        && let Ok(mut camera) = cameras.single_mut()
        && let Some((_, at)) = bases
            .iter()
            .filter(|(s, _)| s.base.is_some())
            .min_by(|a, b| {
                let far = |at: &GlobalTransform| at.translation().distance(camera.translation);
                far(a.1).total_cmp(&far(b.1))
            })
    {
        let (up, back) = (*at.up(), *at.back());
        // `base:<metres>`: the whole of a large one, from so far.
        let far = name[4..].trim_start_matches(':').parse::<f32>();
        let scale = far.map_or(1.0, |far| far / 14.0);
        let eye = at.translation() + (up * 4.5 + back * 12.0 + *at.right() * 6.0) * scale;
        let aim = at.translation() + up * 1.5 * scale.powf(1.15);
        *camera = Transform::from_translation(eye).looking_at(aim, up);
        return;
    }
    let wild = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("wild:"));
    let (size, plan) = wild.map_or((None, None), |s| match s.split_once(':') {
        Some((size, plan)) => (size.parse::<usize>().ok(), Some(plan.to_lowercase())),
        None => (s.parse::<usize>().ok(), None),
    });
    let (Some(size), Ok(mut camera)) = (size, cameras.single_mut()) else {
        return;
    };
    let from = camera.translation;
    let of = kept.and_then(|e| creatures.get(e).ok()).or_else(|| {
        creatures
            .iter()
            .filter(|(_, c, _)| c.class == size)
            .filter(|(_, c, _)| {
                plan.as_ref().is_none_or(|plan| {
                    fauna
                        .species(c)
                        .is_some_and(|s| format!("{:?}", s.plan).to_lowercase() == *plan)
                })
            })
            .min_by(|a, b| {
                let far = |at: &GlobalTransform| at.translation().distance(from);
                far(a.2).total_cmp(&far(b.2))
            })
    });
    let Some((entity, creature, at)) = of else {
        return;
    };
    let Some(species) = fauna.species(creature) else {
        return;
    };
    if *kept != Some(entity) {
        println!(
            "wild: {:?} {} {:.1} m long, {:.1} m high, {:.0} m off, of {}",
            species.plan,
            species.name,
            species.long,
            species.tall,
            at.translation().distance(from),
            creatures.iter().count(),
        );
        *kept = Some(entity);
    }
    let far = species.long.max(species.tall);
    let up = *at.up();
    let eye = at.translation()
        + at.rotation() * Vec3::new(0.75, 0.0, -1.0).normalize() * far * 1.5
        + up * far * 0.55;
    *camera = Transform::from_translation(eye)
        .looking_at(at.translation() + up * species.tall * 0.45, up);
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn open_over(
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    scenario: Res<CaptureScenario>,
    mut show: ResMut<Show>,
    mut settings: ResMut<crate::settings::Settings>,
    mut context: ResMut<crate::context::Context>,
    mut pause: ResMut<crate::pause::Pause>,
    (compas, mut belt, players, mut places): (
        Option<ResMut<crate::compas::Compas>>,
        ResMut<crate::inventory::Belt>,
        Query<&Transform, With<crate::player::Player>>,
        ResMut<crate::travel::NavPanel>,
    ),
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    if elapsed < 9.0 || (after(&scenario) > 20.0 && scenario.step < 4) {
        return;
    }
    let Some(what) = show.0.clone() else {
        return;
    };
    let (what, rest) = what.split_once(':').unwrap_or((&what, ""));
    let numbers: Vec<f32> = rest.split(',').filter_map(|n| n.parse().ok()).collect();
    match (what, numbers.as_slice()) {
        ("settings", page) => {
            let page = page.first().map_or(0, |p| *p as usize).min(3);
            settings.tab = crate::graphics::TABS[page].0;
            settings.open = true;
        }
        ("pause", _) => pause.open = true,
        ("infos", _) if context.open.is_some() => {
            if let Some(open) = &mut context.open {
                println!("menu: {} / {}", open.kind, open.title);
                open.unfold();
            }
        }
        ("materials", group) => {
            // The Compas out, over the player's head, and its catalogue open.
            if let (Some(mut compas), Ok(body)) = (compas, players.single()) {
                compas.fly_out(body.translation + Vec3::new(0.0, 2.5, 3.0));
            }
            belt.open = true;
            belt.show_group(group.first().map(|g| *g as usize));
        }
        ("nav", view) => {
            use crate::places::View;
            places.view = match view.first().map_or(0, |v| *v as usize) {
                1 => View::Kept,
                2 => View::Stars,
                _ => View::Here,
            };
            places.open = true;
            places.picked = view
                .get(1)
                .map(|b| *b as u32)
                .or(places.bookmarks.first().copied());
        }
        ("menu" | "infos", [x, y]) => {
            context.asked = Some(Vec2::new(*x, *y));
            if what == "infos" {
                return;
            }
        }
        _ => {}
    }
    show.0 = None;
}

/// Seconds after arrival (the loading screen gone) when the picture is taken.
fn after(scenario: &CaptureScenario) -> f64 {
    match scenario.name.as_deref() {
        Some("board") => 30.0,
        Some("launch" | "mine") => 120.0,
        Some(
            "warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap" | "return" | "panel"
            | "tunnel" | "stop" | "stopped",
        ) => 600.0,
        Some(s) if s.starts_with("trip") || s.starts_with("found") => 900.0,
        Some("ground") => 14.0,
        Some("drone" | "platform") => 240.0,
        Some(s) if s.starts_with("views:") => 900.0,
        Some("cave" | "cave-out") => 30.0,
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
    flown: Query<(&crate::ship::Ship, &Transform), With<crate::ship::Helmed>>,
    mut taken: Local<Vec<String>>,
    mut since: Local<f64>,
) {
    let Some(to) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("trip").or(s.strip_prefix("found")))
    else {
        return;
    };
    let to = to.strip_prefix(':').and_then(|to| {
        to.parse().ok().or_else(|| {
            let named = |b: &mmo_protocol::nav::Beacon| b.name(false).contains(to);
            let at = cosmos.nav.beacons.iter().position(named);
            at.map(|id| id as u32)
        })
    });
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
            if let Ok((ship, at)) = flown.single() {
                travel.engage(&cosmos, to, ship.frame, at.translation, now);
            } else {
                travel.engage_on_foot(&cosmos, to, footing.frame, now);
            }
            scenario.step = 1;
        }
        return;
    }
    let universe = session.universe_time(&time);
    let warp = flown.single().ok().and_then(|(s, _)| s.warp);
    let high = warp.and_then(|w| cosmos.nav.altitude(&w, universe));
    let step = match (&travel.phase, high) {
        (_, Some(high)) => [
            4_000_000.0,
            600_000.0,
            90_000.0,
            50_000.0,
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
        // Going round a wonder: every 9 seconds, five times.
        (Phase::Contemplate, _) => {
            if *since == 0.0 {
                *since = now;
            }
            let k = ((now - *since) / 9.0) as u32;
            if k > 4 {
                scenario.step = 9;
            }
            Some(format!("round{k}"))
        }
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
            // (Time to build, with `found`.)
            let built = scenario
                .name
                .as_deref()
                .is_some_and(|s| s.starts_with("found"));
            let wait = if built { 14.0 } else { 2.0 };
            if now - *since > wait + 4.0 {
                scenario.step = 9;
            }
            (now - *since > wait).then(|| "there".into())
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

/// A picture of the platform: its name, where the view is (on foot, or flying with the Compas),
/// its yaw and pitch, the activators turned before it (of the platform, by their cells), and how
/// long after it is taken, seconds.
type PlatformView = (&'static str, bool, [f32; 5], &'static [[i32; 3]], f64);

const PLATFORM: [PlatformView; 14] = [
    ("arrival", false, [0.0, 0.0, 28.5, 0.0, -0.12], &[], 5.0),
    ("over", true, [44.0, 30.0, 52.0, 0.7, -0.42], &[], 3.0),
    (
        "gates",
        false,
        [-24.0, 0.0, 11.5, 0.0, -0.1],
        &[[-102, 4, 41]],
        2.0,
    ),
    (
        "counter",
        false,
        [-8.0, 0.0, 11.5, 0.0, -0.1],
        &[[-32, 4, 41]],
        9.0,
    ),
    (
        "digits",
        false,
        [8.0, 0.0, 11.5, 0.0, -0.1],
        &[[32, 4, 41]],
        5.5,
    ),
    ("traffic", false, [24.0, 0.0, 11.5, 0.0, -0.05], &[], 3.0),
    ("door", false, [-24.0, 0.0, -4.0, 0.0, -0.1], &[], 11.0),
    (
        "safe",
        false,
        [-8.0, 0.0, -4.5, 0.0, -0.1],
        &[[-41, 4, -23], [-29, 4, -23], [-23, 4, -23]],
        3.0,
    ),
    (
        "alight",
        false,
        [8.0, 0.0, -5.0, 0.0, -0.1],
        &[
            [21, 2, -36],
            [27, 2, -36],
            [24, 5, -36],
            [21, 8, -36],
            [27, 8, -36],
        ],
        3.0,
    ),
    (
        "crane",
        false,
        [24.0, 0.0, -3.0, 0.0, 0.1],
        &[[96, 4, -20]],
        6.0,
    ),
    ("pong", true, [-20.0, 4.0, -12.0, 0.0, -0.3], &[], 3.0),
    (
        "organ",
        true,
        [5.0, 7.0, -10.0, 0.0, -0.4],
        &[[20, 4, -96]],
        6.0,
    ),
    ("top", false, [24.5, 0.0, -20.0, 0.0, -0.1], &[], 4.0),
    ("shuttle", true, [6.0, 13.0, -14.0, 0.2, -0.2], &[], 4.0),
];

/// `platform`: from one view to the next.
#[allow(clippy::too_many_arguments)]
fn platform(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    wanted: Res<Capture>,
    connection: Option<Res<crate::net::Connection>>,
    mut scenario: ResMut<CaptureScenario>,
    (rig, compas): (
        Option<ResMut<CameraRig>>,
        Option<ResMut<crate::compas::Compas>>,
    ),
    (mut runner, helm, mut keys): (
        ResMut<Autopilot>,
        Res<crate::ship::Helm>,
        ResMut<ButtonInput<KeyCode>>,
    ),
    mut players: Query<(&mut Player, &mut Transform, &crate::player::Footing)>,
    ships: Query<&crate::ship::Ship>,
    mut at: Local<(usize, f64, bool)>,
) {
    if scenario.name.as_deref() != Some("platform") || scenario.step >= 9 {
        return;
    }
    let now = time.elapsed_secs_f64();
    let (Some(mut rig), Some(mut compas), Ok((mut player, mut body, footing))) =
        (rig, compas, players.single_mut())
    else {
        return;
    };
    if now - arrived.0 < 2.0 {
        return;
    }
    let Some((name, flying, [x, y, z, yaw, pitch], pressed, wait)) = PLATFORM.get(at.0) else {
        // Through the door on foot, then into the ship and out of it again.
        let door = mmo_protocol::platform::EXPERIMENTS[4]
            .at
            .map(|c| c as f32 * 0.25);
        let since = now - at.1;
        let stage = at.0 - PLATFORM.len();
        let next = match stage {
            0 => {
                compas.active = false;
                body.translation = Vec3::new(door[0], 0.0, door[1] + 4.0);
                true
            }
            1 if since > 9.0 => {
                runner.0 = Some(Vec3::new(door[0], 0.0, door[1] - 5.0));
                true
            }
            2 if since > 3.0 => {
                println!("platform: through the door, at {:?}", body.translation);
                runner.0 = None;
                let dock = mmo_protocol::platform::DOCK;
                body.translation = Vec3::from_array(mmo_protocol::rules::boarding_spot(dock));
                true
            }
            // (Told again while it moves: the server takes so long a step only after a while.)
            3 if since < 10.0 => {
                body.translation.x += 0.004 * (since * 3.0).sin() as f32;
                false
            }
            3 => {
                keys.press(KeyCode::KeyF);
                true
            }
            4 if since > 2.0 => {
                println!("platform: at the controls: {}", helm.ship.is_some());
                keys.release(KeyCode::KeyF);
                true
            }
            5 if since > 0.5 => {
                keys.press(KeyCode::KeyF);
                true
            }
            6 if since > 2.0 => {
                println!(
                    "platform: out again: {}, at {:?} in {:?}",
                    helm.ship.is_none(),
                    body.translation,
                    footing.frame
                );
                scenario.step = 9;
                true
            }
            _ => false,
        };
        if next {
            *at = (at.0 + 1, now, false);
        }
        return;
    };
    if !at.2 {
        *at = (at.0, now, true);
        compas.active = false;
        if *flying {
            compas.fly_out(Vec3::new(*x, *y, *z));
        } else {
            body.translation = Vec3::new(*x, *y, *z);
            player.velocity = Vec3::ZERO;
            player.heading = *yaw;
        }
        (rig.yaw, rig.pitch, rig.distance) = (*yaw, *pitch, 4.5);
        let platform = ships
            .iter()
            .find(|s| s.base.is_some() && s.frame == mmo_protocol::nav::Frame::platform());
        if let (Some(connection), Some(platform)) = (&connection, platform) {
            for cell in *pressed {
                connection.send(mmo_protocol::ClientMessage::Press {
                    ship: Some(platform.id),
                    at: *cell,
                });
            }
        }
    } else if now - at.1 > *wait {
        println!("platform: {name}, at {:?}", body.translation);
        if let Some(path) = &wanted.0 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.replace(".png", &format!("-{name}.png"))));
        }
        *at = (at.0 + 1, now, false);
    }
}

/// `views:<file>`: from one view to the next, as the file says, a line each: a name, `walk` or
/// `fly` (the Compas), x, y, z, yaw, pitch, and how long to wait before its picture, seconds.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn views(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    wanted: Res<Capture>,
    mut scenario: ResMut<CaptureScenario>,
    (rig, compas): (
        Option<ResMut<CameraRig>>,
        Option<ResMut<crate::compas::Compas>>,
    ),
    mut players: Query<(&mut Player, &mut Transform)>,
    mut frames: Local<u32>,
    mut at: Local<(usize, f64, bool)>,
    mut list: Local<Option<Vec<(String, bool, [f32; 6])>>>,
) {
    let Some(file) = scenario
        .name
        .as_deref()
        .and_then(|s| s.strip_prefix("views:"))
    else {
        return;
    };
    let (Some(mut rig), Some(mut compas), Ok((mut player, mut body))) =
        (rig, compas, players.single_mut())
    else {
        return;
    };
    let list = list.get_or_insert_with(|| {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                let (name, how) = (words.next()?, words.next()?);
                let numbers: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
                Some((name.into(), how == "fly", numbers.try_into().ok()?))
            })
            .collect()
    });
    let now = time.elapsed_secs_f64();
    if now - arrived.0 < 2.0 || scenario.step >= 9 {
        return;
    }
    let Some((name, flying, [x, y, z, yaw, pitch, wait])) = list.get(at.0) else {
        if now - at.1 > 1.0 {
            scenario.step = 9;
        }
        return;
    };
    *frames += 1;
    if !at.2 {
        *at = (at.0, now, true);
        *frames = 0;
        compas.active = false;
        if *flying {
            compas.fly_out(Vec3::new(*x, *y, *z));
        } else {
            body.translation = Vec3::new(*x, *y, *z);
            player.velocity = Vec3::ZERO;
            player.heading = *yaw;
        }
        (rig.yaw, rig.pitch) = (*yaw, *pitch);
    } else if now - at.1 > f64::from(*wait) {
        println!(
            "views: {name}, at {:?}, {:.0} frames a second",
            body.translation,
            f64::from(*frames) / (now - at.1)
        );
        if let Some(path) = &wanted.0 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.replace(".png", &format!("-{name}.png"))));
        }
        *at = (at.0 + 1, now, false);
    }
}

/// `drone`: a mining drone's round, by itself.
#[allow(clippy::too_many_arguments)]
fn drone(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Res<crate::loading::Arrived>,
    session: Res<Session>,
    wanted: Res<Capture>,
    connection: Option<Res<crate::net::Connection>>,
    mut scenario: ResMut<CaptureScenario>,
    mut players: Query<&mut Transform, (With<Player>, Without<crate::ship::Ship>)>,
    ships: Query<(
        &crate::ship::Ship,
        &crate::voxel::VoxelBody,
        &Transform,
        &GlobalTransform,
    )>,
    solids: Query<(&crate::voxel::Solid, &GlobalTransform)>,
    insides: Query<(&crate::voxel::VoxelBody, &GlobalTransform), With<crate::station::Insides>>,
    mut taken: Local<Vec<&'static str>>,
    mut met: Local<Option<Vec3>>,
) {
    let elapsed = time.elapsed_secs_f64() - arrived.0;
    let (Some("drone"), Some(connection), Ok(mut body)) =
        (scenario.name.as_deref(), connection, players.single_mut())
    else {
        return;
    };
    let start = Vec3::new(14.0, mmo_protocol::drone::HEIGHT, -90.0);
    if scenario.step == 0 {
        body.translation = start.with_y(0.0) + Vec3::new(3.0, 0.0, 4.0);
        if elapsed > 1.0 {
            connection.send(mmo_protocol::ClientMessage::NewShip {
                place: crate::ship::place_of(&Transform::from_translation(start)),
                drone: true,
            });
            scenario.step = 1;
        }
        return;
    }
    let Some((ship, voxels, at, global)) = ships
        .iter()
        .find(|(s, ..)| !s.starter && s.owner == session.name)
    else {
        return;
    };
    if scenario.step == 1 && elapsed > 6.0 {
        connection.send(mmo_protocol::ClientMessage::Press {
            ship: Some(ship.id),
            at: mmo_protocol::drone::SWITCH,
        });
        scenario.step = 2;
    }
    let p = at.translation;
    // What it goes through.
    let far = met.is_none_or(|m| m.distance(p) > 20.0);
    let through = |grid: &crate::voxel::Grid, theirs: &GlobalTransform| {
        let into = theirs.affine().inverse() * global.affine();
        voxels
            .grid
            .voxels()
            .any(|(c, _)| grid.at_point(into.transform_point3(voxels.grid.center(c))) != 0)
    };
    if far
        && (solids.iter().any(|(s, g)| through(&s.grid, g))
            || insides.iter().any(|(b, g)| through(&b.grid, g)))
    {
        println!("drone: through the station at {p}");
        *met = Some(p);
    }
    let out = p.z < -600.0;
    let been = |step: &str| taken.contains(&step);
    let step = if elapsed < 5.0 {
        None
    } else if !been("set") {
        Some("set")
    } else if !been("off") && p.z < -130.0 {
        Some("off")
    } else if !been("way") && out {
        Some("way")
    } else if !been("mine") && ship.hold > 30 {
        Some("mine")
    } else if !been("back") && been("mine") && p.z > -260.0 {
        Some("back")
    } else if !been("down") && been("back") && p.y < 5.0 {
        Some("down")
    } else if been("down") && ship.hold == 0 {
        scenario.step = 9;
        None
    } else {
        None
    };
    if let (Some(step), Some(path)) = (step, &wanted.0) {
        println!("drone: {step} at {:.1} s, {p}", elapsed);
        let path = path.replace(".png", &format!("-{step}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        taken.push(step);
    }
}

/// The view on the drone.
fn watch_drone(
    scenario: Res<CaptureScenario>,
    session: Res<Session>,
    ships: Query<(&crate::ship::Ship, &GlobalTransform)>,
    mut cameras: Query<&mut Transform, With<crate::sky::MainCamera>>,
) {
    if scenario.name.as_deref() == Some("drone")
        && let Ok(mut camera) = cameras.single_mut()
        && let Some((_, at)) = ships
            .iter()
            .find(|(s, _)| !s.starter && s.owner == session.name)
    {
        let (_, turn, p) = at.to_scale_rotation_translation();
        let from = p + turn * Vec3::new(2.3, 2.4, 3.0);
        *camera = Transform::from_translation(from).looking_at(p, turn * Vec3::Y);
    }
}

/// `found:<beacon>`: there by the autopilot, then a house built on the ground, voxel by voxel, for
/// another player to find (`trip:<beacon>` with another name).
#[allow(clippy::too_many_arguments)]
fn build_house(
    scenario: Res<CaptureScenario>,
    session: Res<Session>,
    travel: Res<crate::travel::Autopilot>,
    connection: Option<Res<crate::net::Connection>>,
    underfoot: Res<crate::player::Underfoot>,
    mut players: Query<(&mut Player, &Transform)>,
    rig: Option<ResMut<CameraRig>>,
    mut ships: ShipsInScene,
    mut left: Local<Option<Vec<(IVec3, crate::voxel::Voxel)>>>,
    mut asked: Local<bool>,
) {
    let begun = scenario.step == 1 && !travel.engaged();
    if !begun
        || !scenario
            .name
            .as_deref()
            .is_some_and(|s| s.starts_with("found"))
    {
        return;
    }
    let (Some(site), Some(connection), Some(mut rig), Ok((mut player, at))) =
        (&underfoot.0, &connection, rig, players.single_mut())
    else {
        return;
    };
    if !std::mem::replace(&mut *asked, true) {
        let (x, z) = (at.translation.x, at.translation.z);
        // Beside the ship's player, away from where the ship stands.
        let out = Vec2::new(x, z).normalize_or(Vec2::X);
        let door = Vec2::new(x, z) + out * 9.0;
        player.heading = (-out.x).atan2(-out.y);
        (rig.yaw, rig.pitch) = (player.heading, -0.2);
        rig.distance = 7.0;
        connection.send(mmo_protocol::ClientMessage::Found {
            frame: site.frame_under(door.x, door.y),
            voxel: 1,
        });
        return;
    }
    let Some((base, mut body, _)) = ships
        .iter_mut()
        .find(|(s, _, _)| s.base.is_some() && s.owner == session.name)
    else {
        return;
    };
    let left = left.get_or_insert_with(|| {
        println!("travel: a base begun, {} in {:?}", base.id, base.base);
        little_house(&body.grid)
    });
    for _ in 0..40 {
        let Some((at, voxel)) = left.pop() else {
            return;
        };
        body.set(at, voxel);
        connection.send(mmo_protocol::ClientMessage::Edit {
            edit: mmo_protocol::VoxelEdit {
                at: at.to_array(),
                voxel,
                ship: Some(base.id),
            },
        });
    }
}

/// A house on its foundations: walls, a doorway, panes, a lit edge round its roof.
fn little_house(grid: &crate::voxel::Grid) -> Vec<(IVec3, crate::voxel::Voxel)> {
    use crate::voxel::Finish;
    let pick = |finish: Finish, k: usize| grid.paints_of(finish).get(k).copied().unwrap_or(1);
    let (wall, beam) = (pick(Finish::Polished, 0), pick(Finish::Metal, 0));
    let (pane, light) = (pick(Finish::Glass, 0), pick(Finish::Glow, 0));
    let mut all = Vec::new();
    for x in -12..=12_i32 {
        for z in -12..=12_i32 {
            let edge = x.abs() == 12 || z.abs() == 12;
            let corner = x.abs() == 12 && z.abs() == 12;
            for y in -8..=13 {
                let voxel = match y {
                    _ if corner => beam,
                    ..=-1 if edge => beam,
                    0 => wall,
                    13 => wall,
                    12 if edge => light,
                    1..=11 if edge && z == 12 && x.abs() < 4 && y < 10 => continue,
                    4..=8 if edge => pane,
                    1..=11 if edge => wall,
                    _ => continue,
                };
                all.push((IVec3::new(x, y, z), voxel));
            }
        }
    }
    all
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
        (Some(name @ ("laser" | "laser-push")), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                use mmo_protocol::logic::{Kind, turned};
                let kind = if name == "laser" {
                    Kind::Pull
                } else {
                    Kind::Push
                };
                transform.translation = Vec3::new(6.0, 0.0, -86.0);
                compas.fly_out(Vec3::new(1.6, 4.3, -88.6));
                rig.yaw = -0.55;
                rig.pitch = -0.12;
                // On a stand, a NOT over it for its signal; down the esplanade, a ship.
                let (laser, gate) = ([12, 12, -376], [12, 13, -376]);
                let mut voxels: Vec<([i32; 3], u8)> = (0..12).map(|y| ([12, y, -376], 1)).collect();
                voxels.push((laser, turned(kind.paint(), [1, 0, 0])));
                voxels.push((gate, Kind::Not.paint()));
                for (at, voxel) in voxels {
                    body.set(IVec3::from_array(at), voxel);
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at,
                            voxel,
                            ship: None,
                        },
                    });
                }
                connection.send(mmo_protocol::ClientMessage::NewShip {
                    place: crate::ship::place_of(&Transform::from_xyz(
                        if name == "laser" { 90.0 } else { 14.0 },
                        3.1,
                        -93.9,
                    )),
                    drone: false,
                });
            }
            wanted.step = 1;
        }
        (Some("laser" | "laser-push"), 1) => {
            // The ship built, then watched.
            let Some((ship, mut body, _)) = ships
                .iter_mut()
                .find(|(s, _, _)| !s.starter && s.owner == session.name)
            else {
                return;
            };
            if *started == 0.0 {
                *started = elapsed;
                for (at, voxel) in little_ship(&body.grid) {
                    body.set(at, voxel);
                    if let Some(connection) = &pilot.connection {
                        connection.send(mmo_protocol::ClientMessage::Edit {
                            edit: mmo_protocol::VoxelEdit {
                                at: at.to_array(),
                                voxel,
                                ship: Some(ship.id),
                            },
                        });
                    }
                }
            }
            // Turned on a while before the picture, for the ship to be on its way.
            if elapsed > 8.5
                && let Some(connection) = &pilot.connection
            {
                connection.send(mmo_protocol::ClientMessage::Link {
                    ship: None,
                    from: [12, 13, -376],
                    to: [12, 12, -376],
                });
                wanted.step = 2;
            }
        }
        (Some("laser" | "laser-push"), 2) if elapsed > 13.8 => {
            for (ship, _, at) in &ships {
                if !ship.starter && ship.owner == session.name {
                    println!("laser: the ship is at {:?}", at.translation);
                }
            }
            wanted.step = 3;
        }
        (Some(name @ ("logic" | "logic-near")), 0) if elapsed > 1.0 => {
            if let (Some(mut compas), Ok(mut body), Some(connection)) =
                (compas, insides.single_mut(), &pilot.connection)
            {
                use mmo_protocol::logic::Kind;
                transform.translation = Vec3::new(14.0, 0.0, -34.0);
                compas.fly_out(Vec3::new(6.4, 2.3, -38.5));
                rig.yaw = 0.0;
                rig.pitch = -0.2;
                let z = -186;
                let near = name == "logic-near";
                let cell = |x: i32, y: i32| [if near { 12 + (x - 12) / 2 } else { x }, y, z];
                if near {
                    compas.fly_out(Vec3::new(5.2, 1.75, -44.6));
                    rig.pitch = -0.12;
                }
                let mut gates = vec![
                    (12, Kind::Activator),
                    (16, Kind::Pulse),
                    (20, Kind::Or),
                    (24, Kind::Not),
                    (28, Kind::And),
                    (32, Kind::Xor),
                ];
                if near {
                    gates.extend([(36, Kind::Pull), (40, Kind::Push)]);
                }
                let mut voxels: Vec<([i32; 3], u8)> = gates
                    .iter()
                    .map(|(x, k)| (cell(*x, 5), k.paint()))
                    .collect();
                if near {
                    // The same, unlinked; the lasers' lenses this way.
                    voxels.extend(gates.iter().map(|(x, k)| {
                        let paint = mmo_protocol::logic::turned(k.paint(), [0, 0, 1]);
                        (cell(*x, 7), paint)
                    }));
                }
                // Their stands, and a door of panels.
                for &(x, _) in &gates {
                    for y in 0..5 {
                        voxels.push((cell(x, y), 3));
                    }
                }
                let door: Vec<[i32; 3]> = (36..40)
                    .filter(|_| !near)
                    .flat_map(|x| (0..12).map(move |y| cell(x, y)))
                    .collect();
                voxels.extend(door.iter().map(|at| (*at, 1)));
                // Cleared first, with whatever links they had (from an earlier run).
                let cleared: Vec<_> = voxels.iter().map(|(at, _)| (*at, 0)).collect();
                for (at, voxel) in cleared.iter().chain(&voxels) {
                    body.set(IVec3::from_array(*at), *voxel);
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: *at,
                            voxel: *voxel,
                            ship: None,
                        },
                    });
                }
                let (a, p, r, n, and, xor) = (
                    cell(12, 5),
                    cell(16, 5),
                    cell(20, 5),
                    cell(24, 5),
                    cell(28, 5),
                    cell(32, 5),
                );
                let mut links = vec![(a, r), (a, n), (a, and), (p, and), (a, xor), (p, xor)];
                links.extend(door.iter().map(|d| (r, *d)));
                if near {
                    links.extend([(a, cell(36, 5)), (a, cell(40, 5))]);
                }
                for (from, to) in links {
                    connection.send(mmo_protocol::ClientMessage::Link {
                        ship: None,
                        from,
                        to,
                    });
                }
                connection.send(mmo_protocol::ClientMessage::Press { ship: None, at: a });
                *route = voxels
                    .iter()
                    .map(|(at, _)| IVec3::from_array(*at).as_vec3())
                    .collect();
            }
            wanted.step = 1;
        }
        (Some("logic" | "logic-near"), 1) if elapsed > 13.0 => {
            // Taken away again on the server just before the picture (the game keeps them until
            // then), so that the promenade stays clear for everyone.
            if let Some(connection) = &pilot.connection {
                for at in route.drain(..) {
                    connection.send(mmo_protocol::ClientMessage::Edit {
                        edit: mmo_protocol::VoxelEdit {
                            at: at.as_ivec3().to_array(),
                            voxel: 0,
                            ship: None,
                        },
                    });
                }
            }
            wanted.step = 2;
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
                    drone: false,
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
                | "leap" | "return" | "panel" | "tunnel" | "stop" | "stopped",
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
                | "leap" | "return" | "panel" | "tunnel" | "stop" | "stopped",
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
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap"
                | "return" | "panel" | "tunnel" | "stop" | "stopped"),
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
                    pilot.panel.picked = Some(id as u32);
                    *started = elapsed;
                    wanted.step = 4;
                    return;
                }
                println!("travel: autopilot to {to} after {t:.1} s");
                travel.engage(
                    &pilot.cosmos,
                    id as u32,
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
                name @ ("warp" | "portal" | "saturn" | "proxima" | "proxima-end" | "leap"
                | "return" | "panel" | "tunnel" | "stop" | "stopped"),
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
                // Out of the leap, the view clear again.
                "leap" => {
                    shown >= mmo_protocol::reach::FIRST
                        && !travel.engaged()
                        && !pilot.passage.holds(time.elapsed_secs_f64() - 3.0)
                }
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
                    id as u32,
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
            Some(
                "portal" | "saturn" | "proxima" | "proxima-end" | "leap" | "return" | "stopped"
                | "panel",
            ),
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
