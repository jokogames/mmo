//! Special's platform ([`mmo_protocol::platform`]) among the ships of the galaxy: a base in its
//! own beacon's frame, and the small ships that go with it.

use std::collections::{BTreeMap, BTreeSet};

use mmo_protocol::logic::{Cell, Circuit};
use mmo_protocol::nav::Frame;
use mmo_protocol::{BASE_FOOT, Place, SPECIAL, ServerMessage, ShipPlace, platform};

use super::{Galaxy, ShipRecord};

fn there(position: [f32; 3]) -> ShipPlace {
    ShipPlace {
        position,
        rotation: [0.0, 0.0, 0.0, 1.0],
        frame: Frame::platform(),
    }
}

fn record(name: &str, place: ShipPlace, voxels: BTreeMap<Cell, u8>, base: bool) -> ShipRecord {
    ShipRecord {
        name: name.to_string(),
        owner: SPECIAL.to_string(),
        place,
        voxels,
        starter: false,
        design: None,
        fresh: false,
        hold: 0.0,
        base,
    }
}

impl Galaxy {
    fn add(&mut self, record: ShipRecord, links: &[(Cell, Cell)]) -> u64 {
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        let mut circuit = Circuit::new(
            record.voxels.iter().map(|(at, v)| (*at, *v)),
            links.iter().copied(),
            [],
        );
        circuit.settle();
        if !circuit.is_empty() {
            self.circuits.insert(Some(id), circuit);
        }
        self.ships.insert(id, record);
        self.dirty = true;
        id
    }

    /// The platform there, and its ships: built the first time, or when its plan has changed.
    pub(super) fn ready_platform(&mut self, plan: u32) {
        let old: Vec<u64> = self
            .ships
            .iter()
            .filter(|(id, s)| plan != platform::PLAN && (self.is_platform(**id) || is_toy(s)))
            .map(|(id, _)| *id)
            .collect();
        for id in old {
            self.ships.remove(&id);
            self.circuits.remove(&Some(id));
        }
        if !self.ships.keys().any(|id| self.is_platform(*id)) {
            let (voxels, links) = platform::plan();
            let place = there([0.0, BASE_FOOT, 0.0]);
            self.add(
                record("Plateforme de Special", place, voxels.clone(), true),
                links,
            );
            self.ready_toys();
        }
    }

    pub(super) fn is_platform(&self, id: u64) -> bool {
        self.ships
            .get(&id)
            .is_some_and(|s| s.base && s.place.frame == Frame::platform())
    }

    /// Its small ships where they start, those taken apart built again: what they are now, to tell
    /// everyone.
    fn ready_toys(&mut self) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        for toy in platform::toys() {
            let id = self
                .ships
                .iter()
                .find(|(_, s)| is_toy(s) && s.name == toy.name)
                .map(|(id, _)| *id);
            let place = there(toy.position);
            let Some(id) = id else {
                let voxels = toy.voxels.into_iter().collect();
                let id = self.add(record(toy.name, place, voxels, false), &toy.links);
                told.extend(self.ship(id).map(|ship| ServerMessage::ShipAdded {
                    ship: Box::new(ship),
                }));
                continue;
            };
            if self.pilots.contains_key(&id) {
                continue;
            }
            self.drifts.remove(&id);
            self.spins.remove(&id);
            if let Some(ship) = self.ships.get_mut(&id) {
                ship.place = place;
            }
            told.push(ServerMessage::ShipMoved { ship: id, place });
        }
        self.dirty = true;
        told
    }

    /// Special comes: on the platform, whatever they did before, their ship beside them, its small
    /// ships at their places if nobody else is there to play with them. These, to tell everyone.
    pub(super) fn special_comes(&mut self, starter: Option<u64>) -> Vec<ServerMessage> {
        if let Some(record) = self.players.get_mut(SPECIAL) {
            record.place = Some(Place {
                position: platform::ARRIVAL,
                heading: platform::HEADING,
                frame: Frame::platform(),
            });
            record.helm = None;
        }
        if let Some(id) = starter {
            self.homes.remove(&id);
            self.flights.remove(&id);
            self.drifts.remove(&id);
            if let Some(ship) = self.ships.get_mut(&id) {
                ship.place = there(platform::DOCK);
            }
        }
        if self.on_the_platform() {
            Vec::new()
        } else {
            self.ready_toys()
        }
    }

    /// Whether anyone is there, on foot or flying: its circuits rest otherwise.
    pub(super) fn on_the_platform(&self) -> bool {
        let at = Frame::platform();
        let flown = |id: &u64| self.ships.get(id).is_some_and(|s| s.place.frame == at);
        self.pilots.keys().any(flown)
            || self
                .present
                .values()
                .any(|p| p.frame == at && !self.pilots.values().any(|name| *name == p.name))
    }

    /// The grids that rest now: those there, while nobody is to see them.
    pub(super) fn resting(&self) -> BTreeSet<Option<u64>> {
        if self.on_the_platform() {
            return BTreeSet::new();
        }
        self.ships
            .iter()
            .filter(|(_, s)| s.place.frame == Frame::platform())
            .map(|(id, _)| Some(*id))
            .collect()
    }
}

fn is_toy(ship: &ShipRecord) -> bool {
    ship.owner == SPECIAL && platform::TOYS.contains(&ship.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::VoxelEdit;
    use mmo_protocol::logic::{Kind, RATE};
    use mmo_protocol::platform::EXPERIMENTS;

    fn galaxy(name: &str) -> (std::path::PathBuf, Galaxy) {
        let dir = std::env::temp_dir().join(format!("mmo-platform-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        (dir, galaxy)
    }

    fn run(galaxy: &mut Galaxy, seconds: usize) {
        for _ in 0..seconds * RATE as usize {
            galaxy.tick_senses();
            galaxy.tick_logic();
            galaxy.tick_moves();
        }
    }

    fn the_platform(galaxy: &Galaxy) -> u64 {
        let found: Vec<u64> = (galaxy.ships.keys())
            .filter(|id| galaxy.is_platform(**id))
            .copied()
            .collect();
        assert_eq!(found.len(), 1);
        found[0]
    }

    fn toy(galaxy: &Galaxy, name: &str) -> ShipPlace {
        galaxy
            .ships
            .values()
            .find(|s| s.name == name)
            .unwrap()
            .place
    }

    #[test]
    fn special_always_comes_to_the_platform_their_ship_beside() {
        let (dir, mut galaxy) = galaxy("comes");
        let (welcome, out, _) = galaxy.arrive(SPECIAL, false);
        let place = welcome.place.unwrap();
        assert_eq!(
            (place.position, place.frame),
            (platform::ARRIVAL, Frame::platform())
        );
        assert_eq!(out.unwrap().place, there(platform::DOCK));
        let sent = welcome.ships.iter().find(|s| s.platform).unwrap();
        assert!(sent.voxels.is_empty() && sent.links.is_empty());
        let (presence, _) = galaxy.come_aboard(SPECIAL, false);
        // They fly off, and are back there the next time.
        let ship = galaxy.players[SPECIAL].starter.unwrap();
        galaxy.present.get_mut(&presence).unwrap().from = platform::DOCK;
        assert_eq!(galaxy.pilot(presence, SPECIAL, Some(ship)).len(), 1);
        assert!(galaxy.may_leave_controls(SPECIAL));
        galaxy.let_go(presence, SPECIAL);
        galaxy.leave(presence);
        // What they built there is kept.
        let id = the_platform(&galaxy);
        let edit = |at, voxel| VoxelEdit {
            at,
            voxel,
            ship: Some(id),
        };
        galaxy.edit_ship(edit([0, 0, 0], 1));
        galaxy.edit_ship(edit([0, -1, 0], 0));
        galaxy.save().unwrap();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(the_platform(&galaxy), id);
        let (welcome, _, _) = galaxy.arrive(SPECIAL, false);
        assert_eq!(welcome.place.unwrap().position, platform::ARRIVAL);
        let sent = welcome.ships.iter().find(|s| s.platform).unwrap();
        assert_eq!(sent.voxels, vec![([0, -1, 0], 0), ([0, 0, 0], 1)]);
        assert!(sent.links.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn its_experiments_move_things_while_someone_is_there() {
        let (dir, mut galaxy) = galaxy("moves");
        galaxy.arrive(SPECIAL, false);
        let id = the_platform(&galaxy);
        let start = toy(&galaxy, "Palet");
        run(&mut galaxy, 2);
        assert_eq!(toy(&galaxy, "Palet"), start, "nobody there: it rests");
        let (presence, _) = galaxy.come_aboard(SPECIAL, false);
        let mut seen = (f32::MAX, f32::MIN);
        let (mut turned, mut beacons) = (false, (false, false));
        for second in 0..45 {
            run(&mut galaxy, 1);
            if second >= 8 {
                let x = toy(&galaxy, "Palet").position[0];
                seen = (seen.0.min(x), seen.1.max(x));
            }
            turned |= toy(&galaxy, "Toupie").rotation[1].abs() > 0.9;
            let shuttle = toy(&galaxy, "Navette à balises").position[0];
            beacons = (beacons.0 || shuttle < -9.0, beacons.1 || shuttle > 9.0);
        }
        let middle = EXPERIMENTS[8].at[0] as f32 * 0.25;
        assert!(seen.0 < middle - 3.0 && seen.1 > middle + 3.0, "{seen:?}");
        assert!(turned && beacons == (true, true), "{turned} {beacons:?}");
        // The crate was drawn down, and goes up when asked.
        let low = toy(&galaxy, "Caisse").position[1];
        let [x, z] = EXPERIMENTS[7].at;
        assert!(galaxy.press(presence, Some(id), [x, 4, z + 12]));
        run(&mut galaxy, 5);
        let high = toy(&galaxy, "Caisse").position[1];
        assert!(low < 4.0 && high > 4.5, "{low} {high}");
        // The door sees who comes.
        let [x, z] = EXPERIMENTS[4].at;
        let door = [x, 4, z];
        let open = |g: &Galaxy| g.circuits[&Some(id)].is_on(door);
        assert!(!open(&galaxy));
        for (step, wanted) in [(1.5, true), (0.0, true), (-1.5, true), (-9.0, false)] {
            let here = galaxy.present.get_mut(&presence).unwrap();
            here.from = [x as f32 * 0.25, 0.0, z as f32 * 0.25 + step];
            run(&mut galaxy, 1);
            assert_eq!(open(&galaxy), wanted, "{step}");
        }
        assert!(galaxy.circuits[&Some(id)].has(|k| k == Kind::Beacon));
        std::fs::remove_dir_all(&dir).ok();
    }
}
