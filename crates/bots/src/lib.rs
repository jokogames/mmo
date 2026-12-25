//! Bots: players that play by themselves. Each connects to the galaxy server over WebSocket as a
//! person would, says it is a bot (so it is shown as one), and plays by the very same rules and
//! messages: it walks from where it was to its ship at a runner's pace, takes the controls from
//! beside it, flies out of the hangar no faster than a ship flies, mines the great asteroid from within
//! the laser's range, brings the ore back and unloads it in the hangar, and does it again. The
//! server checks it all as it checks anyone's (`mmo_protocol::rules`).
//!
//! Between trips, and before and after them, a bot strolls through the station: it walks to rooms
//! picked at random, with no aim for now, and stops a while in each. After a few trips it goes,
//! from wherever its last stroll took it, and comes back there a little later. So bots are always
//! coming and going, in the hangar and all over the deck.
//!
//! Now and then, instead of mining, one goes exploring, and some build on Proxima b: see
//! [`explore`].
//!
//! They are not the game's characters (NPCs, to come): those will be the world's own people.

pub mod explore;
pub mod work;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use mmo_protocol::deck::{self, deck};
use mmo_protocol::nav::Nav;
use mmo_protocol::procgen::Rng;
use mmo_protocol::rules::{self, distance};
use mmo_protocol::{
    ClientMessage, PROTOCOL_VERSION, Place, Quat, ServerMessage, ShipPlace, decode, encode,
};
use tokio_tungstenite::tungstenite::Message;

/// Bots' names: the stars of the sky.
const NAMES: [&str; 40] = [
    "Vega",
    "Altair",
    "Deneb",
    "Rigel",
    "Sirius",
    "Antares",
    "Arcturus",
    "Capella",
    "Procyon",
    "Pollux",
    "Castor",
    "Spica",
    "Regulus",
    "Mizar",
    "Alcor",
    "Bellatrix",
    "Mintaka",
    "Alnitak",
    "Saiph",
    "Aldebaran",
    "Fomalhaut",
    "Achernar",
    "Canopus",
    "Hadar",
    "Mimosa",
    "Shaula",
    "Atria",
    "Alioth",
    "Dubhe",
    "Merak",
    "Polaris",
    "Elnath",
    "Wezen",
    "Adhara",
    "Naos",
    "Sabik",
    "Kochab",
    "Algol",
    "Mirach",
    "Hamal",
];

/// A bot's name: a star's (everyone is told it is a bot: see `ServerMessage::Joined`).
pub fn name(index: usize) -> String {
    let star = NAMES[index % NAMES.len()];
    match index / NAMES.len() {
        0 => star.to_string(),
        n => format!("{star}-{}", n + 1),
    }
}

/// Whether a name is one the bots take.
fn is_bot_name(name: &str) -> bool {
    let star = name.split('-').next().unwrap_or(name);
    NAMES.contains(&star)
}

/// The share of their trips on which they explore.
const EXPLORERS: f32 = 0.45;

/// How often a bot thinks, and how often it says where its ship is.
const TICK: Duration = Duration::from_millis(100);
const SHIP_REPORT: f32 = 0.2;
/// How fast it walks: a jog to its ship (under the runner's pace the server allows), and at ease
/// when it strolls.
const JOG: f32 = 5.0;
const STROLL: f32 = 2.4;
/// How fast it flies: across the hangar, and out in space (a little under a ship's cruising
/// speed, and under its top speed while its boost lasts, as for anyone).
const HANGAR_SPEED: f32 = 14.0;
const CRUISE: f32 = rules::CRUISE_SPEED * 0.95;
const BOOSTING: f32 = rules::MAX_SHIP_SPEED * 0.9;
const ACCELERATION: f32 = rules::BOOST_ACCELERATION;

/// `count` bots playing on the server at `url` (`ws://host:port/ws`), forever. They come in one by
/// one over the first minute, so their trips are spread out.
pub async fn fleet(url: String, count: usize) {
    for index in 0..count {
        let url = url.clone();
        tokio::spawn(async move {
            let mut rng = Rng::new(0xB07 ^ (index as u64 * 7919));
            let first = rng.range(0.0, 60.0);
            tokio::time::sleep(Duration::from_secs_f32(first)).await;
            let (mut index, mut name) = (index, name(index));
            loop {
                match play(&url, &name, &mut rng).await {
                    Ok(()) => {}
                    Err(error) => {
                        println!("{name}: {error:#}");
                        if error.is::<Refused>() {
                            // A player has that name: another one, no other bot's.
                            index += count;
                            name = self::name(index);
                        }
                    }
                }
                // Away a while, then back.
                tokio::time::sleep(Duration::from_secs_f32(rng.range(15.0, 70.0))).await;
            }
        });
    }
}

/// The server would not have a bot of that name.
#[derive(Debug)]
struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "refused: {}", self.0)
    }
}

impl std::error::Error for Refused {}

/// What a bot is doing.
enum Doing {
    /// Walking along a path to its ship, then taking its controls.
    ToShip { path: Vec<[f32; 3]> },
    /// Strolling: along a path to somewhere, so many other places to see after it, then `then`.
    Strolling {
        path: Vec<[f32; 3]>,
        left: u32,
        then: AfterStroll,
    },
    /// Stopped somewhere on its stroll, until a moment.
    Looking {
        until: f32,
        left: u32,
        then: AfterStroll,
    },
    /// Waiting for the server to give it the controls.
    Boarding { since: f32 },
    /// Flying along waypoints; at the end, `then`.
    Flying { path: Vec<[f32; 3]>, then: AtEnd },
    /// Mining on the asteroid until the hold is full.
    Mining { since: f32 },
    /// On its pad, its hold unloaded, until a moment.
    Parked { until: f32 },
}

#[derive(Clone, Copy, PartialEq)]
enum AfterStroll {
    Board,
    Go,
}

#[derive(Clone, Copy, PartialEq)]
enum AtEnd {
    Mine,
    Explore(explore::Aim),
    Land,
}

/// A line of what a bot does, when `MMO_TRACE` is set.
fn trace(name: &str, what: impl std::fmt::Display) {
    if std::env::var_os("MMO_TRACE").is_some() {
        println!("{name}: {what}");
    }
}

/// One session: connect, play a few trips, go.
async fn play(url: &str, name: &str, rng: &mut Rng) -> Result<()> {
    let (socket, _) = tokio_tungstenite::connect_async_with_config(
        url,
        Some(
            tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
                .read_buffer_size(4096),
        ),
        false,
    )
    .await
    .with_context(|| format!("connecting to {url}"))?;
    let (mut write, mut read) = socket.split();
    let hello = ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: name.to_string(),
        bot: true,
    };
    write.send(Message::text(encode(&hello))).await?;

    let welcome = loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), read.next())
            .await
            .context("no welcome in time")?
            .context("closed before the welcome")??;
        if let Message::Text(text) = frame {
            match decode::<ServerMessage>(&text)? {
                ServerMessage::Welcome(welcome) => break welcome,
                ServerMessage::Rejected { reason } => return Err(Refused(reason).into()),
                _ => {}
            }
        }
    };
    let Some(ship) = welcome.ships.iter().find(|s| s.starter && s.owner == name) else {
        bail!("no ship of its own");
    };
    let (ship_id, mut hold) = (ship.id, ship.hold);
    let Some(pad) = ship.home else {
        bail!("its ship has no pad");
    };
    // (One for all the bots: it is big.)
    static NAV: std::sync::OnceLock<Nav> = std::sync::OnceLock::new();
    let nav = NAV.get_or_init(Nav::new);
    let (joined, universe) = (tokio::time::Instant::now(), welcome.universe_time);
    // The bases there are: its own, and all the bots'.
    let bases = || welcome.ships.iter().filter(|s| s.base);
    let bases = (
        bases().filter(|s| s.owner == name).count(),
        bases().filter(|s| is_bot_name(&s.owner)).count(),
    );
    // The great work on Proxima b, as it stands now.
    let mut great = nav
        .beacons
        .iter()
        .position(|b| b.en == "Proxima b")
        .and_then(|body| work::Great::find(&welcome.ships, body as u32));
    let mut ship_place = ship.place;
    let mut feet = welcome.place.map_or(rules::ARRIVAL, |p| p.position);
    // (Everything ever built is in there.)
    drop(welcome);
    let trips = 1 + (rng.next_u64() % 4) as u32;
    let mut done = 0;

    // Half of the time, a look round first.
    let mut doing = if rng.unit() < 0.5 {
        Doing::Looking {
            until: rng.range(1.0, 5.0),
            left: 1 + (rng.next_u64() % 3) as u32,
            then: AfterStroll::Board,
        }
    } else {
        Doing::ToShip {
            path: way_to_ship(feet, pad),
        }
    };
    let mut clock = 0.0f32;
    let mut speed = 0.0f32;
    // Its boost, counted as the server does; it boosts from full until little is left.
    let mut boost = rules::Boost::default();
    let mut boosting = false;
    let mut since_report = 0.0f32;
    let mut since_mine = 0.0f32;
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = tokio::time::Instant::now();

    loop {
        let mut said = Vec::new();
        tokio::select! {
            frame = read.next() => {
                let Some(frame) = frame else { return Ok(()) };
                let Message::Text(text) = frame? else { continue };
                match decode::<ServerMessage>(&text) {
                    Ok(ServerMessage::Piloted { ship, pilot }) if ship == ship_id => {
                        if let Doing::Boarding { .. } = doing {
                            if pilot.as_deref() == Some(name) {
                                trace(name, "at the controls, taking off");
                                speed = 0.0;
                                doing = set_out(pad, nav, bases, name == NAMES[0] && great.is_none(), rng);
                            } else {
                                bail!("its ship's controls were refused");
                            }
                        }
                    }
                    Ok(ServerMessage::Hold { ship, ore, .. }) if ship == ship_id => hold = ore,
                    Ok(ServerMessage::Account { ore }) => trace(name, format!("unloaded, {ore} ore all told")),
                    Ok(ServerMessage::ShipRemoved { ship }) if ship == ship_id => {
                        bail!("its ship is gone");
                    }
                    Ok(_) => {}
                    Err(error) => println!("{name}: unreadable message: {error}"),
                }
                continue;
            }
            _ = ticker.tick() => {}
        }
        let now = tokio::time::Instant::now();
        let dt = (now - last).as_secs_f32().min(0.5);
        last = now;
        clock += dt;

        match &mut doing {
            Doing::ToShip { path } => {
                if walk_on(&mut feet, path, JOG * dt, &mut said) {
                    said.push(ClientMessage::Pilot {
                        ship: Some(ship_id),
                    });
                    doing = Doing::Boarding { since: clock };
                }
            }
            Doing::Strolling { path, left, then } => {
                if walk_on(&mut feet, path, STROLL * dt, &mut said) {
                    doing = Doing::Looking {
                        until: clock + rng.range(4.0, 20.0),
                        left: *left,
                        then: *then,
                    };
                }
            }
            Doing::Looking { until, left, then } => {
                if clock > *until {
                    if *left > 0 {
                        let (path, room) = stroll(feet, rng);
                        trace(name, format!("strolling to {room}"));
                        doing = Doing::Strolling {
                            path,
                            left: *left - 1,
                            then: *then,
                        };
                    } else if *then == AfterStroll::Board {
                        doing = Doing::ToShip {
                            path: way_to_ship(feet, pad),
                        };
                    } else {
                        trace(name, "going");
                        send_all(&mut write, said).await?;
                        write.send(Message::Close(None)).await.ok();
                        return Ok(());
                    }
                }
            }
            Doing::Boarding { since } => {
                if clock - *since > 10.0 {
                    bail!("no answer for its ship's controls");
                }
            }
            Doing::Flying { path, then } => {
                let target = path[0];
                let here = ship_place.position;
                let in_hangar =
                    here[2] > rules::OUTSIDE_Z - 5.0 && target[2] > rules::OUTSIDE_Z - 5.0;
                let left = distance(here, target);
                if boosting && boost.left < 1.0 {
                    boosting = false;
                } else if !boosting && boost.left > rules::BOOST_SECONDS * 0.8 && left > 800.0 {
                    boosting = true;
                }
                let top = if in_hangar {
                    HANGAR_SPEED
                } else if boosting {
                    BOOSTING
                } else {
                    CRUISE
                };
                // Slowing down for the last waypoint, and on the way into the hangar.
                let brake = if path.len() == 1 || in_hangar {
                    (2.0 * ACCELERATION * 0.5 * left).sqrt() + 3.0
                } else {
                    f32::MAX
                };
                speed = (speed + ACCELERATION * dt).min(top).min(brake);
                boost.step(speed > rules::CRUISE_SPEED * 1.05, dt);
                let (next, arrived) = step_toward(here, target, speed * dt);
                let rotation = match look(here, next) {
                    Some(turn) if !in_hangar || flat(here, next) => {
                        nlerp(ship_place.rotation, turn, (3.0 * dt).min(1.0))
                    }
                    _ => ship_place.rotation,
                };
                ship_place = ShipPlace {
                    position: next,
                    rotation,
                    frame: mmo_protocol::nav::Frame::Station,
                };
                if arrived {
                    path.remove(0);
                    if path.is_empty() {
                        speed = 0.0;
                        doing = match *then {
                            AtEnd::Mine => {
                                trace(name, "mining");
                                Doing::Mining { since: clock }
                            }
                            AtEnd::Explore(aim) => {
                                trace(name, format!("exploring: {aim:?}"));
                                let mut trip = explore::Trip {
                                    write: &mut write,
                                    read: &mut read,
                                    name,
                                    ship: ship_id,
                                    place: ship_place,
                                    nav,
                                    universe,
                                    since: joined,
                                    great: &mut great,
                                    beside: None,
                                };
                                trip.go(aim, rng).await?;
                                trace(name, "back from its expedition");
                                ship_place = trip.place;
                                boost = rules::Boost::default();
                                last = tokio::time::Instant::now();
                                way_home(pad)
                            }
                            AtEnd::Land => {
                                said.push(ClientMessage::ShipMoved {
                                    ship: ship_id,
                                    place: ship_place,
                                });
                                said.push(ClientMessage::Unload { ship: ship_id });
                                done += 1;
                                Doing::Parked {
                                    until: clock + rng.range(4.0, 18.0),
                                }
                            }
                        };
                    }
                }
            }
            Doing::Mining { since } => {
                // Its nose on the rock.
                if let Some(turn) = look(ship_place.position, rules::ASTEROID_CENTER) {
                    ship_place.rotation = nlerp(ship_place.rotation, turn, (2.0 * dt).min(1.0));
                }
                since_mine += dt;
                if since_mine >= rules::MINING_TICK {
                    since_mine = 0.0;
                    said.push(ClientMessage::Mine { ship: ship_id });
                }
                // Full, or something is wrong (out of range): home.
                if hold >= rules::HOLD || clock - *since > 120.0 {
                    trace(name, format!("hold {hold}, home"));
                    doing = way_home(pad);
                }
            }
            Doing::Parked { until } => {
                if clock > *until {
                    let over = done >= trips;
                    if over || rng.unit() < 0.5 {
                        // Off the ship, back along the lanes to the entrance, then a stroll.
                        trace(name, "stepping off");
                        said.push(ClientMessage::Pilot { ship: None });
                        let mut path: Vec<[f32; 3]> =
                            rules::walk_to_pad(pad).into_iter().rev().collect();
                        feet = path.remove(0);
                        let (on, _) = stroll(rules::ENTRANCE, rng);
                        path.extend(on);
                        doing = Doing::Strolling {
                            path,
                            left: 1 + (rng.next_u64() % 4) as u32,
                            then: if over {
                                AfterStroll::Go
                            } else {
                                AfterStroll::Board
                            },
                        };
                    } else {
                        doing = set_out(pad, nav, bases, name == NAMES[0] && great.is_none(), rng);
                    }
                }
            }
        }

        if matches!(doing, Doing::Flying { .. } | Doing::Mining { .. }) {
            since_report += dt;
            if since_report >= SHIP_REPORT {
                since_report = 0.0;
                said.push(ClientMessage::ShipMoved {
                    ship: ship_id,
                    place: ship_place,
                });
            }
        }
        send_all(&mut write, said).await?;
    }
}

/// Out of the hangar from a pad: to mine most of the time, now and then to explore.
/// `founding`: the bot that begins the great work, while there is none: it goes to do so.
fn set_out(
    pad: [f32; 3],
    nav: &Nav,
    bases: (usize, usize),
    founding: bool,
    rng: &mut Rng,
) -> Doing {
    let mut path = rules::launch_path(pad);
    path.extend(rules::route_out(pad[0]));
    let exploring = std::env::var_os("MMO_EXPLORE").is_some() || rng.unit() < EXPLORERS;
    let aim = if founding {
        explore::founding(nav)
    } else if exploring {
        explore::aim(nav, rng, bases)
    } else {
        None
    };
    match aim {
        Some(aim) => {
            path.push([
                6.0 + rng.range(-150.0, 150.0),
                1_300.0,
                -1_500.0 + rng.range(-80.0, 80.0),
            ]);
            Doing::Flying {
                path,
                then: AtEnd::Explore(aim),
            }
        }
        None => {
            path.push(mining_spot(rng));
            Doing::Flying {
                path,
                then: AtEnd::Mine,
            }
        }
    }
}

/// Back to its pad from off the station.
fn way_home(pad: [f32; 3]) -> Doing {
    let mut path: Vec<[f32; 3]> = rules::route_out(pad[0]).into_iter().rev().collect();
    path.extend(rules::launch_path(pad).into_iter().rev());
    path.push(pad);
    Doing::Flying {
        path,
        then: AtEnd::Land,
    }
}

async fn send_all(
    write: &mut (impl SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    said: Vec<ClientMessage>,
) -> Result<()> {
    for message in said {
        write.send(Message::text(encode(&message))).await?;
    }
    Ok(())
}

/// A step along a path, told to the server; whether its end was reached.
fn walk_on(
    feet: &mut [f32; 3],
    path: &mut Vec<[f32; 3]>,
    mut reach: f32,
    said: &mut Vec<ClientMessage>,
) -> bool {
    let from = *feet;
    while let Some(&target) = path.first() {
        let left = distance(*feet, target);
        let (next, arrived) = step_toward(*feet, target, reach);
        *feet = next;
        if !arrived {
            break;
        }
        path.remove(0);
        reach -= left;
    }
    if let Some(heading) = heading_of(from, *feet) {
        said.push(ClientMessage::Moved {
            place: Place {
                position: *feet,
                heading,
                frame: mmo_protocol::nav::Frame::Station,
            },
        });
    }
    path.is_empty()
}

fn on_foot(walk: Vec<[f32; 2]>) -> Vec<[f32; 3]> {
    walk.into_iter().map(|p| [p[0], 0.0, p[1]]).collect()
}

/// The way from where a bot stands to its ship: through the station to the hangar's entrance, then
/// along the hangar's lanes.
fn way_to_ship(feet: [f32; 3], pad: [f32; 3]) -> Vec<[f32; 3]> {
    let lanes = rules::walk_to_pad(pad);
    if rules::in_hangar(feet) {
        // Straight to the cross lane, if it is among the ships.
        let among = feet[2] < rules::CROSS_LANE_Z;
        let mut path = if among {
            Vec::new()
        } else {
            on_foot(deck().walk([feet[0], feet[2]], [lanes[1][0], lanes[1][2]]))
        };
        path.extend(&lanes[if among { 2 } else { 1 }..]);
        return path;
    }
    let mut path = on_foot(deck().walk([feet[0], feet[2]], [lanes[0][0], lanes[0][2]]));
    path.extend(&lanes);
    path
}

/// The way from a point to somewhere picked at random in the station, and the room it is in.
fn stroll(from: [f32; 3], rng: &mut Rng) -> (Vec<[f32; 3]>, &'static str) {
    for _ in 0..20 {
        let room = (rng.next_u64() % deck::rooms().len() as u64) as usize;
        if room == deck::PASSAGE {
            continue;
        }
        let Some(to) = deck().somewhere(room, rng) else {
            continue;
        };
        let walk = deck().walk([from[0], from[2]], to);
        if !walk.is_empty() {
            return (on_foot(walk), &deck::rooms()[room].fr);
        }
    }
    (Vec::new(), "nowhere")
}

/// Where a bot mines from: on the asteroid's side that faces the station, within the laser's
/// range, a little apart from the others.
pub fn mining_spot(rng: &mut Rng) -> [f32; 3] {
    let c = rules::ASTEROID_CENTER;
    let toward = normalize(sub([6.0, 0.0, -240.0], c));
    let jitter = [
        rng.range(-0.8, 0.8),
        rng.range(-0.6, 0.6),
        rng.range(-0.8, 0.8),
    ];
    let dir = normalize(add(toward, jitter));
    let r = rules::ASTEROID_RADIUS * (1.0 + rules::ASTEROID_RELIEF) + rng.range(40.0, 150.0);
    add(c, scale(dir, r))
}

/// A step of at most `reach` toward `to`: where it lands, and whether it got there.
fn step_toward(from: [f32; 3], to: [f32; 3], reach: f32) -> ([f32; 3], bool) {
    let d = distance(from, to);
    if d <= reach.max(1e-3) {
        return (to, true);
    }
    (add(from, scale(sub(to, from), reach / d)), false)
}

/// Which way one walking from `a` to `b` faces (radians about the station's up, 0 along -z).
fn heading_of(a: [f32; 3], b: [f32; 3]) -> Option<f32> {
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    (dx * dx + dz * dz > 1e-6).then(|| (-dx).atan2(-dz))
}

/// Whether a move is more across than up or down.
fn flat(a: [f32; 3], b: [f32; 3]) -> bool {
    let d = sub(b, a);
    d[0].hypot(d[2]) > d[1].abs()
}

/// The rotation that points a ship's nose (-z) from `a` toward `b`, its wings level.
pub fn look(a: [f32; 3], b: [f32; 3]) -> Option<Quat> {
    let d = sub(b, a);
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len < 1e-3 {
        return None;
    }
    let d = scale(d, 1.0 / len);
    let yaw = (-d[0]).atan2(-d[2]);
    let pitch = d[1].clamp(-1.0, 1.0).asin();
    // Yaw about y, then pitch about the ship's own x.
    let (sy, cy) = (yaw * 0.5).sin_cos();
    let (sp, cp) = (pitch * 0.5).sin_cos();
    Some([cy * sp, sy * cp, -sy * sp, cy * cp])
}

/// Between two rotations, a share of the way (normalized), the short way round.
fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let dot: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    let mut q = [0.0; 4];
    for i in 0..4 {
        q[i] = a[i] * (1.0 - t) + b[i] * s * t;
    }
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / n)
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    scale(a, 1.0 / n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rotate(q: Quat, v: [f32; 3]) -> [f32; 3] {
        // v' = q v q*, written out.
        let [x, y, z, w] = q;
        let u = [x, y, z];
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let t = scale(cross(u, v), 2.0);
        add(add(v, scale(t, w)), cross(u, t))
    }

    #[test]
    fn a_ship_looks_where_it_goes() {
        for to in [
            [0.0, 0.0, -10.0],
            [10.0, 0.0, 0.0],
            [3.0, 5.0, -2.0],
            [-4.0, -6.0, 7.0],
        ] {
            let q = look([0.0; 3], to).unwrap();
            let nose = rotate(q, [0.0, 0.0, -1.0]);
            let want = normalize(to);
            assert!(distance(nose, want) < 1e-4, "{to:?}: {nose:?}");
            // Wings level: its right side stays in the horizontal plane.
            assert!(rotate(q, [1.0, 0.0, 0.0])[1].abs() < 1e-4);
            assert!(
                mmo_protocol::ShipPlace {
                    position: [0.0; 3],
                    rotation: q,
                    frame: mmo_protocol::nav::Frame::Station,
                }
                .is_sane()
            );
        }
    }

    #[test]
    fn mining_spots_are_in_range_and_clear_of_the_rock() {
        let mut rng = Rng::new(1);
        for _ in 0..500 {
            let spot = mining_spot(&mut rng);
            assert!(rules::within_mining_range(spot));
            let d = distance(spot, rules::ASTEROID_CENTER);
            assert!(d > rules::ASTEROID_RADIUS * (1.0 + rules::ASTEROID_RELIEF) + 30.0);
        }
    }

    #[test]
    fn strolls_go_all_over_and_lead_back_to_the_ship() {
        let mut rng = Rng::new(5);
        let pad = rules::pads()[9];
        let mut feet = rules::ARRIVAL;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..60 {
            let (path, room) = stroll(feet, &mut rng);
            seen.insert(room);
            feet = *path.last().expect("somewhere to go");
            let back = way_to_ship(feet, pad);
            assert_eq!(*back.last().unwrap(), rules::boarding_spot(pad));
            // Never through a wall.
            let mut at = feet;
            for p in back {
                assert!(deck().sees([at[0], at[2]], [p[0], p[2]]), "{at:?} {p:?}");
                at = p;
            }
        }
        assert!(seen.len() > 20, "{}", seen.len());
    }

    #[test]
    fn a_walker_turns_corners_without_stopping() {
        let mut feet = [0.0; 3];
        let mut path = vec![[1.0, 0.0, 0.0], [1.0, 0.0, 3.0]];
        let mut said = Vec::new();
        assert!(!walk_on(&mut feet, &mut path, 2.0, &mut said));
        assert!(distance(feet, [1.0, 0.0, 1.0]) < 1e-4);
        assert!(walk_on(&mut feet, &mut path, 2.5, &mut said));
        assert_eq!(said.len(), 2);
    }

    #[test]
    fn names_are_unique() {
        let names: std::collections::HashSet<String> = (0..100).map(name).collect();
        assert_eq!(names.len(), 100);
        assert!(names.iter().all(|n| mmo_protocol::is_valid_name(n)));
    }

    #[test]
    fn steps_never_overshoot() {
        let (p, done) = step_toward([0.0; 3], [10.0, 0.0, 0.0], 4.0);
        assert!(!done && (p[0] - 4.0).abs() < 1e-5);
        assert_eq!(
            step_toward(p, [10.0, 0.0, 0.0], 7.0),
            ([10.0, 0.0, 0.0], true)
        );
    }
}
