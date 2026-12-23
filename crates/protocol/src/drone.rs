//! The mining drone: a small ship that works by itself, and nothing but blocks anyone can place
//! and link. Turned on (its activator, on its roof), it leaves the hangar, goes to the great
//! asteroid, fills its hold, comes back down before the hangar's entrance, waits there a moment,
//! empties its hold into its owner's account and goes again. Turned off, it comes home and stays.
//!
//! Its program, readable under its glass:
//!
//! - *work* = the activator AND NOT hold full; *home* = NOT work;
//! - *work* asks the six seekers of the asteroid, *home* the six of the hangar; each seeker is
//!   linked to the thruster that pushes its way;
//! - *there* = NOT any of the asteroid's seekers; *work* AND *there*: the drill;
//! - *landed* = NOT (work, or any of the hangar's seekers); three delays after it: the unloader.

use crate::logic::{Cell, Kind, WAYS};
use crate::starter::paint;

/// How high over the floor its core is, standing on it.
pub const HEIGHT: f32 = 0.9;

/// Where its activator is.
pub const SWITCH: Cell = [0, 2, 3];

type Voxels = Vec<(Cell, u8)>;
type Links = Vec<(Cell, Cell)>;

/// The drone's voxels (its core aside) and its links.
pub fn miner() -> (Voxels, Links) {
    let mut voxels = std::collections::BTreeMap::new();
    // A deck, walls round it, a roof of glass over the circuits.
    for z in -5i32..=5 {
        for x in -3i32..=3 {
            if x.abs() == 3 && z.abs() == 5 {
                continue;
            }
            let rim = x.abs() == 3 || z.abs() == 5;
            voxels.insert([x, -1, z], paint::GUNMETAL);
            if rim {
                let corner = x.abs() + z.abs() >= 7;
                let wall = match (x.abs(), z) {
                    _ if corner => paint::CHROME,
                    (3, -3..=3) => paint::NEON_CYAN,
                    _ => paint::PANEL,
                };
                voxels.insert([x, 0, z], wall);
                voxels.insert([x, 1, z], paint::PANEL);
            } else {
                voxels.insert([x, 1, z], paint::GLASS_CYAN);
            }
        }
    }
    // The roof's spine, where the activator stands.
    for z in 2..=4 {
        voxels.insert([0, 1, z], paint::PANEL);
    }
    // Four skids, and lights.
    for (x, z) in [(-3, -4), (3, -4), (-3, 4), (3, 4)] {
        voxels.insert([x, -2, z], paint::GUNMETAL);
        voxels.insert([x, -3, z], paint::CHROME);
    }
    voxels.insert([-3, 2, 4], paint::RED_LIGHT);
    voxels.insert([3, 2, 4], paint::RED_LIGHT);

    // What acts, outside. A thruster looks away from the way it pushes.
    let back = |way: Cell| way.map(|c| -c);
    let thruster = |way: Cell| match way {
        [-1, 0, 0] => [4, 0, 0],
        [1, 0, 0] => [-4, 0, 0],
        [0, -1, 0] => [0, 2, 0],
        [0, 1, 0] => [0, -2, 0],
        [0, 0, -1] => [0, 0, 6],
        _ => [0, 0, -6],
    };
    for way in WAYS {
        voxels.insert(thruster(way), Kind::Thruster.facing(back(way)));
    }
    let drill = [0, -1, -6];
    voxels.insert(drill, Kind::Drill.facing([0, 0, -1]));
    voxels.insert(SWITCH, Kind::Activator.paint());

    // What thinks, on the deck: the asteroid's seekers on the left, the hangar's on the right.
    let mut put = |at: Cell, paint: u8| {
        voxels.insert(at, paint);
        at
    };
    let rows = [-4, -3, -2, 2, 3, 4];
    let rock: Vec<Cell> = (0..6)
        .map(|i| put([-2, 0, rows[i]], Kind::SeekRock.facing(WAYS[i])))
        .collect();
    let hangar: Vec<Cell> = (0..6)
        .map(|i| put([2, 0, rows[i]], Kind::SeekHome.facing(WAYS[i])))
        .collect();
    let full = put([0, 0, 4], Kind::Full.paint());
    let room = put([0, 0, 2], Kind::Not.paint());
    let work = put([-1, 0, 0], Kind::And.paint());
    let home = put([1, 0, 0], Kind::Not.paint());
    let there = put([-1, 0, -3], Kind::Not.paint());
    let mining = put([0, 0, -4], Kind::And.paint());
    let landed = put([1, 0, -4], Kind::Not.paint());
    let waits = [-3, -2, -1].map(|z| put([1, 0, z], Kind::Delay.paint()));
    let unload = put([0, 0, -2], Kind::Unload.paint());

    let mut links = vec![
        (full, room),
        (room, work),
        (SWITCH, work),
        (work, home),
        (work, mining),
        (there, mining),
        (mining, drill),
        (work, landed),
        (landed, waits[0]),
        (waits[0], waits[1]),
        (waits[1], waits[2]),
        (waits[2], unload),
    ];
    for i in 0..6 {
        let engine = thruster(WAYS[i]);
        links.extend([
            (work, rock[i]),
            (rock[i], engine),
            (rock[i], there),
            (home, hangar[i]),
            (hangar[i], engine),
            (hangar[i], landed),
        ]);
    }
    (voxels.into_iter().collect(), links)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Circuit, LAST};

    #[test]
    fn it_is_made_of_blocks_and_links_that_hold() {
        let (voxels, links) = miner();
        assert!(voxels.iter().all(|(at, v)| *at != [0; 3] && *v <= LAST));
        let circuit = Circuit::new(voxels.iter().copied(), links.iter().copied(), []);
        assert_eq!(
            circuit.links().len(),
            links.len(),
            "none refused, none twice"
        );
        // It stands on its skids, all in one piece.
        let lowest = voxels.iter().map(|(at, _)| at[1]).min().unwrap();
        assert!((HEIGHT + lowest as f32 * 0.25 - 0.125).abs() < 0.1);
        let mut left: std::collections::BTreeSet<Cell> =
            voxels.iter().map(|(at, _)| *at).chain([[0; 3]]).collect();
        let mut next = vec![[0; 3]];
        left.remove(&[0; 3]);
        while let Some(at) = next.pop() {
            for way in WAYS {
                let there = [0, 1, 2].map(|i| at[i] + way[i]);
                if left.remove(&there) {
                    next.push(there);
                }
            }
        }
        assert!(left.is_empty(), "loose: {left:?}");
    }
}
