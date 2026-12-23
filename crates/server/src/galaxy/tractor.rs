//! The pulling and the pushing lasers ([`mmo_protocol::laser`]) at work on the ships nobody flies
//! (a ship flown is moved by its pilot's game).
//!
//! The server does not have the station's own voxels, only the plan: a ship inside the hangar is
//! kept within its walls, its floor and its roof, and leaves only by the mouth; and a laser of the
//! station reaches ships only from the hangar or from out past the mouth.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use mmo_protocol::laser::{self, V3};
use mmo_protocol::logic::RATE;
use mmo_protocol::nav::Frame;
use mmo_protocol::rules::{self, HANGAR_HEIGHT, HANGAR_X, HANGAR_Z, MOUTH_Z, distance};
use mmo_protocol::{ServerMessage, ShipPlace};

use super::{Galaxy, ShipRecord};

/// A voxel's side, metres.
const VOXEL: f32 = 0.25;
/// Voxels tested against what stands round a ship moved, at most.
const PROBES: usize = 600;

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

/// A beam under way: what it stands on, from where and which way, whether it pulls, its reach.
struct Beam {
    of: Option<u64>,
    frame: Frame,
    from: V3,
    way: V3,
    pulls: bool,
    reach: f32,
}

/// How far a beam goes in the station's frame before the hangar stops it: `None` when it starts
/// where the station is in the way.
fn clear(from: V3, way: V3) -> Option<f32> {
    if from[2] < MOUTH_Z {
        return Some(laser::RANGE);
    }
    if !rules::in_hangar(from) {
        return None;
    }
    let (low, high) = hangar();
    let mut reach = laser::RANGE;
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

impl Galaxy {
    /// The beams of every laser on, but those of what is landed or on its way elsewhere.
    fn beams(&self) -> Vec<Beam> {
        let now = self.time();
        let mut beams = Vec::new();
        for (&of, circuit) in &self.circuits {
            for at in circuit.firing() {
                let beam = match of {
                    None => self.station_edits.get(&at).and_then(|paint| {
                        let (way, pulls) = laser::beam(*paint)?;
                        let from =
                            [0, 1, 2].map(|i| (at[i] as f32 + 0.5) * VOXEL + way[i] * VOXEL * 0.51);
                        let shifted = from.map(|c| c - VOXEL / 2.0);
                        let reach = clear(from, way)?;
                        let stopped = laser::meets(shifted, way, reach, VOXEL, |c| {
                            self.station_edits.get(&c).is_some_and(|v| *v != 0)
                        });
                        Some(Beam {
                            of,
                            frame: Frame::Station,
                            from,
                            way,
                            pulls,
                            reach: stopped.map_or(reach, |(_, far)| far),
                        })
                    }),
                    Some(id) => self.ships.get(&id).and_then(|ship| {
                        let under_way = self.flights.get(&id).is_some_and(|f| now < f.arrives);
                        if ship.base
                            || under_way
                            || matches!(ship.place.frame, Frame::Ground { .. })
                        {
                            return None;
                        }
                        let (way, pulls) = laser::beam(*ship.voxels.get(&at)?)?;
                        let start = [0, 1, 2].map(|i| at[i] as f32 * VOXEL + way[i] * VOXEL * 0.51);
                        let own = laser::meets(start, way, laser::RANGE, VOXEL, |c| solid(ship, c));
                        let from = out_of(&ship.place, start);
                        let way = turn(ship.place.rotation, way);
                        let reach = match ship.place.frame {
                            Frame::Station => clear(from, way)?,
                            _ => laser::RANGE,
                        };
                        Some(Beam {
                            of,
                            frame: ship.place.frame,
                            from,
                            way,
                            pulls,
                            reach: own.map_or(reach, |(_, far)| far.min(reach)),
                        })
                    }),
                };
                beams.extend(beam);
            }
        }
        beams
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
                s.place.frame == beam.frame && !s.base && beam.of != Some(**id) && self.seen(**id)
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
            let hit = laser::meets(from, way, beam.reach, VOXEL, |c| solid(ship, c));
            if let Some((_, far)) = hit
                && first.is_none_or(|(_, f)| far < f)
            {
                first = Some((id, far));
            }
        }
        first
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
                **other != id && s.place.frame == place.frame && !s.base && self.seen(**other)
            })
            .map(|(other, _)| *other)
            .collect();
        others.into_iter().any(|other| {
            let room = radius + self.hull(other).map_or(0.0, |h| h.radius);
            let ship = &self.ships[&other];
            distance(ship.place.position, place.position) < room
                && probes
                    .iter()
                    .any(|p| solid(ship, cell_of(into(&ship.place, *p))))
        })
    }

    /// A tick of the lasers: the ships nobody flies moved by them, to tell everyone.
    pub fn tick_lasers(&mut self) -> Vec<ServerMessage> {
        let beams = self.beams();
        if beams.is_empty() && self.drifts.is_empty() {
            return Vec::new();
        }
        let dt = (1.0 / RATE) as f32;
        let mut wanted: BTreeMap<u64, V3> = self.drifts.keys().map(|id| (*id, [0.0; 3])).collect();
        for beam in &beams {
            let Some((id, far)) = self.met(beam) else {
                continue;
            };
            let speed = laser::wanted(beam.way, beam.pulls, far);
            let sum = wanted.entry(id).or_default();
            *sum = [0, 1, 2].map(|i| sum[i] + speed[i]);
        }
        let mut told = Vec::new();
        for (id, wanted) in wanted {
            let was = self.drifts.remove(&id).unwrap_or_default();
            let Some(before) = self.ships.get(&id).map(|s| s.place) else {
                continue;
            };
            if self.pilots.contains_key(&id) || matches!(before.frame, Frame::Ground { .. }) {
                continue;
            }
            let mut speed = laser::eased(was, wanted, dt);
            if speed.iter().all(|c| c.abs() < 0.01) {
                continue;
            }
            // Each way on its own, so that it slides along what it touches. (A ship already in
            // something is let out of it.)
            let stuck = self.in_something(id, &before);
            let mut place = before;
            for axis in 0..3 {
                if speed[axis] == 0.0 {
                    continue;
                }
                let mut there = place;
                there.position[axis] += speed[axis] * dt;
                let Some(hull) = self.hull(id) else {
                    continue;
                };
                let walls = before.frame == Frame::Station
                    && into_the_hangar(hull.placed(&place), hull.placed(&there), axis);
                if walls || !there.is_sane() || !stuck && self.in_something(id, &there) {
                    speed[axis] = 0.0;
                } else {
                    place = there;
                }
            }
            if speed != [0.0; 3] {
                self.drifts.insert(id, speed);
            }
            if place != before
                && let Some(ship) = self.ships.get_mut(&id)
            {
                ship.place = place;
                self.dirty = true;
                told.push(ServerMessage::ShipMoved { ship: id, place });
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
            galaxy.tick_logic();
            galaxy.tick_lasers();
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
