//! The Milky Way beyond the catalogues: the hundreds of billions of stars nobody has listed, as a
//! model of the galaxy (an old bar and bulge, a thin and a thick disc, four spiral arms, and the
//! dust that darkens them), from which the sky's diffuse glow is worked out, from anywhere.
//!
//! Lengths are light years. The galactocentric frame has the centre at its origin, the Sun on its
//! -x axis [`SUN_FROM_CENTRE`] away and a little above the plane, z toward the galaxy's north
//! pole, y the way the Sun goes round.
//!
//! The light of the stars near enough to be catalogued is not counted twice: the glow is summed
//! only beyond [`CATALOGUED_LY`] of the viewer, where the catalogues thin out.

use crate::stars::LY_PER_PARSEC;

/// The Sun's distance from the galactic centre (GRAVITY 2019: 8.178 kpc).
pub const SUN_FROM_CENTRE: f64 = 8_178.0 * LY_PER_PARSEC;
/// How far above the galactic plane the Sun is (20.8 pc).
pub const SUN_ABOVE_PLANE: f64 = 20.8 * LY_PER_PARSEC;
/// Nearer than this, the stars are those of the catalogues.
pub const CATALOGUED_LY: f64 = 1_500.0;

/// From J2000 equatorial axes to the heliocentric galactic ones (x toward the centre, z toward the
/// north galactic pole): the IAU's rotation.
const EQUATORIAL_TO_GALACTIC: [[f64; 3]; 3] = [
    [-0.054_875_560_4, -0.873_437_090_2, -0.483_835_015_5],
    [0.494_109_427_9, -0.444_829_630_0, 0.746_982_244_5],
    [-0.867_666_149_0, -0.198_076_373_4, 0.455_983_776_2],
];

const OBLIQUITY_DEG: f64 = 23.439_29;

/// From the game's frame (see [`crate::stars`]) to J2000 equatorial axes.
pub fn game_to_equatorial(g: [f64; 3]) -> [f64; 3] {
    let e = OBLIQUITY_DEG.to_radians();
    let (xe, ye, ze) = (g[0], -g[2], g[1]);
    [xe, ye * e.cos() - ze * e.sin(), ye * e.sin() + ze * e.cos()]
}

/// From the game's frame, from the Sun, to the galactocentric frame.
pub fn game_to_galactocentric(g: [f64; 3]) -> [f64; 3] {
    let q = game_to_equatorial(g);
    let m = EQUATORIAL_TO_GALACTIC;
    let h = [0, 1, 2].map(|r| m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2]);
    [h[0] - SUN_FROM_CENTRE, h[1], h[2] + SUN_ABOVE_PLANE]
}

/// A direction of the game's frame turned into the galactocentric axes (no shift).
fn game_direction_to_galactic(g: [f64; 3]) -> [f64; 3] {
    let q = game_to_equatorial(g);
    let m = EQUATORIAL_TO_GALACTIC;
    [0, 1, 2].map(|r| m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2])
}

/// Galactic longitude and latitude (degrees) of a direction of the game's frame.
pub fn galactic_coordinates(g: [f64; 3]) -> (f64, f64) {
    let h = game_direction_to_galactic(g);
    let r = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt().max(1e-12);
    let l = h[1].atan2(h[0]).to_degrees().rem_euclid(360.0);
    (l, (h[2] / r).asin().to_degrees())
}

/// The light the galaxy's stars give out at a point (galactocentric), in three colours (blue,
/// green, red), in arbitrary units: young blue stars in the arms, old red ones in the bulge.
pub fn emission(p: [f64; 3]) -> [f64; 3] {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let z = p[2].abs();
    // The thin disc (scale length 2.6 kpc, height 300 pc) and the thick one (2 kpc, 900 pc), with
    // a hole in the middle where the bar has swept it.
    let hole = 1.0 - (-(r / 9_000.0).powi(2)).exp() * 0.8;
    let thin = (-r / 8_500.0 - z / 1_000.0).exp() * hole;
    let thick = 0.03 * (-r / 6_500.0 - z / 3_000.0).exp() * hole;
    let arms = arm_strength(p[0], p[1], r);
    // The bar, some 3 kpc long and tilted 27° from the Sun's line, and the bulge round it.
    let (c, s) = (27f64.to_radians().cos(), 27f64.to_radians().sin());
    let bx = p[0] * c + p[1] * s;
    let by = -p[0] * s + p[1] * c;
    let q2 = (bx / 5_000.0).powi(2) + (by / 2_000.0).powi(2) + (p[2] / 1_500.0).powi(2);
    let bar = (-0.5 * q2).exp() * BAR;
    // Star clouds: the arms' young stars gather in great clumps.
    let young = thin * arms * 1.6 * (0.4 + 1.2 * fractal(p, 1_500.0, 3));
    let old = thin * 0.7 + thick + bar;
    [
        young * 1.0 + old * 0.55,
        young * 0.85 + old * 0.8,
        young * 0.7 + old * 1.0,
    ]
}

/// How much more starlight the spiral arms hold there: four logarithmic arms, pitched 12°.
fn arm_strength(x: f64, y: f64, r: f64) -> f64 {
    if r < 100.0 {
        return 1.0;
    }
    let pitch = 12f64.to_radians();
    let theta = y.atan2(x);
    // Arm k passes where theta = ln(r / r0) / tan(pitch) + k π/2.
    let phase = (r / 7_000.0).ln() / pitch.tan() - theta;
    let near = (4.0 * phase).cos() * 0.5 + 0.5;
    1.0 + 2.5 * near.powi(6) * (1.0 - (-(r / 10_000.0).powi(2)).exp())
}

/// How much dust there is at a point (galactocentric): a disc thinner than the stars' (100 pc),
/// gathered on the arms' inner edges.
pub fn dust(p: [f64; 3]) -> f64 {
    let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
    let z = p[2].abs();
    let disc = (-(r - SUN_FROM_CENTRE) / 11_000.0 - z / 330.0).exp();
    // Clouds and lanes: most of the dust is gathered in clouds a few hundred light years wide.
    let clouds = fractal(p, 900.0, 5);
    let clumped = (clouds * 2.2 - 0.55).max(0.0).powf(1.6);
    disc * (0.4 + 0.6 * arm_strength(p[0], p[1], r) / 3.5) * clumped * 1.4
}

/// Smooth noise from 0 to 1 at a point, its features about `size` wide: the same everywhere and
/// for everyone.
fn noise(p: [f64; 3], size: f64) -> f64 {
    let q = p.map(|c| c / size);
    let cell = q.map(f64::floor);
    let f = [0, 1, 2].map(|k| {
        let t = q[k] - cell[k];
        t * t * (3.0 - 2.0 * t)
    });
    let corner = |dx: i64, dy: i64, dz: i64| {
        let mut h = (cell[0] as i64 + dx) as u64;
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (cell[1] as i64 + dy) as u64;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ (cell[2] as i64 + dz) as u64;
        h = (h ^ (h >> 31)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), f[0]);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), f[0]);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), f[0]);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), f[0]);
    lerp(lerp(x00, x10, f[1]), lerp(x01, x11, f[1]), f[2])
}

/// [`noise`] over `octaves`, each twice as fine and half as strong: from 0 to 1.
fn fractal(p: [f64; 3], size: f64, octaves: u32) -> f64 {
    let (mut sum, mut weight, mut total, mut size) = (0.0, 1.0, 0.0, size);
    for _ in 0..octaves {
        sum += noise(p, size) * weight;
        total += weight;
        weight *= 0.5;
        size *= 0.5;
    }
    sum / total
}

/// The glow of the uncatalogued galaxy seen from `viewer` (light years from the Sun, the game's
/// frame) along `direction` (a unit vector of the game's frame): blue, green, red.
pub fn glow(viewer: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let start = game_to_galactocentric(viewer);
    let way = game_direction_to_galactic(direction);
    // Steps growing with distance: fine near, coarse far.
    let mut light = [0.0; 3];
    let mut depth: f64 = 0.0;
    let mut s = 0.0;
    let mut step = 100.0;
    while s < 140_000.0 {
        let p = [0, 1, 2].map(|k| start[k] + way[k] * (s + step * 0.5));
        let d = dust(p) * step;
        if s >= CATALOGUED_LY {
            let e = emission(p);
            // Dust dims blue more than red.
            for (k, reddening) in [1.35, 1.0, 0.75].into_iter().enumerate() {
                light[k] += e[k] * step * (-depth * reddening).exp();
            }
        }
        depth += d * DUST_OPACITY;
        if depth > 30.0 {
            break;
        }
        s += step;
        step = (step * 1.1).min(2_500.0);
    }
    light
}

/// How bright the bar and bulge are, against the disc at the centre.
const BAR: f64 = 12.0;

/// How opaque the dust is, per light year at the density of the Sun's neighbourhood: about one
/// magnitude of extinction for every 3 000 light years in the plane.
const DUST_OPACITY: f64 = 1.0 / 3_000.0 / 0.47;

/// The glow over the whole sky from `viewer`, in a map of `width` by `height` (the game's frame:
/// u the longitude about +y from +x toward −z, v from +y down to −y), linear RGB, scaled so its
/// brightest is 1.
pub fn sky_map(viewer: [f64; 3], width: usize, height: usize) -> Vec<[f32; 3]> {
    let mut map = Vec::with_capacity(width * height);
    let mut brightest: f64 = 1e-12;
    for j in 0..height {
        let v = (j as f64 + 0.5) / height as f64;
        let lat = std::f64::consts::FRAC_PI_2 - v * std::f64::consts::PI;
        for i in 0..width {
            let u = (i as f64 + 0.5) / width as f64;
            let lon = u * std::f64::consts::TAU;
            let d = [lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin()];
            let [b, g, r] = glow(viewer, d);
            brightest = brightest.max(r.max(g).max(b));
            map.push([r, g, b]);
        }
    }
    map.into_iter()
        .map(|c| c.map(|x| (x / brightest) as f32))
        .collect()
}

/// Width and height of the map the game ships, seen from the Sun.
pub const MAP_WIDTH: usize = 512;
pub const MAP_HEIGHT: usize = 256;

/// A map of [`sky_map`] in bytes, three to a point: the square roots of its colours, so the faint
/// parts keep their shades.
pub fn encode_map(map: &[[f32; 3]]) -> Vec<u8> {
    map.iter()
        .flat_map(|c| c.map(|x| (x.max(0.0).sqrt() * 255.0).round().min(255.0) as u8))
        .collect()
}

/// The direction of the game's frame that a point of [`sky_map`] shows.
pub fn sky_map_direction(u: f64, v: f64) -> [f64; 3] {
    let lat = std::f64::consts::FRAC_PI_2 - v * std::f64::consts::PI;
    let lon = u * std::f64::consts::TAU;
    [lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(c: [f64; 3]) -> f64 {
        c[0] + c[1] + c[2]
    }

    /// A direction of the game's frame from galactic longitude and latitude.
    fn toward(l: f64, b: f64) -> [f64; 3] {
        let (l, b) = (l.to_radians(), b.to_radians());
        let h = [b.cos() * l.cos(), b.cos() * l.sin(), b.sin()];
        // Back from galactic to equatorial (the matrix is a rotation: its transpose).
        let m = EQUATORIAL_TO_GALACTIC;
        let q = [0, 1, 2].map(|c| m[0][c] * h[0] + m[1][c] * h[1] + m[2][c] * h[2]);
        crate::stars::equatorial_to_game(q)
    }

    #[test]
    fn the_galactic_frame_is_the_astronomers() {
        // Sagittarius A*: RA 266.4168°, Dec −29.0078°, at l ≈ 359.94°, b ≈ −0.05°.
        let d = crate::nav::sky_direction(266.4168, -29.0078);
        let (l, b) = galactic_coordinates(d);
        assert!(l > 359.8 || l < 0.2, "{l}");
        assert!(b.abs() < 0.2, "{b}");
        // The north galactic pole: RA 192.8595°, Dec 27.1283°.
        let (_, b) = galactic_coordinates(crate::nav::sky_direction(192.8595, 27.1283));
        assert!(b > 89.9, "{b}");
        // The Sun is where it should be.
        let sun = game_to_galactocentric([0.0; 3]);
        assert!((sun[0] + SUN_FROM_CENTRE).abs() < 1e-6 && sun[1].abs() < 1e-6);
        for (l, b) in [(30.0, 10.0), (200.0, -40.0)] {
            let (l2, b2) = galactic_coordinates(toward(l, b));
            assert!((l2 - l).abs() < 1e-6 && (b2 - b).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore]
    fn print_the_band() {
        for (l, b) in [
            (0.0, 0.0),
            (5.0, -4.0),
            (5.0, 4.0),
            (30.0, 0.0),
            (30.0, 3.0),
            (90.0, 0.0),
            (180.0, 0.0),
            (90.0, 45.0),
            (0.0, 90.0),
        ] {
            println!("l {l} b {b}: {:?}", glow([0.0; 3], toward(l, b)));
        }
        let t = std::time::Instant::now();
        let _ = sky_map([0.0; 3], MAP_WIDTH, MAP_HEIGHT);
        println!("a map in {:?}", t.elapsed());
    }

    #[test]
    fn the_milky_way_is_a_band_brightest_toward_the_centre() {
        let here = [0.0; 3];
        let centre = total(glow(here, toward(5.0, 4.0)));
        let anticentre = total(glow(here, toward(180.0, 0.0)));
        let pole = total(glow(here, toward(0.0, 90.0)));
        let off = total(glow(here, toward(90.0, 45.0)));
        assert!(centre > anticentre, "{centre} {anticentre}");
        assert!(anticentre > off * 1.5, "{anticentre} {off}");
        assert!(off > pole * 0.5);
        assert!(pole > 0.0);
        // The plane itself is darkened by dust: a little above it is brighter.
        let lane = total(glow(here, toward(30.0, 0.0)));
        let above = total(glow(here, toward(30.0, 3.0)));
        assert!(above > lane, "{above} {lane}");
    }

    #[test]
    fn the_map_covers_the_sky_and_is_scaled() {
        let map = sky_map([0.0; 3], 32, 16);
        assert_eq!(map.len(), 32 * 16);
        let top = map
            .iter()
            .map(|c| c[0].max(c[1]).max(c[2]))
            .fold(0.0, f32::max);
        assert!((top - 1.0).abs() < 1e-6);
        let d = sky_map_direction(0.25, 0.5);
        assert!((d[2] + 1.0).abs() < 1e-9);
    }
}
