//! The research station round Special's platform ([`crate::platform`]), a hundred metres to each
//! side of it, in a style of its own: white shells, ribs and lattices, teal glass, lines of amber,
//! as the bases of the poles were. Three modules one walks to through ribbed tubes: the biosphere
//! under its glass dome (west), the laboratories on two floors under the great dish (east), the
//! observatory and its telescope turned to the planet (north); solar wings on their trusses.
//!
//! It is part of the platform's plan: what was changed of the platform is kept.

use crate::logic::Cell;
use crate::starter::paint::*;

/// A module: its middle and its radius, voxels; its name and what it is for, English then French.
pub struct Module {
    pub at: [i32; 2],
    pub radius: i32,
    pub name: [&'static str; 2],
    pub words: [&'static str; 2],
}

pub const MODULES: [Module; 3] = [
    Module {
        at: [-232, 0],
        radius: 64,
        name: ["Biosphere", "Biosphère"],
        words: [
            "Plants of the Earth under a sun of their own: what would we take along, if we had to leave?",
            "Des plantes de la Terre sous leur propre soleil : qu'emporterait-on s'il fallait partir ?",
        ],
    },
    Module {
        at: [228, 0],
        radius: 60,
        name: ["Laboratories", "Laboratoires"],
        words: [
            "Two floors of cultures and instruments under the great dish, which listens to the seven planets.",
            "Deux étages de cultures et d'instruments sous la grande parabole, qui écoute les sept planètes.",
        ],
    },
    Module {
        at: [0, -236],
        radius: 56,
        name: ["Observatory", "Observatoire"],
        words: [
            "The telescope never leaves TRAPPIST-1 e: its clouds, its seas, its night side.",
            "Le télescope ne quitte pas TRAPPIST-1 e : ses nuages, ses mers, sa face de nuit.",
        ],
    },
];

/// The edge of the platform's deck, and half the width of the tubes' floor.
const EDGE: i32 = 129;
const TUBE: i32 = 9;
/// How high the laboratories' second floor is.
const UPSTAIRS: i32 = 16;

/// The module one is in, at a place of the platform (metres).
pub fn module_at(x: f32, z: f32) -> Option<&'static Module> {
    MODULES.iter().find(|m| {
        (x - m.at[0] as f32 * 0.25).hypot(z - m.at[1] as f32 * 0.25) < m.radius as f32 * 0.25
    })
}

fn hypot(a: i32, b: i32) -> f32 {
    (a as f32).hypot(b as f32)
}

/// Every voxel of it, given to `put`; what comes later goes over what came before.
pub fn build(put: &mut impl FnMut(Cell, u8)) {
    let [west, east, north] = MODULES.map(|m| m.at);
    let [wide, round, high] = MODULES.map(|m| m.radius);
    tube(put, EDGE, -west[0] - wide + 2, |k, a| [-k, a]);
    tube(put, EDGE, east[0] - round + 2, |k, a| [k, a]);
    tube(put, EDGE, -north[1] - high + 2, |k, a| [a, -k]);
    biosphere(put, west, wide);
    laboratories(put, east, round);
    observatory(put, north, high);
    // The solar wings, on trusses out of the biosphere and the laboratories.
    for side in [-1, 1] {
        let from = if side < 0 {
            -west[0] + wide
        } else {
            east[0] + round
        };
        for k in from - 1..=470 {
            for (y, z) in [(3, -2), (3, 2), (7, 0)] {
                put([side * k, y, z], CHROME);
            }
            let z = (k % 8 - 4).abs() - 2;
            put([side * k, 3, z], STEEL);
            put(
                [side * k, 7 - (z.abs() * 2).min(4), z.signum() * z.abs()],
                STEEL,
            );
        }
        for (x0, x1) in [(from + 14, from + 74), (from + 84, 466)] {
            for x in x0..=x1 {
                for z in 8..=104 {
                    let frame = x == x0 || x == x1 || z == 8 || z == 104 || z % 24 == 8;
                    let line = (x - x0) % 12 == 0;
                    let paint = if frame {
                        WHITE
                    } else if line {
                        CHROME
                    } else {
                        DEEP_BLUE
                    };
                    for z in [z, -z] {
                        put([side * x, 5, z], paint);
                    }
                }
            }
            // The boom that holds the wings.
            let middle = (x0 + x1) / 2;
            for z in -104..=104 {
                put([side * middle, 4, z], CHROME);
            }
            for z in [-105, 105] {
                put([side * middle, 5, z], NEON_AMBER);
            }
        }
    }
}

/// A ribbed tube to walk through, `from` and `to` along it.
fn tube(put: &mut impl FnMut(Cell, u8), from: i32, to: i32, place: impl Fn(i32, i32) -> [i32; 2]) {
    for k in from..=to {
        let rib = (k - from) % 8 == 0;
        for a in -13i32..=13 {
            let [x, z] = place(k, a);
            if a.abs() <= TUBE {
                put(
                    [x, -1, z],
                    match a.abs() {
                        TUBE => WHITE,
                        8 => NEON_AMBER,
                        _ if rib => PALE,
                        _ => WHITE,
                    },
                );
                put([x, -2, z], DARK_STEEL);
            }
            for y in 0..=13 {
                let r = hypot(a, y);
                if (11.5..12.5).contains(&r) {
                    let glass = !rib && (3..=9).contains(&y);
                    put([x, y, z], if glass { GLASS_TEAL } else { WHITE });
                } else if rib && (12.5..13.5).contains(&r) {
                    put([x, y, z], PALE);
                }
            }
        }
    }
}

/// Whether a voxel of a module's wall is in the way of the tube that leads to it, `toward` its
/// middle (as a unit step from the module).
fn doorway([dx, dz]: [i32; 2], y: i32, toward: [i32; 2]) -> bool {
    let along = dx * toward[0] + dz * toward[1];
    let across = dx * toward[1] - dz * toward[0];
    along > 0 && y >= 0 && hypot(across, y) < 11.5
}

/// A round floor, its edge lit.
fn disc(
    put: &mut impl FnMut(Cell, u8),
    at: [i32; 2],
    r: i32,
    y: i32,
    paint: impl Fn(f32, i32, i32) -> u8,
) {
    for x in -r..=r {
        for z in -r..=r {
            let d = hypot(x, z);
            if d <= r as f32 {
                put([at[0] + x, y, at[1] + z], paint(d, x, z));
                put([at[0] + x, y - 1, at[1] + z], DARK_STEEL);
            }
        }
    }
}

/// Half a sphere, a voxel thick, but where the tube comes in.
fn dome(
    put: &mut impl FnMut(Cell, u8),
    at: [i32; 2],
    r: i32,
    toward: [i32; 2],
    paint: impl Fn([i32; 3], f32) -> Option<u8>,
) {
    for x in -r..=r {
        for z in -r..=r {
            for y in 0..=r {
                let d = hypot(x, z).hypot(y as f32);
                if (r as f32 - 1.0..r as f32).contains(&d)
                    && !doorway([x, z], y, toward)
                    && let Some(paint) = paint([x, y, z], (z as f32).atan2(x as f32))
                {
                    put([at[0] + x, y, at[1] + z], paint);
                }
            }
        }
    }
}

fn biosphere(put: &mut impl FnMut(Cell, u8), at: [i32; 2], r: i32) {
    use std::f32::consts::TAU;
    let paths = |x: i32, z: i32| x.abs() < 5 || z.abs() < 5;
    disc(put, at, r, -1, |d, x, z| {
        if d > r as f32 - 2.0 {
            NEON_AMBER
        } else if paths(x, z) || d > r as f32 - 9.0 || (30.0..36.0).contains(&d) {
            WHITE
        } else {
            SOIL
        }
    });
    // Panes in a lattice: meridians and spirals crossing.
    dome(put, at, r, [1, 0], |[_, y, _], turn| {
        let turn = turn / TAU * 24.0;
        let up = y as f32 / r as f32 * 6.0;
        let bar = |v: f32| v.rem_euclid(1.0) < 0.1;
        Some(if y < 2 || bar(turn + up) || bar(turn - up) {
            WHITE
        } else {
            GLASS_TEAL
        })
    });
    // Plants everywhere there is soil: grass, bushes, trees; a pond in one quarter.
    for x in -r..=r {
        for z in -r..=r {
            let d = hypot(x, z);
            if paths(x, z) || d > r as f32 - 10.0 || (29.0..37.0).contains(&d) {
                continue;
            }
            let pond = hypot(x - 33, z - 33);
            if pond < 9.0 {
                let water = if pond > 7.5 { PALE } else { GLASS_TEAL };
                put([at[0] + x, -1, at[1] + z], water);
                put([at[0] + x, -2, at[1] + z], DEEP_BLUE);
                continue;
            }
            let h = (x * 7919 + z * 104_729 + x * z * 31).rem_euclid(97);
            if h < 40 {
                put(
                    [at[0] + x, 0, at[1] + z],
                    if h % 2 == 0 { LEAF } else { LEAF2 },
                );
            }
            if h < 7 {
                put(
                    [at[0] + x, 1, at[1] + z],
                    if h == 3 { NEON_MAGENTA } else { LEAF },
                );
            }
        }
    }
    for (k, (tx, tz)) in [
        (18, 18),
        (-20, 16),
        (17, -19),
        (-18, -18),
        (44, 17),
        (-42, 22),
        (18, -44),
        (-20, -44),
        (-44, -20),
        (-22, 44),
        (43, -22),
        (14, 46),
    ]
    .into_iter()
    .enumerate()
    {
        if hypot(tx - 33, tz - 33) < 16.0 {
            continue;
        }
        let trunk = 12 + (k as i32 * 5) % 9;
        for y in 0..trunk {
            put([at[0] + tx, y, at[1] + tz], BARK);
            put([at[0] + tx + 1, y, at[1] + tz], BARK);
        }
        let crown = 5 + k as i32 % 3;
        for x in -crown..=crown {
            for y in -crown..=crown {
                for z in -crown..=crown {
                    let d = hypot(x, z).hypot(y as f32 * 1.2);
                    if d < crown as f32 && (d > crown as f32 - 1.6) && (x + y * 3 + z * 5) % 7 != 0
                    {
                        let leaf = if (x + z) % 3 == 0 { LEAF2 } else { LEAF };
                        put([at[0] + tx + x, trunk + y, at[1] + tz + z], leaf);
                    }
                }
            }
        }
    }
    // A sun of its own, hung from the top.
    for y in r - 14..r {
        put([at[0], y, at[1]], CHROME);
    }
    for x in -4..=4 {
        for y in -4i32..=4 {
            for z in -4..=4 {
                if hypot(x, z).hypot(y as f32) < 4.5 {
                    put([at[0] + x, r - 18 + y, at[1] + z], LIGHT);
                }
            }
        }
    }
}

fn laboratories(put: &mut impl FnMut(Cell, u8), at: [i32; 2], r: i32) {
    let inner = r as f32;
    let tiles = |d: f32, x: i32, z: i32| {
        if d > inner - 2.0 {
            NEON_AMBER
        } else if x.rem_euclid(12) == 0 || z.rem_euclid(12) == 0 {
            PALE
        } else {
            WHITE
        }
    };
    disc(put, at, r, -1, tiles);
    // Upstairs: a gallery round a well, reached by a flight of steps.
    let stairs = |x: i32, z: i32| (-22..=22).contains(&x) && (34..=42).contains(&z);
    for x in -r..=r {
        for z in -r..=r {
            let d = hypot(x, z);
            if d < inner - 1.0 && d > 22.0 && !stairs(x, z) {
                let edge = d < 23.5;
                put(
                    [at[0] + x, UPSTAIRS - 1, at[1] + z],
                    if edge { NEON_AMBER } else { WHITE },
                );
                if edge {
                    for y in 0..4 {
                        put(
                            [at[0] + x, UPSTAIRS + y, at[1] + z],
                            if y == 3 { CHROME } else { GLASS_TEAL },
                        );
                    }
                }
            }
        }
    }
    for k in 0..UPSTAIRS {
        for z in 35..=41 {
            for x in 0..3 {
                put(
                    [at[0] - 22 + k * 3 - 2 + x, k, at[1] + z],
                    if x == 0 { NEON_AMBER } else { PALE },
                );
            }
        }
    }
    // The wall: white panels, a band of windows on each floor; the roof, a low cap.
    let top = UPSTAIRS * 2 + 2;
    for x in -r..=r {
        for z in -r..=r {
            let d = hypot(x, z);
            let turn = (z as f32).atan2(x as f32) / std::f32::consts::TAU * 36.0;
            if (inner - 1.0..inner).contains(&d) {
                for y in 0..=top {
                    if doorway([x, z], y, [-1, 0]) {
                        continue;
                    }
                    let window = (3..11).contains(&(y % UPSTAIRS)) && y < top - 1;
                    let post = turn.rem_euclid(1.0) < 0.2;
                    put(
                        [at[0] + x, y, at[1] + z],
                        if window && !post { GLASS_TEAL } else { WHITE },
                    );
                }
            }
            if d < inner {
                let y = top + ((1.0 - (d / inner).powi(2)) * 8.0) as i32;
                let light = (26.0..28.0).contains(&d) || (44.0..46.0).contains(&d);
                for y in y..=y + 1 {
                    put([at[0] + x, y, at[1] + z], if light { LIGHT } else { WHITE });
                }
            }
        }
    }
    // Benches with their screens, columns where something grows, racks; both floors.
    for (floor, near) in [(0, 14.0), (UPSTAIRS, 32.0)] {
        for k in 0..14 {
            let a = (k as f32 + 0.5) / 14.0 * std::f32::consts::TAU;
            for (ring, far) in [near, 48.0].into_iter().enumerate() {
                let (x, z) = ((a.cos() * far) as i32, (a.sin() * far) as i32);
                // (The ways in, and up, are kept free.)
                let clear = (z.abs() < 14 && x < 0) || (z > 26 && x.abs() < 34);
                if clear || (ring == 0 && k % 2 == 1) {
                    continue;
                }
                let (x, z) = (at[0] + x, at[1] + z);
                match (k + ring) % 3 {
                    0 => {
                        for dx in -2i32..=2 {
                            for dz in -2i32..=2 {
                                let d = hypot(dx, dz);
                                for y in 0..11 {
                                    if d < 2.3 && !(1..10).contains(&y) {
                                        put([x + dx, floor + y, z + dz], CHROME);
                                    } else if (1.6..2.5).contains(&d) {
                                        put([x + dx, floor + y, z + dz], GLASS_TEAL);
                                    }
                                }
                            }
                        }
                        let glow = [NEON_GREEN, NEON_AMBER, NEON_CYAN][k % 3];
                        for y in 2..8 {
                            put([x, floor + y, z], glow);
                        }
                    }
                    1 => {
                        for dx in -4i32..=4 {
                            for dz in -1..=1 {
                                put([x + dx, floor + 3, z + dz], WHITE);
                            }
                            for y in 5..8 {
                                if dx.abs() < 3 {
                                    put([x + dx, floor + y, z], SCREEN);
                                }
                            }
                        }
                        for y in 0..5 {
                            for dx in [-4, 0, 4] {
                                put([x + dx, floor + y.min(3), z], PALE);
                            }
                            put([x, floor + y, z], PALE);
                        }
                    }
                    _ => {
                        for dx in -3..=3 {
                            for y in 0..9 {
                                let lit = y % 2 == 1 && (dx + y + k as i32) % 3 == 0;
                                put([x + dx, floor + y, z], if lit { NEON_AMBER } else { PALE });
                            }
                        }
                    }
                }
            }
        }
    }
    // The great dish over the roof, turned to the planet and up.
    let foot = top + 9;
    for y in foot..foot + 16 {
        for dx in -1..=1 {
            for dz in -1..=1 {
                put([at[0] + dx, y, at[1] + dz], CHROME);
            }
        }
    }
    let middle = [0.0f32, (foot + 34) as f32, 0.0];
    let axis = [0.0f32, 0.55, -0.835];
    for x in -34i32..=34 {
        for y in -34i32..=34 {
            for z in -34i32..=34 {
                let p = [x as f32, y as f32, z as f32];
                let along = p[1] * axis[1] + p[2] * axis[2];
                let off = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2] - along * along)
                    .max(0.0)
                    .sqrt();
                // A paraboloid, its hollow along the axis; the horn at its focus.
                let depth = along - (off * off / 60.0 - 10.0);
                let place = [at[0] + x, middle[1] as i32 + y, at[1] + z];
                if off < 30.0 && (0.0..1.2).contains(&depth) {
                    let rim = off > 28.8;
                    put(
                        place,
                        if rim {
                            NEON_AMBER
                        } else if off as i32 % 9 == 0 {
                            PALE
                        } else {
                            WHITE
                        },
                    );
                } else if off < 1.0 && (-10.0..8.0).contains(&along) {
                    put(place, CHROME);
                } else if off < 2.2 && (8.0..11.0).contains(&along) {
                    put(place, RED_LIGHT);
                }
            }
        }
    }
}

fn observatory(put: &mut impl FnMut(Cell, u8), at: [i32; 2], r: i32) {
    disc(put, at, r, -1, |d, x, z| {
        if d > r as f32 - 2.0 || (22.0..23.5).contains(&d) {
            NEON_AMBER
        } else if d < 22.0 {
            DARK_STEEL
        } else if (x + z).rem_euclid(16) == 0 {
            PALE
        } else {
            WHITE
        }
    });
    // Its shell is open along a slit, from over the horizon to past the top, toward the planet.
    dome(put, at, r, [0, 1], |[x, y, z], turn| {
        if x.abs() < 9 && y > 14 && z < 10 {
            return if x.abs() == 8 { Some(NEON_AMBER) } else { None };
        }
        let rib = (turn / std::f32::consts::TAU * 20.0).rem_euclid(1.0) < 0.08;
        let belt = (4..12).contains(&y);
        Some(if rib {
            PALE
        } else if belt {
            GLASS_TEAL
        } else {
            WHITE
        })
    });
    // The telescope, on its fork.
    for side in [-9, 9] {
        for y in 0..24 {
            for z in -3i32..=3 {
                if z.abs() <= 3 - y / 10 {
                    put([at[0] + side, y, at[1] + z], PALE);
                }
            }
        }
    }
    let (rise, run) = (0.64f32, -0.77f32);
    for x in -7i32..=7 {
        for y in -30i32..=34 {
            for z in -36i32..=30 {
                let along = y as f32 * rise + z as f32 * run;
                let over = y as f32 * run - z as f32 * rise;
                let d = (x as f32).hypot(over);
                let tube = (-16.0..34.0).contains(&along);
                let paint = if tube && (5.5..6.5).contains(&d) {
                    if along > 32.0 || (0.0..2.0).contains(&along) {
                        NEON_AMBER
                    } else {
                        WHITE
                    }
                } else if (-16.0..-15.0).contains(&along) && d < 5.5 {
                    CHROME
                } else if (24.0..25.0).contains(&along) && d < 5.5 {
                    GLASS_TEAL
                } else if d < 2.0 && (-21.0..-16.0).contains(&along) {
                    GUNMETAL
                } else {
                    continue;
                };
                put([at[0] + x, 23 + y, at[1] + z], paint);
            }
        }
    }
    for x in [-8, -7, 7, 8] {
        put([at[0] + x, 23, at[1]], CHROME);
    }
    // Desks round it, their screens toward it.
    for k in 0..10 {
        let a = (k as f32 + 0.5) / 10.0 * std::f32::consts::TAU;
        let (x, z) = ((a.cos() * 38.0) as i32, (a.sin() * 38.0) as i32);
        if z > 0 && x.abs() < 18 {
            continue;
        }
        for dx in -3i32..=3 {
            for dz in -1..=1 {
                put([at[0] + x + dx, 3, at[1] + z + dz], WHITE);
            }
            for y in 0..3 {
                if dx.abs() == 3 {
                    put([at[0] + x + dx, y, at[1] + z], PALE);
                }
            }
            for y in 4..8 {
                put([at[0] + x + dx, y, at[1] + z], SCREEN);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::plan;

    /// From the platform to the middle of each module, on foot, and up to the second floor.
    #[test]
    fn one_walks_into_every_module() {
        let (voxels, _) = plan();
        let free = |x: i32, y: i32, z: i32| {
            (-1..=1).all(|dx| {
                (-1..=1).all(|dz| (y..y + 7).all(|y| !voxels.contains_key(&[x + dx, y, z + dz])))
            })
        };
        let way = |from: i32, to: i32, place: &dyn Fn(i32) -> [i32; 2]| {
            for k in from..to {
                let [x, z] = place(k);
                assert!(voxels.contains_key(&[x, -1, z]), "no floor at {x} {z}");
                assert!(free(x, 0, z), "something at {x} {z}");
            }
        };
        way(125, 215, &|k| [-k, 0]);
        way(125, 200, &|k| [k, 0]);
        way(140, 205, &|k| [0, -k]);
        let lab = MODULES[1].at;
        for k in 0..UPSTAIRS {
            let [x, z] = [lab[0] - 22 + k * 3, lab[1] + 38];
            assert!(voxels.contains_key(&[x, k, z]));
            assert!(
                (k + 1..k + 8).all(|y| !voxels.contains_key(&[x, y, z])),
                "step {k}"
            );
        }
        // On, off the last step, onto the gallery.
        assert!(voxels.contains_key(&[lab[0] + 25, UPSTAIRS - 1, lab[1] + 38]));
        assert_eq!(module_at(-58.0, 3.0).unwrap().name[0], "Biosphere");
    }
}
