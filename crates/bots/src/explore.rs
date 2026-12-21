//! Expeditions: a bot that leaves the station's neighbourhood. Some look at a world of the solar
//! system, land if they can, walk round and come back; others cross the portal to Proxima b, and
//! build something simple there, for whoever comes later. All by the messages a player's game
//! sends, at the speeds the server allows.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use mmo_protocol::nav::{self, Anchor, Frame, Leg, Nav, Site, Warp};
use mmo_protocol::procgen::Rng;
use mmo_protocol::rules::{self, distance};
use mmo_protocol::starter::paint;
use mmo_protocol::{ClientMessage, Place, ServerMessage, ShipPlace, VoxelEdit, decode, encode};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::{STROLL, TICK, add, heading_of, look, normalize, scale, step_toward, sub, trace};

/// The station's own beacon, where every expedition ends.
const STATION: u16 = 0;
/// Bases a bot starts at most, and all the bots together.
const BASES_EACH: usize = 1;
const BASES_ALL: usize = 14;
/// A bot lays its voxels by so many, so often.
const VOXELS_AT_ONCE: usize = 2;

/// What an expedition is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aim {
    pub to: u16,
    pub build: bool,
    /// To work on the great work there ([`crate::work`]).
    pub work: bool,
}

/// Where to, this time: for nearly half of them Proxima b, the others somewhere of the solar
/// system. `bases`: how many this bot has, and how many all the bots have.
pub fn aim(nav: &Nav, rng: &mut Rng, bases: (usize, usize)) -> Option<Aim> {
    let find = |name: &str| nav.beacons.iter().position(|b| b.en == name);
    if rng.unit() < 0.55 {
        let work = rng.unit() < 0.7;
        return Some(Aim {
            to: find("Proxima b")? as u16,
            build: !work && bases.0 < BASES_EACH && bases.1 < BASES_ALL,
            work,
        });
    }
    let near: Vec<u16> = (0u16..)
        .zip(&nav.beacons)
        .filter(|(_, b)| b.system == nav::SOL)
        .filter(|(_, b)| !matches!(b.anchor, Anchor::Station | Anchor::Portal(_) | Anchor::Star))
        .map(|(id, _)| id)
        .collect();
    Some(Aim {
        to: *rng.pick(&near),
        build: false,
        work: false,
    })
}

/// To Proxima b, to begin the great work there.
pub fn founding(nav: &Nav) -> Option<Aim> {
    let to = nav.beacons.iter().position(|b| b.en == "Proxima b")? as u16;
    Some(Aim {
        to,
        build: false,
        work: true,
    })
}

/// A bot on an expedition, at the controls of its ship or on foot beside it.
pub struct Trip<'a, W, R> {
    pub write: &'a mut W,
    pub read: &'a mut R,
    pub name: &'a str,
    pub ship: u64,
    pub place: ShipPlace,
    pub nav: &'a Nav,
    /// The universe's time when `since` was.
    pub universe: f64,
    pub since: Instant,
    /// The great work, as this bot knows it.
    pub great: &'a mut Option<crate::work::Great>,
    /// The base to land beside, if any.
    pub beside: Option<u64>,
}

impl<W, R> Trip<'_, W, R>
where
    W: Sink<Message, Error = tungstenite::Error> + Unpin,
    R: Stream<Item = Result<Message, tungstenite::Error>> + Unpin,
{
    fn now(&self) -> f64 {
        self.universe + self.since.elapsed().as_secs_f64()
    }

    async fn say(&mut self, message: ClientMessage) -> Result<()> {
        Ok(self.write.send(Message::text(encode(&message))).await?)
    }

    /// Listens for so long, or until something is heard that `wanted` takes.
    async fn hear<T>(
        &mut self,
        seconds: f64,
        mut wanted: impl FnMut(&ServerMessage) -> Option<T>,
    ) -> Result<Option<T>> {
        let until = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        loop {
            let Ok(frame) = tokio::time::timeout_at(until, self.read.next()).await else {
                return Ok(None);
            };
            let Message::Text(text) = frame.context("the server is gone")?? else {
                continue;
            };
            if let Ok(message) = decode::<ServerMessage>(&text)
                && let Some(heard) = wanted(&message)
            {
                return Ok(Some(heard));
            }
        }
    }

    async fn rest(&mut self, seconds: f64) -> Result<()> {
        self.hear(seconds, |_| None::<()>).await.map(|_| ())
    }

    /// Flies straight to a point of the frame it is in, no faster than `top`, saying where it is.
    async fn fly(&mut self, to: [f32; 3], top: f32) -> Result<()> {
        let mut speed = 0.0f32;
        let mut last = Instant::now();
        loop {
            self.rest(TICK.as_secs_f64() * 2.0).await?;
            let dt = last.elapsed().as_secs_f32().min(0.5);
            last = Instant::now();
            let here = self.place.position;
            let left = distance(here, to);
            speed = (speed + top * 0.35 * dt).min(top).min(left * 0.6 + 20.0);
            let (next, arrived) = step_toward(here, to, speed * dt);
            if let Some(turn) = look(here, to) {
                self.place.rotation = crate::nlerp(self.place.rotation, turn, (2.5 * dt).min(1.0));
            }
            self.place.position = next;
            let (ship, place) = (self.ship, self.place);
            self.say(ClientMessage::ShipMoved { ship, place }).await?;
            if arrived {
                return Ok(());
            }
        }
    }

    /// Asked for a way on rails, the server's answer; none if it refuses.
    async fn sent_off(&mut self, asked: ClientMessage) -> Result<Option<Warp>> {
        self.say(asked).await?;
        let id = self.ship;
        self.hear(3.0, |m| match m {
            ServerMessage::ShipWarped { ship, warp } if *ship == id => Some(*warp),
            _ => None,
        })
        .await
    }

    /// Carried along to the end of a warp, a landing or a climb.
    async fn ride(&mut self, warp: Warp) -> Result<()> {
        let left = warp.start + warp.duration - self.now();
        self.rest(left.clamp(0.0, 120.0) + 0.6).await?;
        self.place = self
            .nav
            .arrival_place(&warp, self.ship)
            .context("a way that leads nowhere")?;
        Ok(())
    }

    /// In ultra-boost to a beacon, round a portal's ring first if it is in the way.
    async fn warp(&mut self, to: u16) -> Result<()> {
        let (frame, here) = (self.place.frame, self.place.position);
        if let Some(relay) = self.nav.round_the_ring(frame, here, to, self.now()) {
            self.fly(relay, nav::PORTAL_SPEED * 0.8).await?;
        }
        for _ in 0..4 {
            // At speed, straight ahead.
            let ahead = match look_of(self.place.rotation) {
                way if way[1].is_finite() => way,
                _ => [0.0, 0.0, -1.0],
            };
            let start = self.place.position;
            let mut last = Instant::now();
            for _ in 0..8 {
                self.rest(0.2).await?;
                let dt = last.elapsed().as_secs_f32().min(0.4);
                last = Instant::now();
                let on = scale(ahead, rules::CRUISE_SPEED * 0.95 * dt);
                self.place.position = add(self.place.position, on);
                let (ship, place) = (self.ship, self.place);
                self.say(ClientMessage::ShipMoved { ship, place }).await?;
            }
            let ship = self.ship;
            if let Some(warp) = self.sent_off(ClientMessage::Warp { ship, to }).await? {
                return self.ride(warp).await;
            }
            trace(self.name, format!("warp to {to} refused from {start:?}"));
        }
        bail!("no ultra-boost to beacon {to}")
    }

    /// Through the portal whose beacon it is at.
    async fn jump(&mut self) -> Result<()> {
        self.fly([0.0; 3], nav::PORTAL_SPEED * 0.8).await?;
        let id = self.ship;
        self.say(ClientMessage::Jump { ship: id }).await?;
        let out = self
            .hear(4.0, |m| match m {
                ServerMessage::ShipPlaced { ship, place } if *ship == id => Some(*place),
                _ => None,
            })
            .await?;
        self.place = out.context("the portal did not open")?;
        self.rest(1.0).await
    }

    /// Along a route, to its end.
    async fn follow(&mut self, legs: Vec<Leg>) -> Result<()> {
        let ship = self.ship;
        for leg in legs {
            trace(self.name, format!("{leg:?}"));
            match leg {
                Leg::Warp(to) => self.warp(to).await?,
                Leg::Jump(_) => self.jump().await?,
                Leg::Leap(_) => bail!("bots do not leap between the stars yet"),
                Leg::Land(body) => {
                    let asked = ClientMessage::Land {
                        ship,
                        body,
                        base: self.beside,
                        spot: None,
                    };
                    let warp = self.sent_off(asked).await?.context("no landing")?;
                    self.ride(warp).await?;
                }
                Leg::Climb(_) => {
                    let asked = ClientMessage::Climb { ship };
                    let warp = self.sent_off(asked).await?.context("no take-off")?;
                    self.ride(warp).await?;
                }
            }
        }
        Ok(())
    }

    /// On foot to a point of the ground, at ease.
    async fn walk(&mut self, site: &Site, feet: &mut [f32; 3], to: [f32; 2]) -> Result<()> {
        loop {
            self.rest(0.12).await?;
            let flat = [feet[0], 0.0, feet[2]];
            let (next, arrived) = step_toward(flat, [to[0], 0.0, to[1]], STROLL * 0.12);
            let heading = heading_of(flat, next).unwrap_or(0.0);
            *feet = [next[0], site.height(next[0], next[2]), next[2]];
            let place = Place {
                position: *feet,
                heading,
                frame: site.frame,
            };
            self.say(ClientMessage::Moved { place }).await?;
            if arrived {
                return Ok(());
            }
        }
    }

    /// Out there and back: the ship ends up off the station, its pilot at the controls.
    pub async fn go(&mut self, aim: Aim, rng: &mut Rng) -> Result<()> {
        self.beside = self.great.as_ref().filter(|_| aim.work).map(|g| g.id);
        self.follow(self.nav.route_down(self.place.frame, aim.to))
            .await?;
        if let Frame::Ground { body, .. } = self.place.frame {
            let (_, _, terrain) = self.nav.body(body).context("a ground of no world")?;
            let site = Site::new(terrain, self.place.frame);
            self.say(ClientMessage::Pilot { ship: None }).await?;
            self.rest(1.0).await?;
            let mut feet = [5.0, site.height(5.0, 0.0), 0.0];
            if aim.work {
                self.work(&site, &mut feet, rng).await?;
            } else if aim.build {
                self.build(&site, &mut feet, rng).await?;
            }
            for _ in 0..2 + rng.next_u64() % 4 {
                let a = rng.range(0.0, std::f32::consts::TAU);
                let r = rng.range(12.0, 70.0);
                self.walk(&site, &mut feet, [a.cos() * r, a.sin() * r])
                    .await?;
                self.rest(f64::from(rng.range(3.0, 15.0))).await?;
            }
            self.walk(&site, &mut feet, [5.0, 0.0]).await?;
            let (id, me) = (self.ship, self.name.to_string());
            self.say(ClientMessage::Pilot { ship: Some(id) }).await?;
            self.hear(5.0, |m| match m {
                ServerMessage::Piloted { ship, pilot } if *ship == id => {
                    (pilot.as_ref() == Some(&me)).then_some(())
                }
                _ => None,
            })
            .await?
            .context("its ship would not have it back")?;
            self.rest(2.0).await?;
        } else {
            // Nowhere to land: a look from near.
            let ahead = scale(look_of(self.place.rotation), rng.range(400.0, 900.0));
            let to = add(self.place.position, ahead);
            self.fly(to, rules::CRUISE_SPEED * 0.6).await?;
            self.rest(f64::from(rng.range(4.0, 15.0))).await?;
        }
        self.follow(self.nav.route(self.place.frame, STATION)).await
    }

    /// Its share of the great work: beside it, what it lacks from the ground up; or, when there is
    /// none yet, its first voxel and its mark.
    async fn work(&mut self, site: &Site, feet: &mut [f32; 3], rng: &mut Rng) -> Result<()> {
        use crate::work::{Great, MARK, SHARE};
        // One bot alone begins it (the others find it the next time they come aboard), or each
        // would begin one of its own.
        let founder = self.name == crate::NAMES[0];
        if self.great.is_none() && !founder {
            return Ok(());
        }
        if self.great.is_none() {
            let spot = [rng.range(-40.0, 40.0), 60.0 + rng.range(0.0, 30.0)];
            let beside = [spot[0], spot[1] - 30.0];
            self.walk(site, feet, beside).await?;
            let frame = site.frame_under(spot[0], spot[1]);
            self.say(ClientMessage::Found {
                frame,
                voxel: paint::CHROME,
            })
            .await?;
            let me = self.name.to_string();
            let base = self
                .hear(4.0, |m| match m {
                    ServerMessage::ShipAdded { ship } if ship.base && ship.owner == me => {
                        Some(ship.id)
                    }
                    _ => None,
                })
                .await?;
            let Some(base) = base else {
                trace(self.name, "the great work could not be begun");
                return Ok(());
            };
            let edit = VoxelEdit {
                at: MARK.0,
                voxel: MARK.1,
                ship: Some(base),
            };
            self.say(ClientMessage::Edit { edit }).await?;
            trace(self.name, "begins the great work");
            *self.great = Some(Great {
                id: base,
                frame,
                laid: [[0, 0, 0], MARK.0].into_iter().collect(),
            });
        }
        let Some((frame, id, missing)) = self.great.as_ref().map(|g| (g.frame, g.id, g.missing()))
        else {
            return Ok(());
        };
        // Up to it, on foot.
        if let Some((at, _)) = site.seen_from_here(frame) {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let to = [at[0] + a.cos() * 26.0, at[2] + a.sin() * 26.0];
            self.walk(site, feet, to).await?;
        }
        // Not all on the same voxels: somewhere among the next few shares.
        let skip = (rng.next_u64() as usize % 3) * SHARE;
        let share: Vec<_> = missing
            .iter()
            .skip(skip.min(missing.len().saturating_sub(SHARE)))
            .take(SHARE)
            .copied()
            .collect();
        trace(
            self.name,
            format!(
                "lays {} voxels of the great work, {} left",
                share.len(),
                missing.len()
            ),
        );
        for some in share.chunks(VOXELS_AT_ONCE * 2) {
            for &(at, voxel) in some {
                let edit = VoxelEdit {
                    at,
                    voxel,
                    ship: Some(id),
                };
                self.say(ClientMessage::Edit { edit }).await?;
            }
            self.rest(0.1).await?;
        }
        if let Some(great) = self.great.as_mut() {
            great.laid.extend(share.iter().map(|(at, _)| *at));
        }
        Ok(())
    }

    /// Something simple built on the ground, where it is even enough.
    async fn build(&mut self, site: &Site, feet: &mut [f32; 3], rng: &mut Rng) -> Result<()> {
        // The evenest of some places around.
        let spot = (0..40)
            .map(|_| {
                let a = rng.range(0.0, std::f32::consts::TAU);
                let r = rng.range(16.0, 42.0);
                let at = [a.cos() * r, a.sin() * r];
                let here = site.height(at[0], at[1]);
                let uneven = (0..12)
                    .map(|k| {
                        let a = k as f32 * 2.4;
                        let r = 1.0 + k as f32 * 0.3;
                        (site.height(at[0] + a.cos() * r, at[1] + a.sin() * r) - here).abs()
                    })
                    .fold(0.0, f32::max);
                (at, uneven)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(at, _)| at)
            .unwrap_or([20.0, 0.0]);
        let way = normalize([spot[0] - feet[0], 0.0, spot[1] - feet[2]]);
        let beside = sub([spot[0], 0.0, spot[1]], scale(way, 5.5));
        self.walk(site, feet, [beside[0], beside[2]]).await?;
        self.say(ClientMessage::Found {
            frame: site.frame_under(spot[0], spot[1]),
            voxel: paint::GUNMETAL,
        })
        .await?;
        let me = self.name.to_string();
        let base = self
            .hear(4.0, |m| match m {
                ServerMessage::ShipAdded { ship } if ship.base && ship.owner == me => Some(ship.id),
                _ => None,
            })
            .await?;
        let Some(base) = base else {
            trace(self.name, "no base");
            return Ok(());
        };
        let plan = plan(rng.next_u64());
        trace(self.name, format!("builds {} voxels", plan.len()));
        for some in plan.chunks(VOXELS_AT_ONCE) {
            for &(at, voxel) in some {
                let edit = VoxelEdit {
                    at,
                    voxel,
                    ship: Some(base),
                };
                self.say(ClientMessage::Edit { edit }).await?;
            }
            self.rest(0.1).await?;
        }
        Ok(())
    }
}

/// Which way a ship turned so looks.
fn look_of([x, y, z, w]: mmo_protocol::Quat) -> [f32; 3] {
    [
        -2.0 * (x * z + w * y),
        -2.0 * (y * z - w * x),
        -(1.0 - 2.0 * (x * x + y * y)),
    ]
}

/// What a bot builds, its voxels from the ground up (a quarter of a metre each, the first one, at
/// the origin, being there already): a cabin, a watchtower, a gate, a beacon or a stepped pyramid,
/// on foundations that reach down where the ground falls away.
pub fn plan(pick: u64) -> Vec<([i32; 3], u8)> {
    use paint::{CHROME, GLASS_CYAN, GUNMETAL, NEON_CYAN, NEON_MAGENTA, PANEL, SEAM};
    let neon = if pick & 8 == 0 {
        NEON_CYAN
    } else {
        NEON_MAGENTA
    };
    let (reach, high) = match pick % 5 {
        0 => (8, 12),
        1 => (5, 30),
        2 => (9, 20),
        3 => (4, 26),
        _ => (10, 11),
    };
    let voxel = |x: i32, y: i32, z: i32| -> Option<u8> {
        let (ax, az) = (x.abs(), z.abs());
        let far = ax.max(az);
        let corner = ax == reach && az == reach;
        match pick % 5 {
            // A cabin: a doorway, panes all round, a lit edge under its roof.
            0 => {
                if y < 0 {
                    return (far == reach).then_some(GUNMETAL);
                }
                let door = z == reach && ax < 3 && (1..9).contains(&y);
                match y {
                    0 => Some(PANEL),
                    12 => Some(PANEL),
                    _ if far < reach || door => None,
                    11 => Some(neon),
                    _ if corner => Some(GUNMETAL),
                    4..=7 => Some(GLASS_CYAN),
                    _ => Some(PANEL),
                }
            }
            // A watchtower: four posts, a deck, a light on top.
            1 => {
                let post = ax == 4 && az == 4;
                match y {
                    ..=19 if post => Some(GUNMETAL),
                    6 | 13 if far == 4 => Some(SEAM),
                    20 => Some(PANEL),
                    21..=23 if far == reach => Some(if y == 23 { neon } else { GLASS_CYAN }),
                    21..=28 if x == 0 && z == 0 => Some(CHROME),
                    29..=30 if far <= 1 => Some(neon),
                    _ => None,
                }
            }
            // A gate, lit within.
            2 => {
                let flat = ((x * x + (y - 10) * (y - 10)) as f32).sqrt();
                if az > 1 || (y < 0 && ax < 3) {
                    (y <= 0 && az <= 3 && ax <= 4).then_some(GUNMETAL)
                } else if (8.5..9.6).contains(&flat) {
                    Some(PANEL)
                } else if (7.5..8.5).contains(&flat) && z == 0 {
                    Some(neon)
                } else {
                    (y <= 1 && ax <= 4).then_some(GUNMETAL)
                }
            }
            // A beacon: a needle of chrome, lit in rings.
            3 => {
                if y <= 0 {
                    return (far <= reach).then_some(GUNMETAL);
                }
                let wide = 3 - y / 8;
                (ax + az <= wide.max(0)).then_some(if y % 6 == 0 || y > 23 { neon } else { CHROME })
            }
            // A stepped pyramid, a light at its top.
            _ => {
                if y < 0 {
                    return (far == reach).then_some(GUNMETAL);
                }
                let edge = reach - y;
                match far {
                    _ if y >= 10 => (far == 0).then_some(neon),
                    f if f == edge => Some(if y % 3 == 2 { neon } else { PANEL }),
                    f if f == edge - 1 => Some(SEAM),
                    _ => None,
                }
            }
        }
    };
    let mut all = Vec::new();
    // (The foundations go as deep as the ground may fall under so small a thing.)
    for y in -6..=high {
        for z in -reach..=reach {
            for x in -reach..=reach {
                if let Some(v) = voxel(x, y, z).filter(|_| [x, y, z] != [0, 0, 0]) {
                    all.push(([x, y, z], v));
                }
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_bots_build_is_small_and_stands_on_the_ground() {
        for pick in 0..16 {
            let plan = plan(pick);
            assert!((60..1_800).contains(&plan.len()), "{pick}: {}", plan.len());
            assert!(plan.iter().any(|(at, _)| at[1] < 0), "{pick}");
            assert!(plan.iter().any(|(at, _)| at[1] > 8), "{pick}");
            let lit = |v: u8| v == paint::NEON_CYAN || v == paint::NEON_MAGENTA;
            assert!(plan.iter().any(|(_, v)| lit(*v)), "{pick}");
        }
    }

    #[test]
    fn expeditions_go_to_worlds_and_some_build_on_proxima_b() {
        let nav = Nav::new();
        let mut rng = Rng::new(3);
        let aims: Vec<Aim> = (0..200)
            .filter_map(|_| aim(&nav, &mut rng, (0, 0)))
            .collect();
        assert_eq!(aims.len(), 200);
        let proxima = aims.iter().filter(|a| a.build || a.work).count();
        assert!((60..160).contains(&proxima), "{proxima}");
        assert!(aims.iter().filter(|a| a.work).count() > proxima / 2);
        for a in &aims {
            assert!(!nav.route(Frame::Station, a.to).is_empty(), "{a:?}");
            assert_eq!(
                a.build || a.work,
                nav.beacons[a.to as usize].en == "Proxima b"
            );
        }
        // No more once there are enough.
        assert!((0..50).all(|_| !aim(&nav, &mut rng, (BASES_EACH, 3)).unwrap().build));
        assert!((0..50).all(|_| !aim(&nav, &mut rng, (0, BASES_ALL)).unwrap().build));
    }

    #[test]
    fn a_ship_looks_the_way_it_is_turned() {
        for to in [[0.0, 0.0, -1.0], [1.0, 0.3, 0.2], [-0.4, -0.5, 0.7]] {
            let way = look_of(look([0.0; 3], to).unwrap());
            assert!(distance(way, normalize(to)) < 1e-4, "{to:?} {way:?}");
        }
    }
}
