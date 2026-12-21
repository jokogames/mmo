//! The great work: one huge building the bots raise together on Proxima b, over days, a few hundred
//! voxels each time one of them comes by. A spire of eight pillars round a core, a hundred metres
//! high, tapering, floors of rings every ten metres, braces between the pillars, bands of neon, a
//! crown of light on top. It is a base like any other (a player can walk in it, build on it or take
//! it apart); the bots know it by a mark under its first voxel, and lay what it still lacks, from
//! the ground up.

use std::collections::HashSet;

use mmo_protocol::Ship;
use mmo_protocol::nav::Frame;
use mmo_protocol::starter::paint;

/// The mark under the work's first voxel, by which the bots know it.
pub const MARK: ([i32; 3], u8) = ([0, -3, 0], paint::SEAM);

/// How many voxels a bot lays each time it comes.
pub const SHARE: usize = 600;

/// Its height, in voxels (a quarter of a metre each).
const HIGH: i32 = 400;
/// The pillars' distance from the middle at the foot, voxels.
const FOOT: f32 = 64.0;
/// A floor every so many voxels.
const STOREY: i32 = 40;

/// The great work as the bots know it: its base's id and frame, and what is laid already.
pub struct Great {
    pub id: u64,
    pub frame: Frame,
    pub laid: HashSet<[i32; 3]>,
}

impl Great {
    /// The work among the bases there are, on the world of `body`: the largest that bears the
    /// mark.
    pub fn find(ships: &[Ship], body: u16) -> Option<Great> {
        ships
            .iter()
            .filter(|s| s.base)
            .filter(|s| matches!(s.place.frame, Frame::Ground { body: b, .. } if b == body))
            .filter(|s| s.voxels.contains(&MARK))
            .max_by_key(|s| s.voxels.len())
            .map(|s| Great {
                id: s.id,
                frame: s.place.frame,
                laid: s
                    .voxels
                    .iter()
                    .map(|(at, _)| *at)
                    .chain([[0, 0, 0]])
                    .collect(),
            })
    }

    /// What it lacks, from the ground up.
    pub fn missing(&self) -> Vec<([i32; 3], u8)> {
        plan()
            .into_iter()
            .filter(|(at, _)| !self.laid.contains(at))
            .collect()
    }
}

/// How far the pillars are from the middle at a height: they lean in as they rise.
fn reach(y: i32) -> f32 {
    FOOT * (1.0 - 0.6 * y as f32 / HIGH as f32)
}

/// The work's voxels, in the order they are laid: by layer, from its footings up.
pub fn plan() -> Vec<([i32; 3], u8)> {
    use paint::{CHROME, GLASS_CYAN, GUNMETAL, NEON_CYAN, NEON_MAGENTA, PANEL};
    let mut all: Vec<([i32; 3], u8)> = Vec::new();
    let mut seen = HashSet::new();
    let mut put = |at: [i32; 3], v: u8, all: &mut Vec<([i32; 3], u8)>| {
        if at != [0, 0, 0] && at != MARK.0 && seen.insert(at) {
            all.push((at, v));
        }
    };
    let corners = |y: i32| -> Vec<[f32; 2]> {
        (0..8)
            .map(|k| {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                [a.cos() * reach(y), a.sin() * reach(y)]
            })
            .collect()
    };
    for y in -12..=HIGH {
        // The core: a column of chrome, lit every storey.
        for x in -2..=2 {
            for z in -2..=2 {
                if (x == 0 && z == 0) || (x * x + z * z <= 8 && (x == 0 || z == 0 || y % 3 == 0)) {
                    let v = if y > 0 && y % STOREY == 0 {
                        NEON_CYAN
                    } else {
                        CHROME
                    };
                    put([x, y, z], v, &mut all);
                }
            }
        }
        let here = corners(y.max(0));
        // The eight pillars, three voxels thick, gunmetal with a lit seam.
        for (k, c) in here.iter().enumerate() {
            let (cx, cz) = (c[0].round() as i32, c[1].round() as i32);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let lit = dx == 0 && dz == 0 && y > 0 && y % 8 == 0 && k % 2 == 0;
                    put(
                        [cx + dx, y, cz + dz],
                        if lit { NEON_MAGENTA } else { GUNMETAL },
                        &mut all,
                    );
                }
            }
        }
        if y < 0 {
            continue;
        }
        // A floor: a ring along the octagon, two wide, with spokes to the core and a neon band.
        if y % STOREY == 0 || y % STOREY == 1 {
            for k in 0..8 {
                let (a, b) = (here[k], here[(k + 1) % 8]);
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) * 1.5) as i32 + 1;
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    let v = if y % STOREY == 1 { NEON_CYAN } else { PANEL };
                    for inward in [0.0, 1.0] {
                        let k = 1.0 - inward / reach(y).max(1.0);
                        put(
                            [(x * k).round() as i32, y, (z * k).round() as i32],
                            v,
                            &mut all,
                        );
                    }
                }
                if y % STOREY == 0 && k % 2 == 0 {
                    let spokes = reach(y) as i32;
                    for s in 3..spokes {
                        let t = s as f32 / reach(y);
                        put(
                            [(a[0] * t).round() as i32, y, (a[1] * t).round() as i32],
                            PANEL,
                            &mut all,
                        );
                    }
                }
            }
        }
        // Braces across each storey's sides, crossing.
        let up = y.rem_euclid(STOREY);
        if (2..STOREY - 1).contains(&up) && y < HIGH - STOREY / 2 {
            let t = up as f32 / STOREY as f32;
            for k in 0..8 {
                let (a, b) = (here[k], here[(k + 1) % 8]);
                for t in [t, 1.0 - t] {
                    let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    put([x.round() as i32, y, z.round() as i32], GUNMETAL, &mut all);
                }
            }
        }
        // Panes of glass on the top storey, a crown of light over it.
        if y > HIGH - STOREY && y % 4 == 2 {
            for k in 0..8 {
                let (a, b) = (here[k], here[(k + 1) % 8]);
                for s in 1..8 {
                    let t = s as f32 / 8.0;
                    let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    put(
                        [x.round() as i32, y, z.round() as i32],
                        GLASS_CYAN,
                        &mut all,
                    );
                }
            }
        }
    }
    for y in HIGH + 1..HIGH + 24 {
        let r = 4 - (y - HIGH) / 6;
        for x in -r..=r {
            for z in -r..=r {
                if x * x + z * z <= r * r {
                    put([x, y, z], NEON_CYAN, &mut all);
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
    fn the_great_work_is_huge_but_within_what_a_base_allows() {
        let plan = plan();
        assert!((40_000..190_000).contains(&plan.len()), "{}", plan.len());
        let reach = mmo_protocol::MAX_BASE_REACH;
        assert!(
            plan.iter()
                .all(|(at, _)| at.iter().all(|c| c.abs() <= reach))
        );
        assert!(plan.iter().all(|(at, _)| *at != [0, 0, 0] && *at != MARK.0));
        // From the ground up, and a hundred metres high.
        assert!(plan.windows(2).all(|w| w[0].0[1] <= w[1].0[1]));
        assert!(plan.iter().map(|(at, _)| at[1]).max().unwrap() >= HIGH);
        let unique: HashSet<_> = plan.iter().map(|(at, _)| *at).collect();
        assert_eq!(unique.len(), plan.len());
    }

    #[test]
    fn the_bots_lay_what_it_lacks() {
        let mut great = Great {
            id: 1,
            frame: Frame::Station,
            laid: HashSet::from([[0, 0, 0]]),
        };
        let all = great.missing().len();
        let first: Vec<_> = great.missing().into_iter().take(SHARE).collect();
        great.laid.extend(first.iter().map(|(at, _)| *at));
        assert_eq!(great.missing().len(), all - SHARE);
    }
}
