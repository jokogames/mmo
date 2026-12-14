//! Bots: players that play by themselves. Each connects to the galaxy server over WebSocket as a
//! person would, says it is a bot (so it is shown as one), and plays by the very same rules and
//! messages: it walks from its cabin to its ship at a runner's pace, takes the controls from beside
//! it, flies out of the hangar no faster than a ship flies, mines the great asteroid from within
//! the laser's range, brings the ore back and unloads it in the hangar, and does it again. The
//! server checks it all as it checks anyone's (`mmo_protocol::rules`).
//!
//! After a few trips a bot lands, steps off, walks back to the gallery and goes; it comes back a
//! little later. So bots are always arriving and leaving, in the hangar and on the deck.
//!
//! They are not the game's characters (NPCs, to come): those will be the world's own people.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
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

/// A bot's name: `Bot-<star>`.
pub fn name(index: usize) -> String {
    let star = NAMES[index % NAMES.len()];
    match index / NAMES.len() {
        0 => format!("Bot-{star}"),
        n => format!("Bot-{star}{}", n + 1),
    }
}

/// How often a bot thinks, and how often it says where its ship is.
const TICK: Duration = Duration::from_millis(100);
const SHIP_REPORT: f32 = 0.2;
/// How fast it walks (a jog, under the runner's pace the server allows).
const WALK: f32 = 6.0;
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
            let name = name(index);
            loop {
                match play(&url, &name, &mut rng).await {
                    Ok(()) => {}
                    Err(error) => println!("{name}: {error:#}"),
                }
                // Away a while, then back.
                tokio::time::sleep(Duration::from_secs_f32(rng.range(15.0, 70.0))).await;
            }
        });
    }
}

/// What a bot is doing.
enum Doing {
    /// Walking along a path, then (if `then_board`) taking its ship's controls, else going.
    Walking {
        path: Vec<[f32; 3]>,
        then_board: bool,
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
enum AtEnd {
    Mine,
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
    let (socket, _) = tokio_tungstenite::connect_async(url)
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
                ServerMessage::Rejected { reason } => bail!("rejected: {reason}"),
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
    let mut ship_place = ship.place;
    let mut feet = welcome.place.map_or(rules::ARRIVAL, |p| p.position);
    let trips = 2 + (rng.next_u64() % 4) as u32;
    let mut done = 0;

    let mut path = rules::walk_to_pad(pad);
    // From wherever it stood: from the cabin, along the deck's axis first.
    if feet[2] > rules::GALLERY_END[2] + 1.0 {
        path.insert(0, [rules::GALLERY_END[0], 0.0, feet[2]]);
    }
    let mut doing = Doing::Walking {
        path,
        then_board: true,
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
                                let mut path = rules::launch_path(pad);
                                path.extend(rules::route_out(pad[0]));
                                path.push(mining_spot(rng));
                                speed = 0.0;
                                doing = Doing::Flying { path, then: AtEnd::Mine };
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
            Doing::Walking { path, then_board } => {
                let target = path[0];
                let (next, arrived) = step_toward(feet, target, WALK * dt);
                let heading = heading_of(feet, next).unwrap_or(0.0);
                feet = next;
                said.push(ClientMessage::Moved {
                    place: Place {
                        position: feet,
                        heading,
                    },
                });
                if arrived {
                    path.remove(0);
                    if path.is_empty() {
                        if *then_board {
                            said.push(ClientMessage::Pilot {
                                ship: Some(ship_id),
                            });
                            doing = Doing::Boarding { since: clock };
                        } else {
                            send_all(&mut write, said).await?;
                            write.send(Message::Close(None)).await.ok();
                            return Ok(());
                        }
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
                    let mut path: Vec<[f32; 3]> =
                        rules::route_out(pad[0]).into_iter().rev().collect();
                    path.extend(rules::launch_path(pad).into_iter().rev());
                    path.push(pad);
                    doing = Doing::Flying {
                        path,
                        then: AtEnd::Land,
                    };
                }
            }
            Doing::Parked { until } => {
                if clock > *until {
                    if done >= trips {
                        // Off the ship, back along the lanes to the gallery, and gone.
                        trace(name, "stepping off, going");
                        said.push(ClientMessage::Pilot { ship: None });
                        let mut path: Vec<[f32; 3]> =
                            rules::walk_to_pad(pad).into_iter().rev().collect();
                        feet = path.remove(0);
                        doing = Doing::Walking {
                            path,
                            then_board: false,
                        };
                    } else {
                        let mut path = rules::launch_path(pad);
                        path.extend(rules::route_out(pad[0]));
                        path.push(mining_spot(rng));
                        doing = Doing::Flying {
                            path,
                            then: AtEnd::Mine,
                        };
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

async fn send_all(
    write: &mut (impl SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    said: Vec<ClientMessage>,
) -> Result<()> {
    for message in said {
        write.send(Message::text(encode(&message))).await?;
    }
    Ok(())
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
