//! The station's insides, in voxels of a quarter of a metre, from the deck's layout: floors of
//! white panels, carbon and steel plates inlaid with lines of light; walls of panels, pilasters,
//! alcoves and portholes in each room's order; ceilings and roofs of glass in steel lattices,
//! round panes of coloured glass lit among them; the hangar's pads ringed with light; and what
//! stands on the deck.
//!
//! The deck's top is at y = 0: its voxels are the two layers under it. Walls stand in the hull's
//! cells, so the rooms are as wide as the deck says; relief stands out of them a voxel at most,
//! less than a walker's radius.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::futurist::{self, Paints};
use super::deck::{ARRIVAL, CELL, Cell, Deck, Prop, ROOMS, Roof, Style, TOWER, props};
use mmo_protocol::rules;
use crate::voxel::{AIR, Grid, Voxel, hash};

/// Voxels per metre.
const PER_M: f32 = 4.0;
/// Voxels per cell of the deck.
const PER_CELL: i32 = 8;

/// Metres up to voxels up.
fn vj(metres: f32) -> i32 {
    (metres * PER_M).round() as i32
}

fn in_tower(x: i32, z: i32) -> bool {
    let ((x0, x1), (z0, z1)) = TOWER;
    (x0..x1).contains(&x) && (z0..z1).contains(&z)
}

/// The whole station aboard, as one grid.
pub fn station(deck: &Deck) -> Grid {
    let mut grid = Grid::new(1.0 / PER_M);
    let p = Paints::new(&mut grid);
    floors(&mut grid, &p, deck);
    walls(&mut grid, &p, deck);
    overhead(&mut grid, &p, deck);
    for prop in props() {
        prop_voxels(&mut grid, &p, &prop);
    }
    for at in [
        Vec2::new(4.0, -38.0),
        Vec2::new(4.0, -50.0),
        Vec2::new(4.0, -62.0),
        Vec2::new(-10.0, -50.0),
        Vec2::new(18.0, -50.0),
    ] {
        futurist::chandelier(&mut grid, &p, at, ROOMS[2].ceiling);
    }
    guide(&mut grid, &p, deck);
    grid
}

/// The way to the hangar, inlaid in the deck: a chevron of cyan light in every cell (each
/// player's own ship waits on a pad of its own there; the journal points to it).
fn guide(grid: &mut Grid, p: &Paints, deck: &Deck) {
    let end = Vec3::from_array(rules::GALLERY_END);
    let path = deck.path(ARRIVAL, end);
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let along = (b - a).normalize_or(Vec3::NEG_Z);
        let side = along.cross(Vec3::Y);
        grid.shape(
            a - Vec3::new(1.0, 0.5, 1.0),
            a + Vec3::new(1.0, 0.0, 1.0),
            |c| {
                let d = (c - a).with_y(0.0);
                let (t, s) = (d.dot(along), d.dot(side));
                let v = t + 0.6 * s.abs();
                (c.y > -0.25 && (-0.1..0.3).contains(&v) && s.abs() < 0.85).then_some(p.neon_cyan)
            },
        );
    }
}

fn floors(grid: &mut Grid, p: &Paints, deck: &Deck) {
    for (x, z, room) in deck.floor_cells() {
        let style = ROOMS[room as usize].style;
        for k in 0..PER_CELL {
            for i in 0..PER_CELL {
                let (gx, gz) = (x * PER_CELL + i, z * PER_CELL + k);
                let c = Vec2::new(gx as f32 + 0.5, gz as f32 + 0.5) / PER_M;
                let top = floor_top(p, style, x, gx, gz, c);
                grid.set(IVec3::new(gx, -1, gz), top);
                grid.set(IVec3::new(gx, -2, gz), p.grout);
            }
        }
    }
}

fn floor_top(p: &Paints, style: Style, cell_x: i32, gx: i32, gz: i32, c: Vec2) -> Voxel {
    match style {
        Style::Cabin => {
            // A crimson rug with a gilded border, on a parquet of dark planks.
            if (3.5..8.5).contains(&c.x) && (2.5..8.0).contains(&c.y) {
                let edge = (c.x - 3.5).min(8.5 - c.x).min(c.y - 2.5).min(8.0 - c.y);
                let (q, r) = (gx.rem_euclid(6), gz.rem_euclid(6));
                return if edge < 0.3 || q == r || q == 5 - r {
                    p.trim
                } else {
                    p.plum
                };
            }
            let row = gz.div_euclid(2);
            let plank = (gx + row * 3).div_euclid(8);
            match hash(IVec3::new(row, plank, 0), 1) % 3 {
                0 => p.carbon,
                1 => p.carbon2,
                _ => p.onyx,
            }
        }
        Style::Corridor => {
            if (gx.div_euclid(4) + gz.div_euclid(4)).rem_euclid(2) == 0 {
                p.panel
            } else {
                p.gunmetal
            }
        }
        Style::Promenade => {
            // A compass rose under the middle chandelier.
            let rose = Vec2::new(4.0, -50.0);
            let d = c - rose;
            let r = d.length();
            if r < 8.4 {
                if r > 8.0 {
                    return p.chrome;
                }
                if r > 7.6 {
                    return p.gunmetal;
                }
                if r < 0.5 {
                    return p.gunmetal;
                }
                let a = d.y.atan2(d.x);
                let reach = 7.4 * (0.25 + 0.75 * (4.0 * a).cos().abs().powi(6));
                if r < reach {
                    let half = (a / TAU * 16.0).floor() as i32;
                    return if half.rem_euclid(2) == 0 {
                        p.chrome
                    } else {
                        p.steel
                    };
                }
                return p.deep_blue;
            }
            // Big tiles, a black diamond where four meet, a red one in each.
            let (u, w) = (gx.rem_euclid(8) as f32 + 0.5, gz.rem_euclid(8) as f32 + 0.5);
            let corner = u.min(8.0 - u) + w.min(8.0 - w);
            if corner <= 2.0 {
                p.gunmetal
            } else if (u - 4.0).abs() + (w - 4.0).abs() <= 1.0 {
                p.graphite
            } else if (gx.div_euclid(8) + gz.div_euclid(8)).rem_euclid(2) == 0 {
                p.panel
            } else {
                p.seam
            }
        }
        Style::Hangar => {
            // The cross lane and the lanes between the pads' columns, edged in cyan light.
            let lane_edge = |x: f32| (x.abs() - 1.25).abs() < 0.13;
            if c.y < rules::CROSS_LANE_Z + 2.0
                && rules::PAD_COLUMNS
                    .iter()
                    .any(|col| lane_edge(c.x - col - rules::LANE_OFFSET))
            {
                return p.neon_cyan;
            }
            if c.x > rules::PAD_COLUMNS[0] && lane_edge(c.y - rules::CROSS_LANE_Z) {
                return p.neon_cyan;
            }
            // Each pad: a ring of light, a white disc with a magenta cross, amber lamps round it.
            for at in rules::pads() {
                let d = c - Vec2::new(at[0], at[2]);
                let r = d.length();
                if (4.6..4.85).contains(&r) {
                    return p.neon_cyan;
                }
                if r < 4.6 {
                    let cross = d.x.abs().min(d.y.abs()) < 0.2 && r < 3.0;
                    return if cross {
                        p.neon_magenta
                    } else if r > 4.2 {
                        p.panel
                    } else {
                        p.plate2
                    };
                }
                if (5.3..5.6).contains(&r) {
                    let k = (d.y.atan2(d.x) / TAU * 8.0).rem_euclid(1.0);
                    if !(0.025..=0.975).contains(&k) {
                        return p.neon_amber;
                    }
                }
            }
            if gx.rem_euclid(8) == 0 || gz.rem_euclid(8) == 0 {
                p.grout
            } else if hash(IVec3::new(gx.div_euclid(8), gz.div_euclid(8), 0), 2).is_multiple_of(2) {
                p.plate
            } else {
                p.plate2
            }
        }
    }
}

/// What a wall shows at a place of its face: a voxel standing out into the room (`out`), the
/// face itself (air where it is recessed), and the voxel behind.
struct Face {
    out: Option<Voxel>,
    face: Voxel,
    back: Voxel,
}

fn face(face: Voxel) -> Face {
    Face {
        out: None,
        face,
        back: face,
    }
}

fn recess(back: Voxel) -> Face {
    Face {
        out: None,
        face: AIR,
        back,
    }
}

fn proud(v: Voxel) -> Face {
    Face {
        out: Some(v),
        face: v,
        back: v,
    }
}

/// A room's wall, at `a` voxels along it (counted from the deck's origin, so patterns run on from
/// cell to cell) and `j` voxels up, under a ceiling `c` voxels up.
fn facade(p: &Paints, style: Style, a: i32, j: i32, c: i32) -> Face {
    match style {
        Style::Cabin => {
            let pane = a.rem_euclid(8);
            let sconce = a.rem_euclid(16);
            if (7..=9).contains(&sconce) && (7..=10).contains(&j) {
                return if sconce == 8 && (8..=9).contains(&j) {
                    proud(p.neon_cyan)
                } else {
                    proud(p.chrome)
                };
            }
            match j {
                0..2 => face(p.onyx),
                2..5 => {
                    if pane == 0 || j == 2 || j == 4 {
                        face(p.carbon)
                    } else {
                        recess(p.carbon2)
                    }
                }
                5 => face(p.chrome),
                _ if j >= c - 1 => proud(p.chrome),
                _ if j >= c - 2 => face(p.pale),
                _ => {
                    let (q, r) = (a.rem_euclid(6), (j - 6).rem_euclid(6));
                    face(if q == r || q == 5 - r {
                        p.trim
                    } else {
                        p.midnight
                    })
                }
            }
        }
        Style::Corridor => {
            let pane = a.rem_euclid(8);
            let pilaster = pane == 7 || pane == 0;
            let entablature = c - 3;
            if j < 2 {
                return if pilaster {
                    proud(p.gunmetal)
                } else {
                    face(p.gunmetal)
                };
            }
            if j >= c - 1 {
                return proud(p.chrome);
            }
            if j >= entablature {
                return face(if j == entablature + 1 && a.rem_euclid(2) == 0 {
                    p.chrome
                } else {
                    p.pale
                });
            }
            if pilaster {
                return proud(if j >= entablature - 2 {
                    p.chrome
                } else {
                    p.graphite
                });
            }
            if j == 2 || j == entablature - 1 || pane == 1 || pane == 6 {
                return face(p.chrome);
            }
            if (3..=4).contains(&pane) && (8..=9).contains(&j) {
                return recess(p.neon_cyan);
            }
            recess(p.teal)
        }
        Style::Promenade => {
            let bay = a.rem_euclid(16);
            match j {
                0..4 => return face(p.gunmetal),
                4 => return face(p.chrome),
                _ if j >= c - 1 => return proud(p.chrome),
                _ if j >= c - 5 => {
                    return face(if j == c - 3 && a.rem_euclid(2) == 0 {
                        p.chrome
                    } else {
                        p.pale
                    });
                }
                _ => {}
            }
            if bay < 3 {
                if j >= c - 8 {
                    return proud(p.chrome);
                }
                // A fluted pilaster.
                return if bay == 1 && (6..c - 10).contains(&j) {
                    Face {
                        out: Some(p.panel),
                        face: p.seam,
                        back: p.seam,
                    }
                } else {
                    proud(p.panel)
                };
            }
            let dx = (bay - 9) as f32;
            // A tall niche with a round head, framed in gold.
            let spring = 30.0;
            let arch = |radius: f32| {
                let jf = j as f32;
                (dx.abs() <= radius && jf >= 6.0 && jf <= spring)
                    || (jf > spring && dx * dx + (jf - spring).powi(2) <= radius * radius)
            };
            if arch(3.6) {
                return recess(p.graphite);
            }
            if arch(4.8) && j >= 5 {
                return face(p.chrome);
            }
            // An oculus over it, lit from behind.
            let o = dx * dx + (j as f32 - 44.0).powi(2);
            if o <= 7.0 {
                return recess(p.window);
            }
            if o <= 14.0 {
                return face(p.chrome);
            }
            face(if (a + j).rem_euclid(11) == 0 {
                p.seam
            } else {
                p.panel
            })
        }
        Style::Hangar => {
            let bay = a.rem_euclid(24);
            match j {
                0..8 => return face(p.gunmetal),
                8 => return face(p.chrome),
                _ if j >= c - 1 => return proud(p.chrome),
                _ if j >= c - 8 => return face(if j == c - 8 { p.chrome } else { p.pale }),
                _ => {}
            }
            if bay < 4 {
                return proud(if j.rem_euclid(16) == 0 {
                    p.chrome
                } else {
                    p.plate2
                });
            }
            let dx = bay as f32 - 13.5;
            let spring = 96.0;
            let arch = |radius: f32| {
                let jf = j as f32;
                (dx.abs() <= radius && jf >= 12.0 && jf <= spring)
                    || (jf > spring && dx * dx + (jf - spring).powi(2) <= radius * radius)
            };
            if arch(7.5) {
                // Rows of the station's windows, deep in the arch.
                return recess(if bay % 4 == 1 && (j % 8) < 3 && j > 16 {
                    p.window
                } else {
                    p.deep_blue
                });
            }
            if arch(8.6) {
                return face(p.chrome);
            }
            face(p.plate)
        }
    }
}

/// The control tower's faces: marble, gilded bands, two rows of lit windows near its top.
fn tower_facade(p: &Paints, a: i32, j: i32) -> Face {
    match j {
        0..8 => face(p.gunmetal),
        71 | 80 | 95 | 104 => proud(p.chrome),
        72..80 | 96..104 => face(if a.rem_euclid(4) == 0 {
            p.chrome
        } else {
            p.screen
        }),
        _ if j.rem_euclid(24) == 0 => proud(p.chrome),
        _ => face(p.panel),
    }
}

fn walls(grid: &mut Grid, p: &Paints, deck: &Deck) {
    let (min, max) = deck.grid_bounds();
    let port_ceiling = ROOMS[4].ceiling;
    // Beyond the force field is open space: no hull there, nothing to hide the view.
    let open_from = ROOMS[4].z.0 - 2;
    // The hull's cells along the rooms, solid to above the highest ceiling beside them.
    for z in open_from.max(min.y - 1)..=max.y {
        for x in min.x - 1..=max.x {
            if deck.cell(x, z) != Cell::Hull {
                continue;
            }
            let mut ceiling = if in_tower(x, z) {
                Some(port_ceiling)
            } else {
                None
            };
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let near = match deck.cell(x + dx, z + dz) {
                        Cell::Floor(room) => ROOMS[room as usize].ceiling,
                        Cell::Field => port_ceiling,
                        Cell::Hull => continue,
                    };
                    ceiling = Some(ceiling.map_or(near, |c: f32| c.max(near)));
                }
            }
            let Some(ceiling) = ceiling else {
                continue;
            };
            let top = vj(ceiling) + 2;
            for k in 0..PER_CELL {
                for i in 0..PER_CELL {
                    for j in -2..top {
                        let v = if j == top - 1 { p.steel } else { p.pale };
                        grid.set(IVec3::new(x * PER_CELL + i, j, z * PER_CELL + k), v);
                    }
                }
            }
        }
    }
    // The faces toward the rooms.
    for (x, z, room) in deck.floor_cells() {
        let info = &ROOMS[room as usize];
        let c = vj(info.ceiling);
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let neighbour = deck.cell(x + dx, z + dz);
            let (from, to) = match neighbour {
                Cell::Hull => (0, c),
                Cell::Floor(other)
                    if other != room && ROOMS[other as usize].ceiling < info.ceiling =>
                {
                    (vj(ROOMS[other as usize].ceiling), c)
                }
                Cell::Field => {
                    balustrade(grid, p, x, z, dx, dz);
                    continue;
                }
                Cell::Floor(_) => continue,
            };
            let tower = in_tower(x + dx, z + dz);
            for u in 0..PER_CELL {
                // The voxel at depth `d` into the wall (-1 is in the room), and how far along.
                let at = |d: i32, j: i32| match (dx, dz) {
                    (1, 0) => IVec3::new((x + 1) * PER_CELL + d, j, z * PER_CELL + u),
                    (-1, 0) => IVec3::new(x * PER_CELL - 1 - d, j, z * PER_CELL + u),
                    (0, 1) => IVec3::new(x * PER_CELL + u, j, (z + 1) * PER_CELL + d),
                    _ => IVec3::new(x * PER_CELL + u, j, z * PER_CELL - 1 - d),
                };
                let a = if dx != 0 {
                    z * PER_CELL + u
                } else {
                    x * PER_CELL + u
                };
                for j in from..to {
                    let f = if tower {
                        tower_facade(p, a, j)
                    } else if j == from && from > 0 {
                        // The lintel over a doorway into a lower room.
                        proud(p.chrome)
                    } else {
                        facade(p, info.style, a, j, c)
                    };
                    if let Some(out) = f.out {
                        grid.set(at(-1, j), out);
                    }
                    grid.set(at(0, j), f.face);
                    grid.set(at(1, j), f.back);
                    if from > 0 {
                        grid.set(at(2, j), p.pale);
                    }
                }
            }
        }
    }
    // The tower's landing light, green, at its top.
    let ((_, tx1), (tz0, _)) = TOWER;
    let (lx, lz) = (tx1 * PER_CELL - 8, tz0 * PER_CELL + 4);
    let top = vj(port_ceiling) + 2;
    for j in top..top + 4 {
        for k in 0..4 {
            for i in 0..4 {
                grid.set(IVec3::new(lx + i, j, lz + k), p.neon_green);
            }
        }
    }
}

/// Where the deck ends at the force field: a marble balustrade, gilded, a line of light along it.
fn balustrade(grid: &mut Grid, p: &Paints, x: i32, z: i32, dx: i32, dz: i32) {
    for u in 0..PER_CELL {
        for d in 0..4 {
            let at = |j: i32| match (dx, dz) {
                (1, 0) => IVec3::new((x + 1) * PER_CELL + d, j, z * PER_CELL + u),
                (-1, 0) => IVec3::new(x * PER_CELL - 1 - d, j, z * PER_CELL + u),
                (0, 1) => IVec3::new(x * PER_CELL + u, j, (z + 1) * PER_CELL + d),
                _ => IVec3::new(x * PER_CELL + u, j, z * PER_CELL - 1 - d),
            };
            let a = if dx != 0 {
                z * PER_CELL + u
            } else {
                x * PER_CELL + u
            };
            grid.set(at(-2), p.grout);
            grid.set(at(-1), p.plate);
            grid.set(at(0), p.gunmetal);
            let post = a.rem_euclid(3) != 2 && (1..=2).contains(&d);
            for j in 1..4 {
                grid.set(at(j), if post { p.panel } else { AIR });
            }
            grid.set(at(4), p.panel);
            if (1..=2).contains(&d) {
                grid.set(at(5), p.neon_magenta);
            }
        }
    }
}

fn overhead(grid: &mut Grid, p: &Paints, deck: &Deck) {
    for (x, z, room) in deck.floor_cells() {
        let info = &ROOMS[room as usize];
        let c = vj(info.ceiling);
        for k in 0..PER_CELL {
            for i in 0..PER_CELL {
                let (gx, gz) = (x * PER_CELL + i, z * PER_CELL + k);
                let put = |grid: &mut Grid, j: i32, v: Voxel| grid.set(IVec3::new(gx, j, gz), v);
                match info.roof {
                    Roof::Solid => {
                        // Coffers, a gilded rib round each, lapis in their depth, a light or a
                        // golden star at their heart.
                        let rib = i == 0 || i == 7 || k == 0 || k == 7;
                        let edge = i == 1 || i == 6 || k == 1 || k == 6;
                        let heart = (3..=4).contains(&i) && (3..=4).contains(&k);
                        put(grid, c, if rib { p.chrome } else { AIR });
                        put(grid, c + 1, if rib || edge { p.pale } else { AIR });
                        put(
                            grid,
                            c + 2,
                            if heart {
                                if info.style == Style::Corridor {
                                    p.light
                                } else {
                                    p.chrome
                                }
                            } else if rib || edge {
                                p.pale
                            } else {
                                p.deep_blue
                            },
                        );
                        put(grid, c + 3, p.pale);
                    }
                    Roof::Glass => {
                        // Gilded beams every three cells, leads of bronze every cell.
                        let beam =
                            (x.rem_euclid(3) == 0 && i < 2) || (z.rem_euclid(3) == 0 && k < 2);
                        if beam {
                            put(grid, c, p.chrome);
                            put(grid, c + 1, p.chrome);
                            continue;
                        }
                        if i == 0 || k == 0 {
                            put(grid, c, p.dark_steel);
                            continue;
                        }
                        if info.style == Style::Promenade
                            && let Some(v) = rose_window(p, x, z, gx, gz)
                        {
                            put(grid, c, v);
                        }
                    }
                }
            }
        }
        // Over the spaceport, great gilded ribs across, deep at the walls, thin in the middle.
        if info.style == Style::Hangar && z.rem_euclid(6) == 0 {
            let (min, max) = info.bounds();
            let middle = (min.x + max.x) / 2.0;
            let half = (max.x - min.x) / 2.0;
            for i in 0..PER_CELL {
                let gx = x * PER_CELL + i;
                let t = ((gx as f32 + 0.5) / PER_M - middle).abs() / half;
                let bottom = vj(info.ceiling - 1.0 - 11.0 * t.powi(6));
                for k in 0..2 {
                    for j in bottom..c {
                        let v = if j < bottom + 2 { p.chrome } else { p.pale };
                        grid.set(IVec3::new(gx, j, z * PER_CELL + k), v);
                    }
                }
            }
        }
    }
}

/// The promenade's rose windows: one bay in two of its roof, stained glass round a golden heart.
fn rose_window(p: &Paints, x: i32, z: i32, gx: i32, gz: i32) -> Option<Voxel> {
    let (bx, bz) = (x.div_euclid(3), z.div_euclid(3));
    if (bx + bz).rem_euclid(2) != 0 {
        return None;
    }
    let center = Vec2::new((bx * 3) as f32 + 1.5, (bz * 3) as f32 + 1.5) * CELL;
    let d = Vec2::new(gx as f32 + 0.5, gz as f32 + 0.5) / PER_M - center;
    let r = d.length();
    if r > 2.7 {
        return None;
    }
    if r < 0.55 {
        return Some(p.glass_violet);
    }
    if (0.55..0.8).contains(&r) || (2.45..2.7).contains(&r) || (1.6..1.8).contains(&r) {
        return Some(p.dark_steel);
    }
    let a = d.y.atan2(d.x);
    let petal = (a / TAU * 12.0).rem_euclid(1.0);
    if !(0.06..=0.94).contains(&petal) {
        return Some(p.dark_steel);
    }
    let k = (a / TAU * 12.0).floor() as i32;
    Some(if r < 1.6 {
        if k.rem_euclid(2) == 0 {
            p.glass_magenta
        } else {
            p.glass_violet
        }
    } else if k.rem_euclid(2) == 0 {
        p.glass_cyan
    } else {
        p.glass_teal
    })
}

fn prop_voxels(grid: &mut Grid, p: &Paints, prop: &Prop) {
    let v = Vec3::new;
    match *prop {
        Prop::Planter { at, radius } => futurist::urn(grid, p, at, radius),
        Prop::Bench { at, along_x } => futurist::bench(grid, p, at, along_x),
        Prop::Kiosk { min, max, facing } => futurist::kiosk(grid, p, min, max, facing),
        Prop::Pillar { at } => futurist::armillary(grid, p, at),
        Prop::Statue { at, scale, facing } => {
            futurist::statue(grid, p, at, scale, 1.2 * scale.sqrt(), facing)
        }
        Prop::Container {
            min,
            max,
            height,
            color,
        } => {
            // A chest of lacquer bound in gold.
            let body = grid.paint(
                [color[0] * 0.5, color[1] * 0.5, color[2] * 0.5],
                crate::voxel::Finish::Polished,
            );
            let (lo, hi) = (v(min.x, 0.0, min.y), v(max.x, height, max.y));
            grid.shape(lo, hi, |c| {
                let near = |a: f32, l: f32, h: f32| (a - l).min(h - a) < 0.25;
                let edges = near(c.x, lo.x, hi.x) as u8
                    + near(c.y, lo.y, hi.y) as u8
                    + near(c.z, lo.z, hi.z) as u8;
                let rib = ((c.z - lo.z) / 1.5).fract() < 0.12;
                Some(if edges >= 2 {
                    p.chrome
                } else if rib {
                    p.steel
                } else {
                    body
                })
            });
        }
        Prop::Bed { min, max } => {
            // A four-poster: an ebony frame, linen, a crimson coverlet, a velvet canopy.
            grid.shape(v(min.x, 0.0, min.y), v(max.x, 2.5, max.y), |c| {
                let edge_x = (c.x - min.x).min(max.x - c.x);
                let edge_z = (c.z - min.y).min(max.y - c.z);
                let post = edge_x < 0.25 && edge_z < 0.25;
                if post {
                    return Some(if c.y > 2.0 { p.chrome } else { p.onyx });
                }
                Some(match c.y {
                    y if y < 0.25 => return None,
                    y if y < 0.5 => p.onyx,
                    y if y < 0.75 => {
                        if c.z > max.y - 0.75 {
                            p.white
                        } else if edge_x < 0.25 || edge_z < 0.25 {
                            p.trim
                        } else {
                            p.plum
                        }
                    }
                    y if y < 1.0 => {
                        if c.z > max.y - 0.75 && edge_x > 0.25 && edge_z > 0.25 {
                            p.white
                        } else {
                            return None;
                        }
                    }
                    y if y > 2.25 => {
                        if edge_x < 0.25 || edge_z < 0.25 {
                            p.chrome
                        } else {
                            p.plum
                        }
                    }
                    _ => return None,
                })
            });
        }
        Prop::Desk { min, max } => {
            // A carved desk, its legs gilded, its screen in a golden frame.
            grid.shape(v(min.x, 0.0, min.y), v(max.x, 1.0, max.y), |c| {
                let edge_x = (c.x - min.x).min(max.x - c.x);
                let edge_z = (c.z - min.y).min(max.y - c.z);
                if c.y > 0.5 && c.y < 0.75 {
                    return Some(if edge_x < 0.25 || edge_z < 0.25 {
                        p.chrome
                    } else {
                        p.carbon
                    });
                }
                (c.y < 0.5 && edge_x < 0.25 && edge_z < 0.25).then_some(p.chrome)
            });
            let mid = (min.y + max.y) / 2.0;
            let (lo, hi) = (v(max.x - 0.25, 0.75, mid - 0.9), v(max.x, 1.9, mid + 0.9));
            grid.shape(lo, hi, |c| {
                let inner = c.y > lo.y + 0.25
                    && c.y < hi.y - 0.25
                    && c.z > lo.z + 0.25
                    && c.z < hi.z - 0.25;
                Some(if inner { p.screen } else { p.chrome })
            });
        }
    }
}
