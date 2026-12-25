//! The great work: one huge building the bots raise together on Proxima b, over days, some thousand
//! voxels each time one of them comes by. First a spire of eight pillars round a core, a hundred
//! metres high, floors of rings every ten metres, a crown of light on top. Then, round it, a whole
//! city: three rings of streets on legs, higher and higher, joined by bridges and stairs from the
//! ground to the top one; halls along the streets; eight pylons two hundred metres high, and the
//! great wheel they hold over it all. It is a base like any other (a player can walk in it, build
//! on it or take it apart); the bots know it by a mark under its first voxel, and lay what it still
//! lacks, in order.

use std::collections::HashSet;

use mmo_protocol::Ship;
use mmo_protocol::nav::Frame;
use mmo_protocol::starter::paint;

/// The mark under the work's first voxel, by which the bots know it.
pub const MARK: ([i32; 3], u8) = ([0, -3, 0], paint::SEAM);

/// How many voxels a bot lays each time it comes.
pub const SHARE: usize = 1_500;

/// Its height, in voxels (a quarter of a metre each).
const HIGH: i32 = 400;
/// The pillars' distance from the middle at the foot, voxels.
const FOOT: f32 = 64.0;
/// A floor every so many voxels.
const STOREY: i32 = 40;

/// How many of the voxels it lacks a bot remembers: enough for all its trips. (Not what is laid:
/// that is most of a million voxels, and dozens of bots each knowing them took all the server's
/// memory.)
const AHEAD: usize = 12 * SHARE;

/// The great work as a bot knows it: its base's id and frame, and the first voxels it lacks, from
/// the ground up.
pub struct Great {
    pub id: u64,
    pub frame: Frame,
    pub lacks: Vec<([i32; 3], u8)>,
}

impl Great {
    /// The work among the bases there are, on the world of `body`: the largest that bears the
    /// mark.
    pub fn find(ships: &[Ship], body: u32) -> Option<Great> {
        ships
            .iter()
            .filter(|s| s.base)
            .filter(|s| matches!(s.place.frame, Frame::Ground { body: b, .. } if b == body))
            .filter(|s| s.voxels.contains(&MARK))
            .max_by_key(|s| s.voxels.len())
            .map(|s| Great::new(s.id, s.place.frame, s.voxels.iter().map(|(at, _)| *at)))
    }

    /// The work of which this much is laid.
    pub fn new(id: u64, frame: Frame, laid: impl Iterator<Item = [i32; 3]>) -> Great {
        let mut laid: Vec<_> = laid.collect();
        laid.sort_unstable();
        let lacks = the_plan()
            .iter()
            .filter(|(at, _)| laid.binary_search(at).is_err())
            .take(AHEAD)
            .copied()
            .collect();
        Great { id, frame, lacks }
    }

    /// A share of it to lay, `skip` voxels further than the first it lacks if there are as many;
    /// it is no longer lacking then.
    pub fn share(&mut self, skip: usize) -> Vec<([i32; 3], u8)> {
        let from = skip.min(self.lacks.len().saturating_sub(SHARE));
        let to = (from + SHARE).min(self.lacks.len());
        self.lacks.drain(from..to).collect()
    }
}

/// The plan, worked out once for all the bots.
fn the_plan() -> &'static [([i32; 3], u8)] {
    static PLAN: std::sync::OnceLock<Vec<([i32; 3], u8)>> = std::sync::OnceLock::new();
    PLAN.get_or_init(|| {
        let mut all = plan();
        all.shrink_to_fit();
        all
    })
}

/// How far the pillars are from the middle at a height: they lean in as they rise.
fn reach(y: i32) -> f32 {
    FOOT * (1.0 - 0.6 * y as f32 / HIGH as f32)
}

/// The work's voxels, in the order they are laid: the spire, then the city round it, each part from
/// the ground up.
pub fn plan() -> Vec<([i32; 3], u8)> {
    let mut all = spire();
    let mut seen: HashSet<[i32; 3]> = all.iter().map(|(at, _)| *at).collect();
    for part in city() {
        let from = all.len();
        for (at, paint) in part {
            if at != [0, 0, 0] && at != MARK.0 && seen.insert(at) {
                all.push((at, paint));
            }
        }
        all[from..].sort_by_key(|(at, _)| at[1]);
    }
    all
}

/// The rings of streets: how far their middle is from the core, how high, voxels.
const RINGS: [(f32, i32); 3] = [(120.0, 40), (220.0, 88), (330.0, 136)];
/// Half the width of a street.
const STREET: f32 = 8.0;
/// The pylons: how far from the core, how high.
const PYLONS: f32 = 400.0;
const TOP: i32 = 800;

/// The city round the spire, part by part.
fn city() -> Vec<Vec<([i32; 3], u8)>> {
    use paint::{CHROME, GLASS_CYAN, GUNMETAL, NEON_AMBER, NEON_CYAN, NEON_MAGENTA, PANEL, STEEL};
    use std::f32::consts::TAU;
    let mut parts = Vec::new();
    let at = |a: f32, r: f32, y: i32| {
        [
            (a.cos() * r).round() as i32,
            y,
            (a.sin() * r).round() as i32,
        ]
    };
    for (n, (radius, high)) in RINGS.into_iter().enumerate() {
        // Its legs, deep in the ground, for it is seldom flat.
        let mut part = Vec::new();
        let legs = 8 * (n + 2);
        for k in 0..legs {
            let a = (k as f32 + 0.5) / legs as f32 * TAU;
            for side in [-6.0, 6.0] {
                for y in -100..high {
                    let [x, _, z] = at(a, radius + side, y);
                    for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let lit = y > 0 && y % 16 == 0;
                        part.push(([x + dx, y, z + dz], if lit { NEON_CYAN } else { GUNMETAL }));
                    }
                }
            }
        }
        // The street, its parapets, its halls: rooms open on it, under a roof, one in three.
        let reach = (radius + STREET) as i32 + 1;
        for x in -reach..=reach {
            for z in -reach..=reach {
                let d = (x as f32).hypot(z as f32);
                let off = d - radius;
                if off.abs() > STREET {
                    continue;
                }
                let turn = ((z as f32).atan2(x as f32) / TAU).rem_euclid(1.0) * legs as f32;
                let edge = off.abs() > STREET - 1.0;
                let line = (off.abs() - 5.0).abs() < 0.5;
                part.push(([x, high, z], if line { NEON_CYAN } else { PANEL }));
                if edge {
                    part.push(([x, high - 1, z], STEEL));
                }
                // (Open where the bridges and the stairs come: at each eighth of a turn.)
                let eighth = (turn / legs as f32 * 8.0 + 0.5).rem_euclid(1.0) - 0.5;
                let open = eighth.abs() / 8.0 * TAU * d < 7.0;
                if edge && !open {
                    for y in 1..=3 {
                        part.push(([x, high + y, z], if y == 3 { CHROME } else { GLASS_CYAN }));
                    }
                }
                let hall = turn as i32 % 3 == 1 && !open;
                if hall {
                    let end = turn.fract() < 0.03 || turn.fract() > 0.97;
                    part.push((
                        [x, high + 14, z],
                        if edge { NEON_MAGENTA } else { GUNMETAL },
                    ));
                    if edge {
                        for y in 4..14 {
                            let post = turn.fract() * 10.0 % 1.0 < 0.15;
                            part.push(([x, high + y, z], if post { CHROME } else { GLASS_CYAN }));
                        }
                    } else if end && off.abs() > 3.0 {
                        for y in 1..14 {
                            part.push(([x, high + y, z], PANEL));
                        }
                    }
                }
            }
        }
        parts.push(part);
        // The stairs up to it, from the ring before (the first: from the ground), at every other
        // eighth; and bridges between the rings, level with the inner one, at the others.
        let mut part = Vec::new();
        let (inner, low) = if n == 0 {
            (radius + STREET, -40)
        } else {
            RINGS[n - 1]
        };
        for k in 0..8 {
            let a = k as f32 / 8.0 * TAU;
            let (from, to) = if n == 0 {
                // From outside the first ring, inward.
                (
                    radius + STREET + (high - low) as f32 * 1.5,
                    radius + STREET - 1.0,
                )
            } else {
                (inner + STREET - 1.0, radius - STREET + 1.0)
            };
            if n == 0 && k % 2 == 1 {
                continue;
            }
            let length = (to - from).abs();
            for step in 0..=(length * 1.5) as i32 {
                let t = (step as f32 / (length * 1.5)).min(1.0);
                let r = from + (to - from) * t;
                let y = low + ((high - low) as f32 * t).round() as i32;
                for half in -8..=8 {
                    let across = half as f32 * 0.5;
                    let (s, c) = a.sin_cos();
                    let (x, z) = (c * r - s * across, s * r + c * across);
                    let side = half == -8 || half == 8;
                    let (x, z) = (x.round() as i32, z.round() as i32);
                    part.push(([x, y, z], if side { NEON_AMBER } else { STEEL }));
                }
            }
        }
        parts.push(part);
    }
    // The pylons: four posts leaning in, crossed braces, a light every so often.
    let mut part = Vec::new();
    let lean = |y: i32| 1.0 - 0.45 * (y.max(0) as f32 / TOP as f32).powi(2);
    for k in 0..8 {
        let a = (k as f32 + 0.5) / 8.0 * TAU;
        for y in -120..=TOP {
            let [x, _, z] = at(a, PYLONS * lean(y), y);
            let half = 14 - 9 * y.max(0) / TOP;
            for (sx, sz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let lit = y > 0 && y % 40 < 2;
                    let paint = if lit { NEON_MAGENTA } else { GUNMETAL };
                    part.push(([x + sx * half + dx, y, z + sz * half + dz], paint));
                }
            }
            let up = y.rem_euclid(28);
            let along = -half + 2 * half * up / 28;
            for side in [-half, half] {
                for along in [along, -along] {
                    part.push(([x + along, y, z + side], CHROME));
                    part.push(([x + side, y, z + along], CHROME));
                }
            }
        }
    }
    parts.push(part);
    // The wheel they hold: two rims, a floor of glass between, spokes to a hub of light.
    let mut part = Vec::new();
    let rim = PYLONS * lean(TOP);
    let reach = rim as i32 + 16;
    for x in -reach..=reach {
        for z in -reach..=reach {
            let d = (x as f32).hypot(z as f32);
            let off = d - rim;
            let a = (z as f32).atan2(x as f32) / TAU * 8.0 + 0.5;
            let beside = ((a.rem_euclid(1.0) - 0.5) / 8.0 * TAU * d).abs();
            if off.abs() < 15.0 {
                part.push((
                    [x, TOP, z],
                    if off.abs() > 13.0 {
                        NEON_CYAN
                    } else if off.abs() > 11.0 {
                        PANEL
                    } else {
                        GLASS_CYAN
                    },
                ));
                if off.abs() > 14.0 {
                    for y in 1..=4 {
                        part.push(([x, TOP + y, z], if y == 4 { CHROME } else { GLASS_CYAN }));
                    }
                }
            } else if d < rim && (beside < 3.0 || d < 26.0) {
                part.push(([x, TOP, z], if d < 26.0 { NEON_AMBER } else { STEEL }));
            }
        }
    }
    parts.push(part);
    parts
}

/// The spire's voxels, by layer, from its footings up.
fn spire() -> Vec<([i32; 3], u8)> {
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

    /// To look at it finished: `WORK=<a save> cargo test -p mmo-bots finish -- --ignored` lays
    /// all that the great work of this save lacks.
    #[test]
    #[ignore]
    fn finish_the_work_of_a_save() {
        let file = std::env::var("WORK").unwrap();
        let mut save: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mark = serde_json::json!([MARK.0, MARK.1]);
        let mut found = 0;
        let ships = match &mut save["ships"] {
            serde_json::Value::Array(all) => all.iter_mut().collect::<Vec<_>>(),
            serde_json::Value::Object(all) => all.values_mut().collect(),
            _ => panic!("no ships"),
        };
        for ship in ships {
            let Some(voxels) = ship["voxels"].as_array() else {
                println!("packed already: {}", ship["place"]["frame"]);
                continue;
            };
            if voxels.contains(&mark) {
                println!("{} voxels at {}", voxels.len(), ship["place"]);
                ship["voxels"] = serde_json::to_value(plan()).unwrap();
                found += 1;
            }
        }
        assert!(found > 0);
        std::fs::write(&file, save.to_string()).unwrap();
    }

    #[test]
    fn the_great_work_is_huge_but_within_what_a_base_allows() {
        let plan = plan();
        println!("{} voxels", plan.len());
        assert!((200_000..900_000).contains(&plan.len()), "{}", plan.len());
        let reach = mmo_protocol::MAX_BASE_REACH;
        assert!(
            plan.iter()
                .all(|(at, _)| at.iter().all(|c| c.abs() <= reach))
        );
        assert!(plan.iter().all(|(at, _)| *at != [0, 0, 0] && *at != MARK.0));
        // The spire first, as it always was, for what is laid already to be of it; and two hundred
        // metres high, all told.
        let spire = spire();
        assert_eq!(plan[..spire.len()], spire);
        assert!(plan.iter().map(|(at, _)| at[1]).max().unwrap() >= TOP);
        let unique: HashSet<_> = plan.iter().map(|(at, _)| *at).collect();
        assert_eq!(unique.len(), plan.len());
    }

    #[test]
    fn the_bots_lay_what_it_lacks() {
        let plan = plan();
        let mut great = Great::new(1, Frame::Station, [[0, 0, 0]].into_iter());
        assert_eq!(great.share(0), plan[..SHARE]);
        // Then what comes next, whoever laid the first ones.
        assert_eq!(great.share(SHARE), plan[2 * SHARE..3 * SHARE]);
        let laid = plan[..plan.len() - 10].iter().map(|(at, _)| *at);
        let mut great = Great::new(1, Frame::Station, laid);
        assert_eq!(great.share(2 * SHARE), plan[plan.len() - 10..]);
        assert!(great.share(0).is_empty());
    }

    #[test]
    fn a_bot_remembers_little_of_it() {
        let great = Great::new(1, Frame::Station, [[0, 0, 0]].into_iter());
        assert!(great.lacks.capacity() * size_of::<([i32; 3], u8)>() < 1_000_000);
    }
}
