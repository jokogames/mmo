//! What moves the ships nobody flies (a ship flown is moved by its pilot's game): the pulling and
//! the pushing lasers ([`mmo_protocol::laser`]), and their own drives, as their logic's blocks say
//! ([`mmo_protocol::drive`]); and what the sensors among those blocks see.
//!
//! The server does not have the station's own voxels, only the plan: a ship inside the hangar is
//! kept within its walls, its floor and its roof, and leaves only by the mouth; and a laser of the
//! station reaches ships only from the hangar or from out past the mouth.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use mmo_protocol::drive;
use mmo_protocol::laser::{self, V3};
use mmo_protocol::logic::{Cell, Kind, RATE, way_of};
use mmo_protocol::nav::Frame;
use mmo_protocol::rules::{
    self, ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF, HANGAR_HEIGHT, HANGAR_X, HANGAR_Z,
    MOUTH_Z, distance,
};
use mmo_protocol::{ServerMessage, ShipPlace};

use super::{Galaxy, ShipRecord};

/// A voxel's side, metres.
const VOXEL: f32 = 0.25;
/// Voxels tested against what stands round a ship moved, at most.
const PROBES: usize = 600;
/// How wide someone on foot is to a sensor, from their middle, metres.
const SOMEONE: f32 = 0.45;
/// How far a ship goes at once where there is something to run into, metres.
const STEP: f32 = 0.6;
/// How far from its core a ship's voxels are at most, metres.
const FARTHEST_VOXEL: f32 = mmo_protocol::MAX_SHIP_REACH as f32 * VOXEL * 1.8;

static STARTER: LazyLock<BTreeMap<[i32; 3], u8>> =
    LazyLock::new(|| mmo_protocol::starter::starter_ship().into_iter().collect());

fn voxels(ship: &ShipRecord) -> &BTreeMap<[i32; 3], u8> {
    if ship.starter { &STARTER } else { &ship.voxels }
}

/// Whether a ship has a voxel there: its core, or another.
fn solid(ship: &ShipRecord, at: [i32; 3]) -> bool {
    at == [0; 3] || voxels(ship).contains_key(&at)
}

/// A ship's shape as it matters here, in its own frame, metres.
pub struct Hull {
    low: V3,
    high: V3,
    /// How far its farthest corner is from its core.
    radius: f32,
    probes: Vec<V3>,
}

impl Hull {
    fn of(ship: &ShipRecord) -> Self {
        let cells = voxels(ship);
        let (mut low, mut high) = ([0; 3], [0; 3]);
        for at in cells.keys() {
            for i in 0..3 {
                low[i] = low[i].min(at[i]);
                high[i] = high[i].max(at[i]);
            }
        }
        let low = low.map(|c| (c as f32 - 0.5) * VOXEL);
        let high = high.map(|c| (c as f32 + 0.5) * VOXEL);
        let radius = (0..3)
            .map(|i| low[i].abs().max(high[i].abs()).powi(2))
            .sum::<f32>()
            .sqrt();
        let probes = cells
            .keys()
            .step_by(cells.len().div_ceil(PROBES).max(1))
            .chain([&[0; 3]])
            .map(|at| at.map(|c| c as f32 * VOXEL))
            .collect();
        Hull {
            low,
            high,
            radius,
            probes,
        }
    }

    /// The box it fills once placed there, along the frame's axes.
    fn placed(&self, place: &ShipPlace) -> (V3, V3) {
        let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for k in 0..8 {
            let corner = [0, 1, 2].map(|i| {
                if k >> i & 1 == 0 {
                    self.low[i]
                } else {
                    self.high[i]
                }
            });
            let at = out_of(place, corner);
            for i in 0..3 {
                low[i] = low[i].min(at[i]);
                high[i] = high[i].max(at[i]);
            }
        }
        (low, high)
    }
}

fn turn([x, y, z, w]: [f32; 4], v: V3) -> V3 {
    let cross = |a: V3, b: V3| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let q = [x, y, z];
    let t = cross(q, v).map(|c| c * 2.0);
    let u = cross(q, t);
    [0, 1, 2].map(|i| v[i] + w * t[i] + u[i])
}

fn turn_back([x, y, z, w]: [f32; 4], v: V3) -> V3 {
    turn([-x, -y, -z, w], v)
}

/// From a ship's frame to the one it is in, and back.
fn out_of(place: &ShipPlace, p: V3) -> V3 {
    let p = turn(place.rotation, p);
    [0, 1, 2].map(|i| p[i] + place.position[i])
}

fn into(place: &ShipPlace, p: V3) -> V3 {
    turn_back(place.rotation, [0, 1, 2].map(|i| p[i] - place.position[i]))
}

fn cell_of(p: V3) -> [i32; 3] {
    p.map(|c| (c / VOXEL + 0.5).floor() as i32)
}

/// One rotation after another.
fn then([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
    let q = [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ];
    let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    q.map(|c| c / length)
}

/// The turn a gyroscope looking that way gives a ship, about its own axes: its nose (-z) to that
/// side, or a roll.
fn turn_to(way: Cell) -> V3 {
    let [x, y, z] = way.map(|c| c as f32);
    [y, -x, z]
}

fn toward(from: f32, to: f32, step: f32) -> f32 {
    from + (to - from).clamp(-step, step)
}

/// A beam under way: what it stands on, from where and which way, its reach, and what stops it
/// there if that is no ship.
struct Beam {
    of: Option<u64>,
    frame: Frame,
    from: V3,
    way: V3,
    reach: f32,
    stopped: Option<Stop>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stop {
    /// The station's walls, or what is built there.
    Wall,
    /// The ship or the base it stands on.
    Own,
    Rock,
}

/// How far a beam goes in the station's frame before the hangar stops it: `None` when it starts
/// where the station is in the way.
fn clear(from: V3, way: V3) -> Option<f32> {
    if from[2] < MOUTH_Z {
        return Some(f32::INFINITY);
    }
    if !rules::in_hangar(from) {
        return None;
    }
    let (low, high) = hangar();
    let mut reach = f32::INFINITY;
    for i in 0..3 {
        // (Out by the mouth, nothing stops it.)
        if way[i] > 1e-6 {
            reach = reach.min((high[i] - from[i]) / way[i]);
        } else if way[i] < -1e-6 && i != 2 {
            reach = reach.min((low[i] - from[i]) / way[i]);
        }
    }
    Some(reach.max(0.0))
}

fn hangar() -> (V3, V3) {
    (
        [HANGAR_X.0, 0.0, HANGAR_Z.0],
        [HANGAR_X.1, HANGAR_HEIGHT, HANGAR_Z.1],
    )
}

/// Whether a box, moved along an axis, went into the hangar's sides.
fn into_the_hangar(before: (V3, V3), after: (V3, V3), axis: usize) -> bool {
    if after.0[2] >= MOUTH_Z || after.1[2] > MOUTH_Z {
        let (low, high) = hangar();
        let out = |b: (V3, V3), i: usize| (low[i] - b.0[i]).max(b.1[i] - high[i]).max(0.0);
        if axis == 2 {
            // To the bottom of the hangar, or in by the mouth but not straight.
            let deeper = after.1[2] > before.1[2];
            return deeper && (after.1[2] > high[2] || out(after, 0) + out(after, 1) > 0.05);
        }
        return out(after, axis) > out(before, axis) + 1e-4;
    }
    false
}

/// Whether a ship so large, moved, went nearer the asteroid's highest ground than it may.
fn into_the_rock(before: V3, after: V3, radius: f32) -> bool {
    let far = distance(after, ASTEROID_CENTER);
    far < ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF) + radius
        && far < distance(before, ASTEROID_CENTER)
}

/// Whether a beam meets someone standing there (their feet), before what stops it.
fn meets_someone(beam: &Beam, feet: V3) -> bool {
    [0.4, 0.8, 1.2, 1.6].iter().any(|high| {
        let to = [
            feet[0] - beam.from[0],
            feet[1] + high - beam.from[1],
            feet[2] - beam.from[2],
        ];
        let along = (0..3).map(|i| to[i] * beam.way[i]).sum::<f32>();
        let foot = beam.way.map(|c| c * along.clamp(0.0, beam.reach));
        distance(to, foot) < SOMEONE
    })
}

impl Galaxy {
    /// Whether a ship or a base has a voxel there, but a door open.
    fn full(&self, id: u64, at: Cell) -> bool {
        self.ships.get(&id).is_some_and(|s| {
            solid(s, at)
                && !self
                    .circuits
                    .get(&Some(id))
                    .is_some_and(|c| c.is_on(at) && c.kind(at).is_none())
        })
    }

    /// The paint of a block of the station's or of a ship's.
    fn block(&self, of: Option<u64>, at: Cell) -> Option<u8> {
        match of {
            None => self.station_edits.get(&at),
            Some(id) => self.ships.get(&id)?.voxels.get(&at),
        }
        .copied()
    }

    /// Whether a ship is out somewhere it can move by itself or be moved: not a base, not landed,
    /// not on its way elsewhere.
    fn adrift(&self, id: u64) -> bool {
        self.ships.get(&id).is_some_and(|ship| {
            !ship.base
                && !matches!(ship.place.frame, Frame::Ground { .. })
                && self
                    .flights
                    .get(&id)
                    .is_none_or(|f| self.time() >= f.arrives)
        })
    }

    /// Straight ahead of a block that looks somewhere, `range` metres at most, but from what is
    /// landed or on its way elsewhere.
    fn ahead(&self, of: Option<u64>, at: Cell, range: f32) -> Option<Beam> {
        let way = way_of(self.block(of, at)?)?.map(|c| c as f32);
        let (frame, from, way, own) = match of {
            None => {
                let from = [0, 1, 2].map(|i| (at[i] as f32 + 0.5) * VOXEL + way[i] * VOXEL * 0.51);
                (Frame::Station, from, way, None)
            }
            Some(id) => {
                let ship = self.ships.get(&id).filter(|s| {
                    // (A base on a world has nothing round it that flies.)
                    self.adrift(id) || s.base && s.place.frame.has_deck()
                })?;
                let start = [0, 1, 2].map(|i| at[i] as f32 * VOXEL + way[i] * VOXEL * 0.51);
                let own = laser::meets(start, way, range, VOXEL, |c| self.full(id, c));
                let from = out_of(&ship.place, start);
                let way = turn(ship.place.rotation, way);
                (ship.place.frame, from, way, own)
            }
        };
        let mut beam = Beam {
            of,
            frame,
            from,
            way,
            reach: range,
            stopped: None,
        };
        let mut stop = |far: Option<f32>, by: Stop| {
            if let Some(far) = far.filter(|far| *far < beam.reach) {
                beam.reach = far;
                beam.stopped = Some(by);
            }
        };
        stop(own.map(|(_, far)| far), Stop::Own);
        if frame == Frame::Station {
            stop(Some(clear(from, way)?), Stop::Wall);
            stop(drive::meets_rock(from, way), Stop::Rock);
            // (The station's voxels start at its origin, a ship's are centred on theirs.)
            let shifted = from.map(|c| c - VOXEL / 2.0);
            let built = laser::meets(shifted, way, range, VOXEL, |c| {
                self.station_edits.get(&c).is_some_and(|v| *v != 0)
            });
            stop(built.map(|(_, far)| far), Stop::Wall);
        }
        Some(beam)
    }

    fn hull(&mut self, id: u64) -> Option<&Hull> {
        let ship = self.ships.get(&id)?;
        Some(self.hulls.entry(id).or_insert_with(|| Hull::of(ship)))
    }

    /// The ship a beam meets first, and how far.
    fn met(&mut self, beam: &Beam) -> Option<(u64, f32)> {
        let near: Vec<u64> = self
            .ships
            .iter()
            .filter(|(id, s)| {
                s.place.frame == beam.frame && beam.of != Some(**id) && self.seen(**id)
            })
            .map(|(id, _)| *id)
            .collect();
        let mut first: Option<(u64, f32)> = None;
        for id in near {
            let radius = self.hull(id)?.radius;
            let ship = &self.ships[&id];
            // How far along the beam its core is, and how far off it.
            let to = [0, 1, 2].map(|i| ship.place.position[i] - beam.from[i]);
            let along = (0..3).map(|i| to[i] * beam.way[i]).sum::<f32>();
            let foot = beam.way.map(|c| c * along.clamp(0.0, beam.reach));
            if distance(to, foot) > radius {
                continue;
            }
            let from = into(&ship.place, beam.from);
            let way = turn_back(ship.place.rotation, beam.way);
            let hit = laser::meets(from, way, beam.reach, VOXEL, |c| self.full(id, c));
            if let Some((_, far)) = hit
                && first.is_none_or(|(_, f)| far < f)
            {
                first = Some((id, far));
            }
        }
        first
    }

    /// Whether a ship going `far` from there may run into another, or into the station.
    fn crowded(&mut self, id: u64, place: &ShipPlace, far: f32) -> bool {
        if place.frame == Frame::Station && place.position[2] > MOUTH_Z - far - 20.0 {
            return true;
        }
        let near = self
            .ships
            .iter()
            .filter(|(other, s)| **other != id && s.place.frame == place.frame)
            .filter(|(_, s)| {
                s.base || distance(s.place.position, place.position) < far + FARTHEST_VOXEL * 2.0
            })
            .map(|(other, _)| *other)
            .collect::<Vec<_>>();
        let own = self.hull(id).map_or(0.0, |h| h.radius);
        near.into_iter().any(|other| {
            let room = own + far + self.hull(other).map_or(0.0, |h| h.radius);
            distance(self.ships[&other].place.position, place.position) < room
        })
    }

    /// Whether a ship put there would be in another, or in what was built aboard.
    fn in_something(&mut self, id: u64, place: &ShipPlace) -> bool {
        let Some(hull) = self.hull(id) else {
            return false;
        };
        let radius = hull.radius;
        let probes: Vec<V3> = hull.probes.iter().map(|p| out_of(place, *p)).collect();
        if place.frame == Frame::Station
            && probes.iter().any(|p| {
                let at = p.map(|c| (c / VOXEL).floor() as i32);
                self.station_edits.get(&at).is_some_and(|v| *v != 0)
            })
        {
            return true;
        }
        let others: Vec<u64> = self
            .ships
            .iter()
            .filter(|(other, s)| {
                **other != id && s.place.frame == place.frame && self.seen(**other)
            })
            .map(|(other, _)| *other)
            .collect();
        others.into_iter().any(|other| {
            let room = radius + self.hull(other).map_or(0.0, |h| h.radius);
            let ship = &self.ships[&other];
            distance(ship.place.position, place.position) < room
                && probes
                    .iter()
                    .any(|p| self.full(other, cell_of(into(&ship.place, *p))))
        })
    }

    /// What the sensors asked to look see now: to be worked out before the logic's own tick.
    pub fn tick_senses(&mut self) {
        let resting = self.resting();
        let asked: Vec<(Option<u64>, Cell, Kind)> = self
            .circuits
            .iter()
            .filter(|(of, _)| !resting.contains(of))
            .flat_map(|(of, c)| c.sensors().map(|(at, kind)| (*of, at, kind)))
            .collect();
        for (of, at, kind) in asked {
            let sees = self.sees(of, at, kind);
            if let Some(circuit) = self.circuits.get_mut(&of) {
                circuit.sense(at, sees);
            }
        }
    }

    fn sees(&mut self, of: Option<u64>, at: Cell, kind: Kind) -> bool {
        if kind == Kind::Range {
            // (Farther when it goes there fast: in time to brake.)
            let way = of.zip(self.block(of, at).and_then(way_of));
            let going = way.map_or(0.0, |(id, way)| {
                let speed = self.drifts.get(&id).copied().unwrap_or_default();
                let turned = self.ships.get(&id).map(|s| s.place.rotation);
                let way = turn(
                    turned.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    way.map(|c| c as f32),
                );
                (0..3).map(|i| speed[i] * way[i]).sum()
            });
            let Some(beam) = self.ahead(of, at, drive::sight(going)) else {
                return false;
            };
            // (What it stands on is no obstacle.)
            // (What does not fly sees people too: for doors.)
            let flies = of.is_some_and(|id| self.ships.get(&id).is_some_and(|s| !s.base));
            return matches!(beam.stopped, Some(Stop::Wall | Stop::Rock))
                || self.met(&beam).is_some()
                || !flies
                    && self.present.values().any(|p| {
                        p.frame == beam.frame
                            && meets_someone(&beam, p.from)
                            && !self.pilots.values().any(|name| *name == p.name)
                    });
        }
        // The others are a ship's own.
        let Some((id, ship)) = of.and_then(|id| Some((id, self.ships.get(&id)?))) else {
            return false;
        };
        let place = ship.place;
        let aboard = place.frame == Frame::Station;
        let target = match kind {
            Kind::Full => return ship.hold >= rules::HOLD as f32,
            Kind::Dock => return aboard && rules::in_hangar(place.position),
            _ if !self.adrift(id) => None,
            Kind::SeekRock if aboard => drive::to_rock(place.position),
            Kind::SeekHome if aboard => drive::to_hangar(place.position),
            Kind::SeekBeacon => self.beacon(id, &place),
            _ => None,
        };
        let way = self.block(of, at).and_then(way_of);
        let (Some(target), Some(way)) = (target, way) else {
            return false;
        };
        let to = [0, 1, 2].map(|i| target[i] - place.position[i]);
        let speed = self.drifts.get(&id).copied().unwrap_or_default();
        drive::seeks(to, turn(place.rotation, way.map(|c| c as f32)), speed)
    }

    /// Where a ship goes to be beside the nearest beacon calling in its frame, not its own.
    fn beacon(&self, id: u64, place: &ShipPlace) -> Option<V3> {
        let nearest = self
            .circuits
            .iter()
            .filter(|(of, _)| **of != Some(id))
            .flat_map(|(of, c)| c.working(|k| k == Kind::Beacon).map(|(at, _)| (*of, at)))
            .filter_map(|(of, at)| match of {
                None => {
                    (place.frame == Frame::Station).then(|| at.map(|c| (c as f32 + 0.5) * VOXEL))
                }
                Some(of) => self
                    .ships
                    .get(&of)
                    .filter(|s| s.place.frame == place.frame)
                    .map(|s| out_of(&s.place, at.map(|c| c as f32 * VOXEL))),
            })
            .min_by(|a, b| distance(*a, place.position).total_cmp(&distance(*b, place.position)))?;
        let far = distance(nearest, place.position);
        (far > drive::BESIDE + 1.0).then(|| {
            let share = (far - drive::BESIDE) / far;
            [0, 1, 2].map(|i| place.position[i] + (nearest[i] - place.position[i]) * share)
        })
    }

    /// The ships whose own drives may work now: with some, and nobody at the controls.
    fn driven(&self) -> Vec<u64> {
        self.circuits
            .iter()
            .filter(|(_, c)| c.has(Kind::is_drive))
            .filter_map(|(of, _)| *of)
            .filter(|id| !self.pilots.contains_key(id) && self.adrift(*id))
            .collect()
    }

    /// The speed a ship's thrusters and what lasers want of it bring it to, and how it turns.
    fn driven_speed(&self, id: u64, was: V3, lasers: V3, dt: f32) -> (V3, V3) {
        let (Some(ship), Some(circuit)) = (self.ships.get(&id), self.circuits.get(&Some(id)))
        else {
            return (was, [0.0; 3]);
        };
        let ways = |of: Kind| {
            circuit
                .working(move |k| k == of)
                .filter_map(|(at, _)| way_of(*ship.voxels.get(&at)?))
        };
        let spin = self.spins.get(&id).copied().unwrap_or_default();
        let mut turning = [0.0f32; 3];
        for way in ways(Kind::Gyro) {
            let turn = turn_to(way);
            turning = [0, 1, 2].map(|i| (turning[i] + turn[i]).clamp(-1.0, 1.0));
        }
        let spin = [0, 1, 2].map(|i| {
            toward(
                spin[i],
                turning[i] * drive::TURN,
                drive::TURN_ACCELERATION * dt,
            )
        });
        if !circuit.has(|k| k == Kind::Thruster) {
            return (laser::eased(was, lasers, dt), spin);
        }
        // Away from where they look.
        let mut push = [0i32; 3];
        for way in ways(Kind::Thruster) {
            push = [0, 1, 2].map(|i| push[i] - way[i]);
        }
        let top =
            rules::CRUISE_SPEED / (push.iter().filter(|p| **p != 0).count().max(1) as f32).sqrt();
        let was = turn_back(ship.place.rotation, was);
        let lasers = turn_back(ship.place.rotation, lasers);
        let speed = [0, 1, 2].map(|i| {
            let wanted = push[i].signum() as f32 * top + lasers[i];
            let gather = drive::acceleration(push[i].unsigned_abs() as usize, ship.voxels.len());
            // Faster already, or going the other way: it brakes.
            let slowing = was[i] * wanted <= 0.0 || was[i].abs() > wanted.abs();
            let rate = if push[i] == 0 || slowing {
                gather.max(drive::BRAKE)
            } else {
                gather
            };
            toward(was[i], wanted, rate * dt)
        });
        (turn(ship.place.rotation, speed), spin)
    }

    /// A tick of what moves the ships nobody flies, lasers and their own drives: where they are
    /// now and what their holds have, to tell everyone.
    pub fn tick_moves(&mut self) -> Vec<ServerMessage> {
        let resting = self.resting();
        let firing: Vec<(Option<u64>, Cell)> = self
            .circuits
            .iter()
            .filter(|(of, _)| !resting.contains(of))
            .flat_map(|(of, c)| c.firing().map(|at| (*of, at)))
            .collect();
        let mut driven = self.driven();
        driven.retain(|id| !resting.contains(&Some(*id)));
        if firing.is_empty() && driven.is_empty() && self.drifts.is_empty() {
            return Vec::new();
        }
        let dt = (1.0 / RATE) as f32;
        let mut wanted: BTreeMap<u64, V3> = self
            .drifts
            .keys()
            .chain(&driven)
            .map(|id| (*id, [0.0; 3]))
            .collect();
        for (of, at) in firing {
            let Some((_, pulls)) = self.block(of, at).and_then(laser::beam) else {
                continue;
            };
            let Some(beam) = self.ahead(of, at, laser::RANGE) else {
                continue;
            };
            let Some((id, far)) = self.met(&beam) else {
                continue;
            };
            let speed = laser::wanted(beam.way, pulls, far);
            let sum = wanted.entry(id).or_default();
            *sum = [0, 1, 2].map(|i| sum[i] + speed[i]);
        }
        let mut told = Vec::new();
        for (id, wanted) in wanted {
            let was = self.drifts.remove(&id).unwrap_or_default();
            if self.pilots.contains_key(&id) || !self.adrift(id) {
                self.spins.remove(&id);
                continue;
            }
            let (speed, spin) = if driven.contains(&id) {
                self.driven_speed(id, was, wanted, dt)
            } else {
                (laser::eased(was, wanted, dt), [0.0; 3])
            };
            if let Some(place) = self.carry(id, speed, spin, dt) {
                told.push(ServerMessage::ShipMoved { ship: id, place });
            }
        }
        for id in driven {
            told.extend(self.work(id, dt));
        }
        told
    }

    /// A ship moved and turned for `dt` seconds, but into nothing: where it is now, if it moved.
    fn carry(&mut self, id: u64, mut speed: V3, spin: V3, dt: f32) -> Option<ShipPlace> {
        let still = |v: V3| v.iter().all(|c| c.abs() < 0.01);
        self.spins.remove(&id);
        if still(speed) && still(spin) {
            return None;
        }
        let before = self.ships.get(&id)?.place;
        // Each way on its own, so that it slides along what it touches. (A ship already in
        // something is let out of it.)
        let stuck = self.in_something(id, &before);
        let mut place = before;
        // By small steps where there is something to run into.
        let far = speed.iter().map(|c| c * c).sum::<f32>().sqrt() * dt;
        let steps = if far > STEP && self.crowded(id, &before, far) {
            (far / STEP).ceil() as usize
        } else {
            1
        };
        let dt_step = dt / steps as f32;
        for axis in (0..steps).flat_map(|_| 0..3) {
            if speed[axis] == 0.0 {
                continue;
            }
            let mut there = place;
            there.position[axis] += speed[axis] * dt_step;
            let hull = self.hull(id)?;
            let walls = before.frame == Frame::Station
                && (into_the_hangar(hull.placed(&place), hull.placed(&there), axis)
                    || into_the_rock(place.position, there.position, hull.radius));
            if walls || !there.is_sane() || !stuck && self.in_something(id, &there) {
                speed[axis] = 0.0;
            } else {
                place = there;
            }
        }
        let angle = spin.iter().map(|c| c * c).sum::<f32>().sqrt() * dt;
        if angle > 1e-5 {
            let half = (angle / 2.0).sin() * dt / angle;
            let [x, y, z] = spin.map(|c| c * half);
            let mut there = place;
            there.rotation = then(place.rotation, [x, y, z, (angle / 2.0).cos()]);
            let hull = self.hull(id)?;
            let walls = before.frame == Frame::Station
                && (0..3).any(|a| into_the_hangar(hull.placed(&place), hull.placed(&there), a));
            if !walls && (stuck || !self.in_something(id, &there)) {
                place = there;
                self.spins.insert(id, spin);
            }
        }
        if speed != [0.0; 3] {
            self.drifts.insert(id, speed);
        }
        if place == before {
            return None;
        }
        self.ships.get_mut(&id)?.place = place;
        self.dirty = true;
        Some(place)
    }

    /// What a ship's drills and unloader do in `dt` seconds.
    fn work(&mut self, id: u64, dt: f32) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        let (drills, unloads) = {
            let Some(circuit) = self.circuits.get(&Some(id)) else {
                return told;
            };
            let drills: Vec<Cell> = circuit
                .working(|k| k == Kind::Drill)
                .map(|(at, _)| at)
                .collect();
            (
                drills,
                circuit.working(|k| k == Kind::Unload).next().is_some(),
            )
        };
        let Some((place, hold)) = self.ships.get(&id).map(|s| (s.place, s.hold)) else {
            return told;
        };
        if place.frame != Frame::Station {
            return told;
        }
        // (One laser's rate, however many there are: as for a pilot.)
        let mining = hold < rules::HOLD as f32
            && rules::within_mining_range(place.position)
            && drills.into_iter().any(|at| {
                self.ahead(Some(id), at, drive::DRILL)
                    .is_some_and(|b| b.stopped == Some(Stop::Rock) && self.met(&b).is_none())
            });
        let Some(ship) = self.ships.get_mut(&id) else {
            return told;
        };
        let has = |ore: u32| ServerMessage::Hold {
            ship: id,
            ore,
            mining: false,
        };
        if mining {
            ship.hold = (hold + rules::MINING_RATE * dt).min(rules::HOLD as f32);
            self.dirty = true;
            if ship.hold as u32 != hold as u32 {
                told.push(has(ship.hold as u32));
            }
        } else if unloads && hold >= 1.0 && rules::in_hangar(place.position) {
            let owner = ship.owner.clone();
            if let Some(record) = self.players.get_mut(&owner) {
                ship.hold = 0.0;
                record.ore += hold as u64;
                self.dirty = true;
                told.push(has(0));
                told.push(ServerMessage::Delivered {
                    owner,
                    ore: record.ore,
                });
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::VoxelEdit;
    use mmo_protocol::logic::{Kind, WAYS, turned};

    fn galaxy(name: &str) -> Galaxy {
        let dir = std::env::temp_dir().join(format!("mmo-tractor-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        Galaxy::load_or_create(&dir, "test", 1).unwrap()
    }

    fn at(position: V3) -> ShipPlace {
        ShipPlace {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Station,
        }
    }

    /// A laser aboard, looking along +x at the hangar's height of 5 m, on by a NOT beside it.
    fn laser(galaxy: &mut Galaxy, kind: Kind) -> V3 {
        let cell = [0, 20, -600];
        let gate = [0, 21, -600];
        for (at, voxel) in [
            (cell, turned(kind.paint(), WAYS[1])),
            (gate, Kind::Not.paint()),
        ] {
            assert!(galaxy.edit(VoxelEdit {
                at,
                voxel,
                ship: None
            }));
        }
        let circuit = galaxy.circuits.get_mut(&None).unwrap();
        assert_eq!(circuit.link(gate, cell), Some(true));
        cell.map(|c| (c as f32 + 0.5) * VOXEL)
    }

    fn run(galaxy: &mut Galaxy, seconds: usize) {
        for _ in 0..seconds * RATE as usize {
            galaxy.tick_senses();
            galaxy.tick_logic();
            galaxy.tick_moves();
        }
    }

    #[test]
    fn a_ship_is_drawn_in_or_driven_to_the_wall() {
        for kind in [Kind::Pull, Kind::Push] {
            let mut galaxy = galaxy(&format!("{kind:?}"));
            let from = laser(&mut galaxy, kind);
            let hit = galaxy
                .new_ship("Alpha", at([40.0, from[1], from[2]]))
                .unwrap();
            // Another, off the beam: not moved.
            let aside = galaxy
                .new_ship("Alpha", at([40.0, from[1] + 6.0, from[2]]))
                .unwrap();
            run(&mut galaxy, 20);
            let x = galaxy.ships[&hit].place.position[0];
            if kind == Kind::Pull {
                assert!((x - laser::HOLD).abs() < 1.0, "{x}");
            } else {
                assert!((HANGAR_X.1 - 2.0..HANGAR_X.1).contains(&x), "{x}");
            }
            assert_eq!(galaxy.ships[&aside].place.position[0], 40.0);
        }
    }

    #[test]
    fn a_laser_moves_neither_a_ship_flown_nor_through_a_wall() {
        let mut galaxy = galaxy("wall");
        let from = laser(&mut galaxy, Kind::Push);
        let id = galaxy
            .new_ship("Alpha", at([40.0, from[1], from[2]]))
            .unwrap();
        galaxy.pilots.insert(id, "Alpha".into());
        run(&mut galaxy, 2);
        assert_eq!(galaxy.ships[&id].place.position[0], 40.0);
        galaxy.pilots.clear();
        // A plate between them, then taken off.
        let plate = |voxel| VoxelEdit {
            at: [80, 20, -600],
            voxel,
            ship: None,
        };
        assert!(galaxy.edit(plate(1)));
        run(&mut galaxy, 2);
        assert_eq!(galaxy.ships[&id].place.position[0], 40.0);
        assert!(galaxy.edit(plate(0)));
        run(&mut galaxy, 2);
        assert!(galaxy.ships[&id].place.position[0] > 45.0);
    }

    fn ship(galaxy: &mut Galaxy, position: V3, voxels: &[(Cell, u8)]) -> u64 {
        let id = galaxy.new_ship("Alpha", at(position)).unwrap();
        for &(at, voxel) in voxels {
            let edit = VoxelEdit {
                at,
                voxel,
                ship: Some(id),
            };
            assert_eq!(galaxy.edit_ship(edit), crate::galaxy::ShipEdit::Taken);
        }
        id
    }

    fn link(galaxy: &mut Galaxy, id: u64, from: Cell, to: Cell) {
        let circuit = galaxy.circuits.get_mut(&Some(id)).unwrap();
        assert_eq!(circuit.link(from, to), Some(true));
    }

    #[test]
    fn the_drone_mines_and_comes_back_by_itself() {
        let mut galaxy = galaxy("drone");
        galaxy.arrive("Alpha", false);
        let start = [14.0, mmo_protocol::drone::HEIGHT, -90.0];
        let id = galaxy.new_drone("Alpha", at(start)).unwrap();
        run(&mut galaxy, 10);
        assert_eq!(
            galaxy.ships[&id].place.position, start,
            "it waits to be turned on"
        );
        let switch = mmo_protocol::drone::SWITCH;
        assert!(galaxy.circuits.get_mut(&Some(id)).unwrap().press(switch));
        let mut trips = Vec::new();
        let mut far = 0.0f32;
        for tick in 0..RATE as usize * 600 {
            galaxy.tick_senses();
            galaxy.tick_logic();
            for told in galaxy.tick_moves() {
                if let ServerMessage::Delivered { owner, ore } = told {
                    assert_eq!(owner, "Alpha");
                    trips.push((tick as f64 / RATE, ore));
                }
            }
            let p = galaxy.ships[&id].place.position;
            far = far.max(distance(p, start));
            // Never in the station, nor in the rock.
            assert!(rules::in_hangar(p) || p[2] < MOUTH_Z, "{p:?}");
            assert!(distance(p, ASTEROID_CENTER) > ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF));
        }
        println!("trips {trips:?}, {far} m away");
        assert!(trips.len() >= 3 && far > 2_000.0, "{trips:?}");
        assert_eq!(trips[1].1, 2 * u64::from(rules::HOLD));
        // Turned off, it comes home and stays there.
        galaxy.circuits.get_mut(&Some(id)).unwrap().press(switch);
        run(&mut galaxy, 150);
        let home = galaxy.ships[&id].place.position;
        assert!(rules::in_hangar(home) && home[1] < 5.0, "{home:?}");
        run(&mut galaxy, 10);
        assert_eq!(galaxy.ships[&id].place.position, home);
        // At its controls, its pilot decides.
        galaxy.circuits.get_mut(&Some(id)).unwrap().press(switch);
        galaxy.pilots.insert(id, "Alpha".into());
        run(&mut galaxy, 10);
        assert_eq!(galaxy.ships[&id].place.position, home);
    }

    #[test]
    fn a_ship_goes_to_a_beacon_and_stops_before_a_wall() {
        let mut galaxy = galaxy("beacon");
        // On at once: a NOT with no parent.
        let (on, engine, eye) = ([0, 1, 0], [0, 0, 2], [0, 0, -2]);
        let ahead = [0, 0, -1];
        let blocks = |sensor: Kind| {
            [
                (on, Kind::Not.paint()),
                (engine, Kind::Thruster.facing([0, 0, 1])),
                (eye, sensor.facing(ahead)),
            ]
        };
        let seeker = ship(&mut galaxy, [0.0, 10.0, -80.0], &blocks(Kind::SeekBeacon));
        link(&mut galaxy, seeker, eye, engine);
        run(&mut galaxy, 2);
        assert_eq!(galaxy.ships[&seeker].place.position[2], -80.0, "none calls");
        let calls = ship(
            &mut galaxy,
            [0.0, 10.0, -160.0],
            &[(on, Kind::Beacon.paint())],
        );
        run(&mut galaxy, 20);
        let z = galaxy.ships[&seeker].place.position[2];
        assert!((z + 160.0 - drive::BESIDE).abs() < 3.0, "{z}");
        // Another goes on until something is near ahead.
        let careful = ship(&mut galaxy, [0.0, 20.0, -100.0], &blocks(Kind::Range));
        let wall = ship(&mut galaxy, [0.0, 20.0, -180.0], &[]);
        let go = [0, 2, 0];
        let edit = VoxelEdit {
            at: go,
            voxel: Kind::Not.paint(),
            ship: Some(careful),
        };
        galaxy.edit_ship(edit);
        link(&mut galaxy, careful, eye, go);
        link(&mut galaxy, careful, go, engine);
        run(&mut galaxy, 20);
        let z = galaxy.ships[&careful].place.position[2];
        assert!((-178.0..-140.0).contains(&z), "{z}");
        assert_eq!(galaxy.ships[&wall].place.position[2], -180.0);
        assert_eq!(galaxy.ships[&calls].place.position[2], -160.0);
    }

    #[test]
    fn gyroscopes_turn_the_nose_where_they_look() {
        for way in WAYS {
            let mut galaxy = galaxy(&format!("gyro{way:?}"));
            let (on, gyro) = ([0, 1, 0], [0, 2, 0]);
            let id = ship(
                &mut galaxy,
                [0.0, 15.0, -100.0],
                &[(on, Kind::Not.paint()), (gyro, Kind::Gyro.facing(way))],
            );
            link(&mut galaxy, id, on, gyro);
            run(&mut galaxy, 2);
            let turned = galaxy.ships[&id].place.rotation;
            let way = way.map(|c| c as f32);
            let nose = turn(turned, [0.0, 0.0, -1.0]);
            if way[2] == 0.0 {
                let to = (0..3).map(|i| nose[i] * way[i]).sum::<f32>();
                assert!(to > 0.5, "{way:?}: {nose:?}");
            } else {
                // Rolled, its nose where it was; to the right looking ahead.
                assert!(nose[2] < -0.999);
                assert!(turn(turned, [0.0, 1.0, 0.0])[0] * -way[2] > 0.5);
            }
        }
    }

    #[test]
    fn a_ship_on_its_pad_can_be_pushed_out_by_the_mouth_only() {
        let box_at = |z: f32, x: f32| ([x - 2.0, 1.0, z - 2.0], [x + 2.0, 4.0, z + 2.0]);
        let went = |a, b, axis| into_the_hangar(a, b, axis);
        assert!(!went(box_at(-206.0, 0.0), box_at(-209.0, 0.0), 2));
        assert!(!went(box_at(-215.0, 0.0), box_at(-213.0, 0.0), 2));
        assert!(went(box_at(-213.0, 300.0), box_at(-211.0, 300.0), 2));
        assert!(went(box_at(-150.0, 119.0), box_at(-150.0, 121.0), 0));
        assert!(went(box_at(-73.0, 0.0), box_at(-71.0, 0.0), 2));
    }
}
