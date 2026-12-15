//! What furnishes the station's rooms, in voxels: sofas, tables, consoles, racks, tanks,
//! holograms, plants, machines, screens, beds, the observatory's telescope. Each fills the ground
//! the plan gives it (`mmo_protocol::deck::footprint`), no more.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use mmo_protocol::deck::Tint;

use super::futurist::Paints;
use crate::voxel::{Grid, Voxel, hash};

/// A number for a voxel, the same each time, from its centre.
fn speck(c: Vec3, salt: u32) -> u32 {
    hash((c * 4.0).floor().as_ivec3(), salt)
}

fn neon(p: &Paints, tint: Tint) -> Voxel {
    match tint {
        Tint::Cyan => p.neon_cyan,
        Tint::Green => p.neon_green,
        Tint::Magenta => p.neon_magenta,
        Tint::Amber => p.neon_amber,
    }
}

fn glass(p: &Paints, tint: Tint) -> Voxel {
    match tint {
        Tint::Cyan => p.glass_cyan,
        Tint::Green => p.glass_teal,
        Tint::Magenta => p.glass_magenta,
        Tint::Amber => p.glass_violet,
    }
}

/// How far inside a box a point is, from its nearest side on x and on z.
fn inset(c: Vec3, min: Vec2, max: Vec2) -> Vec2 {
    Vec2::new(
        (c.x - min.x).min(max.x - c.x),
        (c.z - min.y).min(max.y - c.z),
    )
}

/// A box on the deck, from its ground and its height, each voxel asked what it is.
fn block(
    grid: &mut Grid,
    min: Vec2,
    max: Vec2,
    height: f32,
    what: impl FnMut(Vec3) -> Option<Voxel>,
) {
    grid.shape(
        Vec3::new(min.x, 0.0, min.y),
        Vec3::new(max.x, height, max.y),
        what,
    );
}

/// A sofa for two: a dark foot, a line of light, a plum seat, its back behind who sits in it.
pub fn sofa(grid: &mut Grid, p: &Paints, at: Vec2, facing: Vec2) {
    let side = facing.perp().abs();
    let half = facing.abs() * 0.5 + side * 1.25;
    block(grid, at - half, at + half, 1.0, |c| {
        let d = Vec2::new(c.x, c.z) - at;
        let (front, along) = (d.dot(facing), d.dot(side).abs());
        let (back, arm) = (front < -0.25, along > 1.0);
        match c.y {
            y if y < 0.25 => (front.abs() < 0.3 && along < 1.1).then_some(p.neon_magenta),
            y if y < 0.5 => Some(p.plum),
            y if y < 0.75 => (back || arm).then_some(if arm { p.carbon } else { p.plum }),
            _ => back.then_some(if arm { p.carbon } else { p.plum }),
        }
    });
}

/// A table on one foot, or a counter when it is high: solid, a line of light round it.
pub fn table(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2, height: f32) {
    let counter = height > 0.9;
    let mid = (min + max) / 2.0;
    block(grid, min, max, height + 0.25, |c| {
        let edge = inset(c, min, max);
        let e = edge.x.min(edge.y);
        if c.y > height {
            // Things left on it.
            let k = speck(c, 31);
            return (e > 0.25 && k.is_multiple_of(19)).then_some(match k % 4 {
                0 => p.screen,
                1 => p.white,
                2 => p.neon_green,
                _ => p.chrome,
            });
        }
        if c.y > height - 0.25 {
            return Some(if e < 0.25 { p.chrome } else { p.panel });
        }
        if counter {
            return Some(if c.y > height - 0.5 && e < 0.25 {
                p.neon_cyan
            } else if c.y < 0.25 {
                p.onyx
            } else {
                p.gunmetal
            });
        }
        ((c.x - mid.x).abs() < 0.3 && (c.z - mid.y).abs() < 0.3).then_some(p.gunmetal)
    });
}

/// A console: a low desk, its screen standing on its far side, toward `facing`.
pub fn console(grid: &mut Grid, p: &Paints, at: Vec2, facing: Vec2) {
    let side = facing.perp().abs();
    let half = facing.abs() * 0.5 + side;
    block(grid, at - half, at + half, 1.75, |c| {
        let d = Vec2::new(c.x, c.z) - at;
        let (front, along) = (d.dot(facing), d.dot(side).abs());
        match c.y {
            y if y < 0.25 => (along < 0.75).then_some(p.onyx),
            y if y < 0.75 => Some(if front > 0.25 { p.gunmetal } else { p.graphite }),
            y if y < 1.0 => Some(if front < 0.0 && speck(c, 5).is_multiple_of(3) {
                if speck(c, 6).is_multiple_of(2) {
                    p.neon_amber
                } else {
                    p.neon_cyan
                }
            } else {
                p.gunmetal
            }),
            y => (front > 0.25).then_some(if along > 0.75 || y > 1.5 {
                p.chrome
            } else {
                p.screen
            }),
        }
    });
}

/// A rack: shelves in a dark frame, specks of light on them.
pub fn rack(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2, height: f32, lit: Tint) {
    let glow = neon(p, lit);
    block(grid, min, max, height, |c| {
        let edge = inset(c, min, max);
        if c.y < 0.25 || c.y > height - 0.25 {
            return Some(p.gunmetal);
        }
        if edge.x < 0.25 && edge.y < 0.25 {
            return Some(p.chrome);
        }
        let shelf = ((c.y / 0.75).fract()) < 0.34;
        Some(if shelf {
            p.dark_steel
        } else {
            match speck(c, 11) % 9 {
                0 | 1 => glow,
                2 => p.panel,
                3 | 4 => p.graphite,
                _ => p.onyx,
            }
        })
    });
}

/// A glass column on a dark base, something glowing in it; the widest has a core of light.
pub fn tank(grid: &mut Grid, p: &Paints, at: Vec2, radius: f32, height: f32, tint: Tint) {
    let (glow, shell) = (neon(p, tint), glass(p, tint));
    let r = Vec2::splat(radius);
    let cap = height - 0.5;
    block(grid, at - r, at + r, height, |c| {
        let d = Vec2::new(c.x - at.x, c.z - at.y).length();
        if d > radius {
            return None;
        }
        let rim = d > radius - 0.3;
        if c.y < 0.5 || c.y > cap {
            return Some(if rim { p.chrome } else { p.gunmetal });
        }
        if c.y < 0.75 || c.y > cap - 0.25 {
            return Some(if rim { glow } else { p.gunmetal });
        }
        if radius >= 3.0 {
            // Bands of steel hold the great ones, and their core burns.
            if rim && (c.y / 3.0).fract() < 0.1 {
                return Some(p.steel);
            }
            let pinch = 0.9 + 0.35 * (c.y * 1.3).sin();
            if d < pinch {
                return Some(glow);
            }
        } else if !rim && speck(c, 17).is_multiple_of(7) {
            return Some(glow);
        }
        rim.then_some(shell)
    });
}

/// A hologram: over a round pedestal, a globe of light in meridians, a spiral galaxy within it
/// round a burning heart. The greatest one is torn: that is the Big Rip.
pub fn holo(grid: &mut Grid, p: &Paints, at: Vec2, radius: f32) {
    let foot = radius.min(2.0);
    let f = Vec2::splat(foot);
    block(grid, at - f, at + f, 0.75, |c| {
        let d = Vec2::new(c.x - at.x, c.z - at.y).length();
        (d < foot).then_some(if c.y > 0.5 && d > foot - 0.3 {
            p.neon_cyan
        } else if c.y > 0.5 {
            p.graphite
        } else {
            p.gunmetal
        })
    });
    let center = Vec3::new(at.x, 1.15 + radius, at.y);
    let torn = radius > 3.0;
    grid.shape(
        center - Vec3::splat(radius),
        center + Vec3::splat(radius),
        |c| {
            let d = c - center;
            let r = d.length();
            if r > radius {
                return None;
            }
            let turn = d.z.atan2(d.x);
            if r > radius - 0.26 {
                // Meridians and parallels; torn open on one side.
                if torn && (turn - 0.8 - 0.25 * (d.y * 1.7).sin()).abs() < 0.55 {
                    return None;
                }
                let around = (turn / TAU * 12.0).rem_euclid(1.0) * TAU * radius / 12.0;
                let up = (d.y / radius).clamp(-1.0, 1.0).asin() / PI * 6.0;
                let line = around < 0.26 || (up - up.round()).abs() < 0.1;
                return line.then_some(if torn { p.neon_magenta } else { p.glass_cyan });
            }
            if r < radius * 0.16 {
                return Some(p.neon_amber);
            }
            let flat = Vec2::new(d.x, d.z).length();
            if d.y.abs() < 0.13 && flat < radius * 0.8 {
                // Two arms winding out.
                let arm = (turn / PI - flat / radius * 2.4).rem_euclid(1.0);
                return (arm < 0.3).then_some(if speck(c, 3).is_multiple_of(4) {
                    p.light
                } else {
                    p.neon_cyan
                });
            }
            None
        },
    );
}

/// A bed of soil in a low box, plants of several heights, a few in flower.
pub fn plot(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2) {
    block(grid, min, max, 1.5, |c| {
        let edge = inset(c, min, max);
        let e = edge.x.min(edge.y);
        if c.y < 0.5 {
            return Some(if e < 0.25 {
                if c.y > 0.25 { p.panel } else { p.gunmetal }
            } else {
                p.soil
            });
        }
        if e < 0.25 {
            return None;
        }
        let k = speck(c.with_y(0.0), 23);
        let tall = 0.5 + (k % 4) as f32 * 0.25;
        if c.y > tall {
            return None;
        }
        Some(if c.y > tall - 0.25 && k.is_multiple_of(13) {
            if k.is_multiple_of(2) {
                p.neon_magenta
            } else {
                p.neon_amber
            }
        } else if k.is_multiple_of(3) {
            p.leaf2
        } else {
            p.leaf
        })
    });
}

/// A machine: a body of dark plates, vents, a line of amber, a lamp at its top's corner.
pub fn machine(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2, height: f32) {
    block(grid, min, max, height, |c| {
        let edge = inset(c, min, max);
        let e = edge.x.min(edge.y);
        if edge.x < 0.25 && edge.y < 0.25 {
            return Some(if c.y > height - 0.25 {
                p.neon_amber
            } else {
                p.steel
            });
        }
        if c.y > height - 0.25 {
            // Set back on top, a grating.
            return (e > 0.25).then_some(if speck(c, 2).is_multiple_of(2) {
                p.dark_steel
            } else {
                p.graphite
            });
        }
        let band = height * 0.6;
        Some(if (c.y - band).abs() < 0.13 {
            p.neon_amber
        } else if c.y < band && (c.y / 0.5).fract() < 0.5 && c.y > 0.5 {
            p.dark_steel
        } else if c.y < 0.25 {
            p.onyx
        } else {
            p.plate2
        })
    });
}

/// A great screen in a chrome frame, from a metre up, on a dark wall; stars and curves on it.
pub fn screen(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2, height: f32) {
    let along_x = max.x - min.x > max.y - min.y;
    block(grid, min, max, height, |c| {
        let (s, length) = if along_x {
            (c.x - min.x, max.x - min.x)
        } else {
            (c.z - min.y, max.y - min.y)
        };
        let edge = s.min(length - s).min(c.y - 1.0).min(height - c.y);
        if c.y < 1.0 {
            return Some(p.gunmetal);
        }
        if edge < 0.25 {
            return Some(p.chrome);
        }
        // A curve that climbs, faster and faster.
        let (u, v) = (s / length, (c.y - 1.0) / (height - 1.0));
        let curve = 0.15 + 0.75 * u.powi(4);
        Some(if (v - curve).abs() < 0.04 {
            p.neon_magenta
        } else if speck(c, 41).is_multiple_of(23) {
            p.light
        } else if (u * 8.0).fract() < 0.05 || (v * 4.0).fract() < 0.06 {
            p.screen
        } else {
            p.deep_blue
        })
    });
}

/// A hospital bed: a white mattress on a slim frame, a pillow, a line of light.
pub fn cot(grid: &mut Grid, p: &Paints, min: Vec2, max: Vec2) {
    block(grid, min, max, 1.0, |c| {
        let edge = inset(c, min, max);
        let pillow = c.z > max.y - 0.6 || c.z < min.y + 0.35;
        match c.y {
            y if y < 0.25 => (edge.x < 0.25 && edge.y < 0.25).then_some(p.steel),
            y if y < 0.5 => Some(if edge.x < 0.25 { p.neon_green } else { p.panel }),
            y if y < 0.75 => Some(p.white),
            _ => (pillow && edge.x > 0.25).then_some(p.pale),
        }
    });
}

/// The telescope: a turning base, a fork, a long tube raised toward the stars, its lens lit.
pub fn telescope(grid: &mut Grid, p: &Paints, at: Vec2) {
    let base = Vec2::splat(1.75);
    block(grid, at - base, at + base, 2.5, |c| {
        let d = Vec2::new(c.x - at.x, c.z - at.y);
        let r = d.length();
        match c.y {
            y if y < 0.5 => (r < 1.75).then_some(if r > 1.5 { p.neon_cyan } else { p.gunmetal }),
            y if y < 0.75 => (r < 1.4).then_some(p.chrome),
            _ => (d.x.abs() > 0.75 && d.x.abs() < 1.2 && d.y.abs() < 0.5).then_some(p.steel),
        }
    });
    let pivot = Vec3::new(at.x, 2.75, at.y);
    let along = Vec3::new(0.0, 0.8, -0.6);
    grid.shape(
        pivot - Vec3::new(1.0, 2.0, 5.5),
        pivot + Vec3::new(1.0, 6.5, 2.5),
        |c| {
            let d = c - pivot;
            let t = d.dot(along);
            let r = (d - along * t).length();
            if !(-1.8..6.5).contains(&t) {
                return None;
            }
            let wide = if t > 2.0 { 0.75 } else { 0.55 };
            (r < wide).then_some(if t > 6.2 {
                p.neon_cyan
            } else if (t / 2.0).rem_euclid(1.0) < 0.13 {
                p.chrome
            } else {
                p.panel
            })
        },
    );
}
