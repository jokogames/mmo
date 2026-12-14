//! The station's style: classic science fiction. White panels and dark gunmetal, chrome and
//! brushed steel, carbon and deep blue; neon tubes of cyan and magenta, glowing screens, and
//! panes of coloured glass lit from behind. The paints, and the fittings built of them: planters
//! ringed with light, floating benches, kiosks, the map's holographic globe, rings of neon hung
//! from the roofs, holograms on their pedestals.
//!
//! The paints keep the order they always had: voxel edits are kept by a paint's index, and the
//! starter ship's paints are named by theirs (`mmo_protocol::starter::paint`).
//!
//! Every fitting is drawn in metres into a voxel [`Grid`].

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::voxel::{Finish, Grid, Voxel, hash};

/// The paints of a grid, by name.
#[derive(Clone, Copy)]
pub struct Paints {
    pub panel: Voxel,
    pub seam: Voxel,
    pub gunmetal: Voxel,
    pub graphite: Voxel,
    pub teal: Voxel,
    pub pale: Voxel,
    pub chrome: Voxel,
    pub steel: Voxel,
    pub dark_steel: Voxel,
    pub plum: Voxel,
    pub midnight: Voxel,
    pub trim: Voxel,
    pub carbon: Voxel,
    pub carbon2: Voxel,
    pub onyx: Voxel,
    pub deep_blue: Voxel,
    pub plate: Voxel,
    pub plate2: Voxel,
    pub grout: Voxel,
    pub white: Voxel,
    pub leaf: Voxel,
    pub leaf2: Voxel,
    pub bark: Voxel,
    pub soil: Voxel,
    pub neon_cyan: Voxel,
    pub light: Voxel,
    pub window: Voxel,
    pub screen: Voxel,
    pub neon_magenta: Voxel,
    pub neon_green: Voxel,
    pub neon_amber: Voxel,
    pub red_light: Voxel,
    pub glass_magenta: Voxel,
    pub glass_cyan: Voxel,
    pub glass_violet: Voxel,
    pub glass_teal: Voxel,
}

impl Paints {
    /// In this order, always (see the module's notes); every paint distinct from the others, or
    /// the grid would give two of them the same index.
    pub fn new(grid: &mut Grid) -> Self {
        use Finish::*;
        let mut p = |c: [f32; 3], f: Finish| grid.paint(c, f);
        let panel = p([0.78, 0.8, 0.84], Polished);
        let seam = p([0.42, 0.45, 0.5], Polished);
        let gunmetal = p([0.035, 0.04, 0.05], Polished);
        let graphite = p([0.07, 0.075, 0.09], Metal);
        let teal = p([0.01, 0.07, 0.08], Polished);
        let pale = p([0.55, 0.58, 0.63], Matte);
        let chrome = p([0.7, 0.74, 0.8], Metal);
        let steel = p([0.34, 0.37, 0.42], Metal);
        let dark_steel = p([0.12, 0.13, 0.15], Metal);
        let plum = p([0.1, 0.02, 0.12], Matte);
        let midnight = p([0.02, 0.025, 0.06], Matte);
        let trim = p([0.25, 0.27, 0.31], Matte);
        let carbon = p([0.03, 0.033, 0.04], Polished);
        let carbon2 = p([0.022, 0.024, 0.03], Polished);
        let onyx = p([0.012, 0.012, 0.016], Polished);
        let deep_blue = p([0.01, 0.03, 0.14], Polished);
        let plate = p([0.05, 0.055, 0.065], Polished);
        let plate2 = p([0.075, 0.08, 0.092], Polished);
        let grout = p([0.018, 0.02, 0.024], Matte);
        let white = p([0.86, 0.88, 0.92], Matte);
        let leaf = p([0.02, 0.14, 0.09], Matte);
        let leaf2 = p([0.03, 0.2, 0.16], Matte);
        let bark = p([0.06, 0.05, 0.06], Matte);
        let soil = p([0.03, 0.025, 0.03], Matte);
        let neon_cyan = p([0.25, 2.2, 3.0], Glow);
        let light = p([1.7, 1.95, 2.3], Glow);
        let window = p([1.2, 1.7, 2.6], Glow);
        let screen = p([0.35, 1.25, 2.1], Glow);
        let neon_magenta = p([2.6, 0.25, 2.2], Glow);
        let neon_green = p([0.3, 2.5, 1.0], Glow);
        let neon_amber = p([2.4, 1.1, 0.15], Glow);
        let red_light = p([3.0, 0.3, 0.2], Glow);
        let glass_magenta = grid.paint_rgba([0.9, 0.08, 0.8, 0.5], Glass);
        let glass_cyan = grid.paint_rgba([0.1, 0.75, 1.1, 0.45], Glass);
        let glass_violet = grid.paint_rgba([0.45, 0.15, 1.1, 0.5], Glass);
        let glass_teal = grid.paint_rgba([0.05, 0.8, 0.7, 0.5], Glass);
        Self {
            panel,
            seam,
            gunmetal,
            graphite,
            teal,
            pale,
            chrome,
            steel,
            dark_steel,
            plum,
            midnight,
            trim,
            carbon,
            carbon2,
            onyx,
            deep_blue,
            plate,
            plate2,
            grout,
            white,
            leaf,
            leaf2,
            bark,
            soil,
            neon_cyan,
            light,
            window,
            screen,
            neon_magenta,
            neon_green,
            neon_amber,
            red_light,
            glass_magenta,
            glass_cyan,
            glass_violet,
            glass_teal,
        }
    }
}

/// A round planter of gunmetal ringed with cyan light, its tree's leaves dotted with glowing
/// seeds.
pub fn urn(grid: &mut Grid, p: &Paints, at: Vec2, radius: f32) {
    let r = radius;
    grid.shape(
        Vec3::new(at.x - r - 0.3, 0.0, at.y - r - 0.3),
        Vec3::new(at.x + r + 0.3, 1.1, at.y + r + 0.3),
        |c| {
            let d = Vec2::new(c.x - at.x, c.z - at.y).length();
            match c.y {
                y if y < 0.25 => (d < r - 0.15).then_some(p.gunmetal),
                y if y < 0.5 => {
                    (d < r).then_some(if d > r - 0.3 { p.neon_cyan } else { p.gunmetal })
                }
                y if y < 0.85 => {
                    (d < r - 0.1).then_some(if d < r - 0.4 { p.soil } else { p.panel })
                }
                _ => (d < r + 0.05 && d > r - 0.4).then_some(p.chrome),
            }
        },
    );
    // The trunk, then three crowns, round, one above the other.
    grid.shape(
        Vec3::new(at.x - 0.4, 0.85, at.y - 0.4),
        Vec3::new(at.x + 0.4, 4.6, at.y + 0.4),
        |c| (Vec2::new(c.x - at.x, c.z - at.y).length() < 0.32).then_some(p.bark),
    );
    for (h, s) in [(4.4, 2.2), (6.0, 1.6), (7.2, 1.0)] {
        let center = Vec3::new(at.x, h, at.y);
        grid.shape(center - Vec3::splat(s), center + Vec3::splat(s), |c| {
            let d = c.distance(center);
            if d > s {
                return None;
            }
            let k = hash(grid_key(c), 7);
            Some(if d > s - 0.3 && k.is_multiple_of(23) {
                if k.is_multiple_of(2) {
                    p.neon_cyan
                } else {
                    p.neon_magenta
                }
            } else if k.is_multiple_of(3) {
                p.leaf2
            } else {
                p.leaf
            })
        });
    }
}

fn grid_key(c: Vec3) -> IVec3 {
    (c * 8.0).floor().as_ivec3()
}

/// A bench floating on one gunmetal foot, a white seat, a line of cyan light under it; long
/// along x or along z, its middle at `at`.
pub fn bench(grid: &mut Grid, p: &Paints, at: Vec2, along_x: bool) {
    let (half_long, half_wide) = (1.55, 0.35);
    let local = |c: Vec3| {
        let d = Vec2::new(c.x - at.x, c.z - at.y);
        if along_x { d } else { Vec2::new(d.y, d.x) }
    };
    let extent = if along_x {
        Vec2::new(half_long, half_wide)
    } else {
        Vec2::new(half_wide, half_long)
    };
    grid.shape(
        Vec3::new(at.x - extent.x, 0.0, at.y - extent.y),
        Vec3::new(at.x + extent.x, 0.9, at.y + extent.y),
        |c| {
            let l = local(c);
            match c.y {
                // A single foot in the middle.
                y if y < 0.25 => (l.x.abs() < 0.5).then_some(p.gunmetal),
                y if y < 0.4 => Some(if l.x.abs() < 0.5 {
                    p.gunmetal
                } else {
                    p.neon_cyan
                }),
                y if y < 0.6 => Some(p.white),
                // A low back, along one side.
                y if y < 0.85 => (l.y < -0.1).then_some(p.panel),
                _ => None,
            }
        },
    );
}

/// A kiosk against a wall: a booth of white panels on a gunmetal plinth, a band of magenta light
/// at its top, an antenna, its screen toward `facing`.
pub fn kiosk(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2, facing: Vec2) {
    let mid = (min + max) / 2.0;
    grid.shape(
        Vec3::new(min.x, 0.0, min.y),
        Vec3::new(max.x, 3.0, max.y),
        |c| {
            let edge = (c.x - min.x)
                .min(max.x - c.x)
                .min(c.z - min.y)
                .min(max.y - c.z)
                < 0.25;
            Some(if c.y < 0.3 {
                p.gunmetal
            } else if edge {
                p.chrome
            } else if ((c.y - 0.3) / 0.75).fract() < 0.1 {
                p.seam
            } else {
                p.panel
            })
        },
    );
    // A roof standing out all round, a line of light under it.
    grid.fill(
        Vec3::new(min.x - 0.25, 3.0, min.y - 0.25),
        Vec3::new(max.x + 0.25, 3.25, max.y + 0.25),
        p.neon_magenta,
    );
    grid.fill(
        Vec3::new(min.x - 0.25, 3.25, min.y - 0.25),
        Vec3::new(max.x + 0.25, 3.5, max.y + 0.25),
        p.gunmetal,
    );
    // An antenna, its tip blinking red.
    grid.fill(
        Vec3::new(mid.x - 0.1, 3.5, mid.y - 0.1),
        Vec3::new(mid.x + 0.1, 5.25, mid.y + 0.1),
        p.steel,
    );
    grid.fill(
        Vec3::new(mid.x - 0.1, 5.25, mid.y - 0.1),
        Vec3::new(mid.x + 0.1, 5.5, mid.y + 0.1),
        p.red_light,
    );
    // The screen on the side it faces, framed in cyan.
    let (lo, hi) = if facing.x.abs() > 0.5 {
        let x = if facing.x > 0.0 { max.x } else { min.x - 0.25 };
        (
            Vec3::new(x, 1.0, min.y + 0.5),
            Vec3::new(x + 0.25, 2.8, max.y - 0.5),
        )
    } else {
        let z = if facing.y > 0.0 { max.y } else { min.y - 0.25 };
        (
            Vec3::new(min.x + 0.5, 1.0, z),
            Vec3::new(max.x - 0.5, 2.8, z + 0.25),
        )
    };
    grid.shape(lo, hi, |c| {
        let inner = c.y > lo.y + 0.25
            && c.y < hi.y - 0.25
            && (if facing.x.abs() > 0.5 {
                c.z > lo.z + 0.25 && c.z < hi.z - 0.25
            } else {
                c.x > lo.x + 0.25 && c.x < hi.x - 0.25
            });
        Some(if inner { p.screen } else { p.neon_cyan })
    });
}

/// The station's map: a gunmetal column with screens on its four faces, and over it the
/// holographic globe of the station's surroundings, rings of light round a glowing heart.
pub fn armillary(grid: &mut Grid, p: &Paints, at: Vec2) {
    grid.shape(
        Vec3::new(at.x - 1.0, 0.0, at.y - 1.0),
        Vec3::new(at.x + 1.0, 4.5, at.y + 1.0),
        |c| {
            let d = Vec2::new(c.x - at.x, c.z - at.y);
            let m = d.x.abs().max(d.y.abs());
            let side = d.x.abs().min(d.y.abs());
            Some(match c.y {
                y if y < 0.5 => p.gunmetal,
                y if y < 0.75 => p.neon_cyan,
                y if y < 1.0 => p.gunmetal,
                y if y < 3.8 => {
                    if m > 0.75 && side < 0.6 && y > 1.25 && y < 3.55 {
                        p.screen
                    } else if m > 0.75 && side < 0.85 {
                        p.chrome
                    } else if m <= 0.75 {
                        p.gunmetal
                    } else {
                        return None;
                    }
                }
                y if y < 4.25 => p.neon_cyan,
                _ => {
                    if m < 0.5 {
                        p.gunmetal
                    } else {
                        return None;
                    }
                }
            })
        },
    );
    let center = Vec3::new(at.x, 5.9, at.y);
    let rings = [
        Quat::IDENTITY,
        Quat::from_rotation_x(PI / 2.0),
        Quat::from_rotation_z(0.41) * Quat::from_rotation_x(PI / 2.0 + 0.3),
    ];
    grid.shape(center - Vec3::splat(1.6), center + Vec3::splat(1.6), |c| {
        let d = c - center;
        let r = d.length();
        if r < 0.38 {
            return Some(p.neon_magenta);
        }
        for (k, turn) in rings.iter().enumerate() {
            let l = turn.inverse() * d;
            let off = Vec2::new(Vec2::new(l.x, l.z).length() - 1.25, l.y).length();
            if off < 0.13 {
                return Some(if k == 2 { p.neon_magenta } else { p.neon_cyan });
            }
        }
        // A shell of glass, the globe itself.
        ((r - 1.5).abs() < 0.13).then_some(p.glass_cyan)
    });
}

/// Lamps hanging from `top` (metres up) at `at`: two rings of neon, cyan over magenta, on thin
/// steel cables, a white disc of light under them.
pub fn chandelier(grid: &mut Grid, p: &Paints, at: Vec2, top: f32) {
    let low = top - 4.5;
    let center = Vec3::new(at.x, low, at.y);
    grid.shape(
        center - Vec3::new(2.2, 0.8, 2.2),
        Vec3::new(at.x + 2.2, top, at.y + 2.2),
        |c| {
            let d = c - center;
            let r = Vec2::new(d.x, d.z).length();
            let a = d.z.atan2(d.x);
            // Three cables up to the roof from the outer ring.
            let cable = (a / TAU * 3.0).rem_euclid(1.0);
            if (r - 1.9).abs() < 0.13 && !(0.02..=0.98).contains(&cable) && d.y > 0.0 {
                return Some(p.steel);
            }
            for (ring, y, paint) in [(1.9, 0.0, p.neon_cyan), (1.2, -0.6, p.neon_magenta)] {
                if (r - ring).abs() < 0.13 && (d.y - y).abs() < 0.13 {
                    return Some(paint);
                }
                let spoke = (a / TAU * 3.0).rem_euclid(1.0);
                if r < ring && !(0.02..=0.98).contains(&spoke) && (d.y - y).abs() < 0.1 {
                    return Some(p.steel);
                }
            }
            (r < 0.6 && (d.y + 0.6).abs() < 0.13).then_some(p.light)
        },
    );
}

/// A hologram on its pedestal: a figure of cyan light holding up a sphere, a ring of magenta
/// behind its head, on a gunmetal plinth ringed with light. `scale` 1 is 2.4 m from foot to
/// sphere; the plinth is `plinth` metres.
pub fn statue(grid: &mut Grid, p: &Paints, at: Vec2, scale: f32, plinth: f32, facing: Vec2) {
    let s = scale;
    let half = 0.95 * s;
    grid.shape(
        Vec3::new(at.x - half - 0.25, 0.0, at.y - half - 0.25),
        Vec3::new(at.x + half + 0.25, plinth, at.y + half + 0.25),
        |c| {
            let d = Vec2::new(c.x - at.x, c.z - at.y);
            let m = d.length();
            let top = plinth - c.y;
            if m >= half {
                return None;
            }
            Some(if top < 0.25 {
                if m > half - 0.3 {
                    p.neon_cyan
                } else {
                    p.chrome
                }
            } else if m > half - 0.25 && ((c.y / 0.5).fract() < 0.25) {
                p.neon_cyan
            } else {
                p.gunmetal
            })
        },
    );
    // The figure, in its own frame: y up from the plinth's top, z toward where it looks.
    let base = Vec3::new(at.x, plinth, at.y);
    let forward = facing.normalize_or(Vec2::Y);
    let side = Vec2::new(-forward.y, forward.x);
    let local = |c: Vec3| {
        let d = Vec2::new(c.x - base.x, c.z - base.z);
        Vec3::new(d.dot(side), c.y - base.y, d.dot(forward)) / s
    };
    let segment = |q: Vec3, a: Vec3, b: Vec3| {
        let ab = b - a;
        let t = ((q - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        q.distance(a + ab * t)
    };
    grid.shape(
        base - Vec3::new(1.2 * s, 0.0, 1.2 * s),
        base + Vec3::new(1.2 * s, 2.7 * s, 1.2 * s),
        |c| {
            let q = local(c);
            // The sphere it holds up, and the arms raised to it.
            let orb = Vec3::new(0.0, 2.3, 0.15);
            if q.distance(orb) < 0.22 {
                return Some(p.neon_magenta);
            }
            for x in [-1.0f32, 1.0] {
                let shoulder = Vec3::new(0.2 * x, 1.45, 0.0);
                let hand = Vec3::new(0.12 * x, 2.1, 0.12);
                if segment(q, shoulder, hand) < 0.075 {
                    return Some(p.glass_cyan);
                }
            }
            // A ring behind the head.
            let halo = Vec3::new(0.0, 1.7, -0.18);
            let hd = q - halo;
            if hd.z.abs() < 0.05 && (Vec2::new(hd.x, hd.y).length() - 0.3).abs() < 0.05 {
                return Some(p.neon_magenta);
            }
            // Head, shoulders, the long coat falling to the feet, scan lines across it.
            if q.distance(Vec3::new(0.0, 1.68, 0.02)) < 0.14 {
                return Some(p.glass_cyan);
            }
            if q.y < 1.52 && q.y > 0.0 {
                let t = q.y / 1.52;
                let rx = 0.3 - 0.08 * t + 0.08 * (1.0 - t).powi(3);
                let rz = 0.2 - 0.04 * t + 0.08 * (1.0 - t).powi(3);
                if (q.x / rx).powi(2) + (q.z / rz).powi(2) < 1.0 {
                    return Some(if (q.y * 12.0).fract() < 0.12 {
                        p.neon_cyan
                    } else {
                        p.glass_cyan
                    });
                }
            }
            None
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::starter::paint;

    #[test]
    fn the_starter_ship_names_the_paints_by_their_place() {
        let mut grid = Grid::new(0.25);
        let p = Paints::new(&mut grid);
        assert_eq!(grid.paint_count(), 37, "36 paints, each its own, after air");
        assert_eq!(p.panel, paint::PANEL);
        assert_eq!(p.seam, paint::SEAM);
        assert_eq!(p.gunmetal, paint::GUNMETAL);
        assert_eq!(p.chrome, paint::CHROME);
        assert_eq!(p.deep_blue, paint::DEEP_BLUE);
        assert_eq!(p.neon_cyan, paint::NEON_CYAN);
        assert_eq!(p.neon_magenta, paint::NEON_MAGENTA);
        assert_eq!(p.red_light, paint::RED_LIGHT);
        assert_eq!(p.glass_cyan, paint::GLASS_CYAN);
    }
}
