//! The ship every player is given, waiting on a pad of the hangar: a shuttle of white panels with
//! a canopy of cyan glass, swept wings edged in magenta light, two engines glowing cyan, on four
//! skids. Its voxels are the same for everyone, so they are not sent: both sides draw them from
//! here.
//!
//! Voxels are a quarter of a metre; the ship's core (its piloting post) is at the origin and not
//! among them; its nose points along -z.

/// The station's paints, by their index (the order `Paints::new` lays them out in the game; it
/// never changes, as voxel edits are kept by index).
pub mod paint {
    pub const PANEL: u8 = 1;
    pub const SEAM: u8 = 2;
    pub const GUNMETAL: u8 = 3;
    pub const PALE: u8 = 6;
    pub const CHROME: u8 = 7;
    pub const STEEL: u8 = 8;
    pub const DARK_STEEL: u8 = 9;
    pub const TRIM: u8 = 12;
    pub const DEEP_BLUE: u8 = 16;
    pub const WHITE: u8 = 20;
    pub const LEAF: u8 = 21;
    pub const LEAF2: u8 = 22;
    pub const BARK: u8 = 23;
    pub const SOIL: u8 = 24;
    pub const NEON_CYAN: u8 = 25;
    pub const LIGHT: u8 = 26;
    pub const SCREEN: u8 = 28;
    pub const NEON_MAGENTA: u8 = 29;
    pub const NEON_GREEN: u8 = 30;
    pub const NEON_AMBER: u8 = 31;
    pub const RED_LIGHT: u8 = 32;
    pub const GLASS_CYAN: u8 = 34;
    pub const GLASS_TEAL: u8 = 36;
}

/// Voxels per metre.
const PER_M: f32 = 4.0;

/// The starter ship's voxels: where, and what.
pub fn starter_ship() -> Vec<([i32; 3], u8)> {
    let mut voxels = Vec::new();
    for z in -23..=22 {
        for y in -7..=6 {
            for x in -18..=18 {
                if [x, y, z] == [0, 0, 0] {
                    continue;
                }
                // The voxel's middle, in metres.
                let (px, py, pz) = (x as f32 / PER_M, y as f32 / PER_M, z as f32 / PER_M);
                if let Some(v) = voxel_at(px, py, pz) {
                    voxels.push(([x, y, z], v));
                }
            }
        }
    }
    voxels
}

fn voxel_at(x: f32, y: f32, z: f32) -> Option<u8> {
    use paint::*;
    // From the nose (0) to the tail (1).
    let t = (z + 5.75) / 11.25;
    let ax = x.abs();

    // The fuselage: an ellipse thickening from the nose, a little flattened.
    if (0.0..=1.0).contains(&t) {
        let half_w = (1.55 * t.sqrt()).max(0.3);
        let half_h = (0.95 * t.sqrt()).max(0.2);
        let r = (x / half_w).powi(2) + (y / half_h).powi(2);
        if r <= 1.0 {
            // The canopy, over the front third.
            if (-3.25..-0.5).contains(&z) && y > half_h * 0.3 && ax < half_w * 0.6 {
                return Some(GLASS_CYAN);
            }
            // A line of cyan light along each flank, at the waist.
            if y.abs() < 0.13 && r > 0.6 && t > 0.15 {
                return Some(NEON_CYAN);
            }
            // The belly dark, the panels white with a seam every metre and a half.
            if y < -half_h * 0.45 {
                return Some(GUNMETAL);
            }
            if ((z + 5.75) / 1.5).fract() < 0.12 {
                return Some(SEAM);
            }
            // A blue band round the nose.
            if t < 0.12 {
                return Some(DEEP_BLUE);
            }
            return Some(PANEL);
        }
    }

    // Swept wings, a quarter of a metre thick, under the waist.
    if (-1.25..4.75).contains(&z) && (-0.5..-0.25).contains(&y) {
        let span = 1.4 + (z + 1.25) * 0.45;
        if ax <= span {
            if ax > span - 0.3 {
                return Some(NEON_MAGENTA);
            }
            if (ax - 1.0).rem_euclid(1.25) < 0.2 {
                return Some(SEAM);
            }
            return Some(PANEL);
        }
    }
    // Fins at the wingtips' roots, up.
    if (3.0..5.0).contains(&z) && (ax - 1.15).abs() < 0.13 && (0.0..1.1).contains(&y) {
        let back = 1.1 - (z - 3.0) * 0.35;
        if y <= back.max(0.3) {
            return Some(if y > back - 0.3 { NEON_MAGENTA } else { CHROME });
        }
    }

    // Two engines either side of the tail, their exhausts glowing.
    let (ex, ey) = (ax - 1.45, y + 0.25);
    if (2.25..5.6).contains(&z) && ex * ex + ey * ey <= 0.36 {
        if z > 5.25 {
            return Some(NEON_CYAN);
        }
        return Some(if ex * ex + ey * ey > 0.2 {
            CHROME
        } else {
            GUNMETAL
        });
    }

    // Four skids down to the deck, and navigation lights under the wings.
    let leg = |lx: f32, lz: f32| (ax - lx).abs() < 0.13 && (z - lz).abs() < 0.13;
    if (-1.85..-0.5).contains(&y) && (leg(0.9, -2.5) || leg(1.2, 3.0)) {
        return Some(if y < -1.6 { CHROME } else { GUNMETAL });
    }
    if y < -0.5 && y > -0.75 && (z - 4.5).abs() < 0.13 && (ax - 3.2).abs() < 0.13 {
        return Some(RED_LIGHT);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ship_that_fits_its_pad() {
        let voxels = starter_ship();
        assert!(
            voxels.len() > 2_000 && voxels.len() < 12_000,
            "{}",
            voxels.len()
        );
        let lowest = voxels.iter().map(|(p, _)| p[1]).min().unwrap();
        let longest = voxels.iter().map(|(p, _)| p[2].abs()).max().unwrap();
        let widest = voxels.iter().map(|(p, _)| p[0].abs()).max().unwrap();
        // Its skids rest just over the deck from the pad's height; 11 m long, 8 m wide at most.
        let bottom = lowest as f32 / PER_M - 0.125 + crate::rules::PAD_HEIGHT;
        assert!((0.0..0.3).contains(&bottom), "{bottom}");
        assert!(longest as f32 / PER_M <= 5.75 && widest as f32 / PER_M <= 4.0);
        // Its core is inside it, not among its voxels.
        assert!(voxels.iter().all(|(p, _)| *p != [0, 0, 0]));
        assert!(voxels.iter().any(|(p, _)| *p == [0, 1, 0]));
    }
}
