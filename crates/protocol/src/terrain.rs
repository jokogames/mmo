//! The ground of a planet or a moon: its height in every direction, from the seed alone, the same
//! on every machine: nothing of it is stored or sent. The client draws it, the server lands ships
//! on it.
//!
//! Heights come from gradient noise summed over octaves (fractal noise): broad continents, ridged
//! mountain ranges where the land rises, hills and finer relief on top, down to boulders. A viable
//! world has seas: below the sea's level the ground shown is the water's surface.
//!
//! It is made of voxels: the body is a cube blown up into a sphere, each face a square grid of
//! columns, [`CHUNK`] times a power of two along a side. At the finest level a block is about
//! [`BLOCK`] wide and exactly that high: what one walks on ([`Terrain::top`]). Each level above
//! has blocks twice as big, for what is seen from farther: from space a whole world is a few
//! thousand blocks.

use crate::moons::Moon;
use crate::orbit::V3;
use crate::{Planet, PlanetKind};

/// A block's height at the finest level, metres (its width is about the same).
pub const BLOCK: f64 = 0.5;
/// Columns along a chunk's side.
pub const CHUNK: u32 = 32;

/// The ground of one planet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Terrain {
    pub seed: u64,
    pub kind: PlanetKind,
    /// The mean radius the heights are measured from, metres.
    pub radius: f64,
    /// How high the ground can rise above the mean radius, metres; seas are at zero.
    pub relief: f64,
    pub ocean: bool,
    /// Its mean colour, linear RGB.
    pub tint: [f32; 3],
}

/// The faces of the cube: outward normal, then the two axes across it (their cross product is the
/// normal, so triangles laid along them face out).
const FACES: [(V3, V3, V3); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
];

/// The direction from a body's centre through a point of a face, `s` and `t` from -1 to 1 across
/// it (they may stray a little past its edges). Warped so that the blocks are of about the same
/// size all over the sphere, not crowded at the cube's corners.
pub fn face_direction(face: u8, s: f64, t: f64) -> V3 {
    let (n, u, v) = FACES[face as usize % 6];
    let warp = |a: f64| (a * std::f64::consts::FRAC_PI_4).tan();
    let (a, b) = (warp(s), warp(t));
    unit([0, 1, 2].map(|k| n[k] + u[k] * a + v[k] * b))
}

/// The face a direction goes through, and where across it, from -1 to 1.
pub fn face_of(dir: V3) -> (u8, f64, f64) {
    let dot = |a: V3| a[0] * dir[0] + a[1] * dir[1] + a[2] * dir[2];
    let (face, (n, u, v)) = (0u8..)
        .zip(FACES)
        .max_by(|a, b| dot(a.1.0).total_cmp(&dot(b.1.0)))
        .expect("a cube has six faces");
    let across = |axis| (dot(axis) / dot(n)).atan() / std::f64::consts::FRAC_PI_4;
    (face, across(u), across(v))
}

fn unit(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / l)
}

impl Terrain {
    /// The ground of a planet. A gas giant's is its clouds, smooth: nobody lands there.
    pub fn of(planet: &Planet) -> Self {
        let (relief, ocean) = match planet.kind {
            PlanetKind::GasGiant => (0.0, false),
            PlanetKind::Viable => (8_000.0, true),
            PlanetKind::Rocky => (9_000.0, false),
            PlanetKind::Molten => (5_000.0, false),
            PlanetKind::Ice => (4_000.0, false),
        };
        Self {
            seed: planet.seed,
            kind: planet.kind,
            radius: planet.radius,
            relief,
            ocean,
            tint: planet.color,
        }
    }

    /// The ground of a moon.
    pub fn of_moon(index: usize, moon: &Moon) -> Self {
        Self {
            seed: 0x3007_0000 + index as u64 * 977,
            kind: PlanetKind::Rocky,
            radius: moon.radius,
            relief: (moon.radius * 0.004).clamp(400.0, 6_000.0),
            ocean: false,
            tint: moon.color,
        }
    }

    /// Whether one can land there: on solid ground, and wide enough to look flat underfoot.
    pub fn landable(&self) -> bool {
        self.kind != PlanetKind::GasGiant && self.radius >= 200_000.0
    }

    /// The finest level of its blocks: level 0 is [`CHUNK`] columns across a whole face, each
    /// level has twice as many.
    pub fn deepest(&self) -> u8 {
        let face = self.radius * std::f64::consts::FRAC_PI_2;
        (face / (f64::from(CHUNK) * BLOCK))
            .log2()
            .round()
            .clamp(0.0, 24.0) as u8
    }

    /// Columns along a face's side at a level.
    pub fn columns(level: u8) -> u32 {
        CHUNK << level
    }

    /// How high a block is at a level, metres.
    pub fn block(&self, level: u8) -> f64 {
        BLOCK * (1u64 << (self.deepest() - level.min(self.deepest()))) as f64
    }

    /// A column of a level: the direction of its middle, how high its top is above the mean
    /// radius, and the height of the ground it was made from (below zero under a sea).
    pub fn column(&self, level: u8, face: u8, i: i64, j: i64) -> (V3, f64, f64) {
        let n = f64::from(Self::columns(level));
        let across = |k: i64| (k as f64 + 0.5) / n * 2.0 - 1.0;
        let dir = face_direction(face, across(i), across(j));
        let block = self.block(level);
        let ground = self.elevation_at(dir, block);
        let top = (ground / block).round() * block;
        (dir, if self.ocean { top.max(0.0) } else { top }, ground)
    }

    /// The column of the finest level under a direction.
    pub fn cell_of(&self, dir: V3) -> (u8, [u32; 2]) {
        let n = Self::columns(self.deepest());
        let (face, s, t) = face_of(dir);
        let cell = |a: f64| (((a + 1.0) * 0.5 * f64::from(n)) as u32).min(n - 1);
        (face, [cell(s), cell(t)])
    }

    /// How high what one stands on is there, above the mean radius: the top of the block.
    pub fn top(&self, dir: V3) -> f64 {
        let (face, [i, j]) = self.cell_of(dir);
        self.column(self.deepest(), face, i64::from(i), i64::from(j))
            .1
    }

    /// The height above the mean radius of what is underfoot in direction `dir` (a unit vector in
    /// the planet's own frame, turning with it): the ground, or the sea's surface over it.
    pub fn height(&self, dir: V3) -> f64 {
        let ground = self.elevation(dir);
        if self.ocean { ground.max(0.0) } else { ground }
    }

    /// The height of the rock itself, under the sea too, metres above the mean radius.
    pub fn elevation(&self, dir: V3) -> f64 {
        self.elevation_at(dir, 0.0)
    }

    /// The same, leaving out what is too fine to show in blocks `cell` metres wide: with the
    /// hollows the caves sink into (`caves.rs`), which show in blocks of a few metres.
    pub fn elevation_at(&self, dir: V3, cell: f64) -> f64 {
        let bare = self.bare_elevation_at(dir, cell);
        let bare = if cell <= 130.0 {
            crate::town::level(self, dir, bare)
        } else {
            bare
        };
        if cell <= 8.0 {
            bare + crate::caves::dip(self, dir)
        } else {
            bare
        }
    }

    /// The height of the rock with no cave sunk in it.
    pub fn bare_elevation(&self, dir: V3) -> f64 {
        self.bare_elevation_at(dir, 0.0)
    }

    fn bare_elevation_at(&self, dir: V3, cell: f64) -> f64 {
        if self.kind == PlanetKind::GasGiant {
            return 0.0;
        }
        let s = self.seed;
        let p = [dir[0] * 1.6, dir[1] * 1.6, dir[2] * 1.6];
        let at = |k: f64| [p[0] * k, p[1] * k, p[2] * k];
        // The octaves of a noise, its first one `k` waves to the radius or so, that show.
        let keep = |k: f64, octaves: u32| {
            let waves = self.radius / (1.6 * k * cell.max(1e-3));
            ((waves.max(1.0).ln() / 2.03f64.ln()) as u32 + 1).min(octaves)
        };
        let continents = fbm(s, p, 7, keep(1.0, 7));
        let ridges = ridged(s.wrapping_add(101), at(2.5), 12, keep(2.5, 12));
        let hills = fbm(s.wrapping_add(202), at(12.0), 8, keep(12.0, 8));
        let detail = fbm(s.wrapping_add(303), at(60.0), 7, keep(60.0, 7));
        let e = match self.kind {
            PlanetKind::Viable => {
                let land = continents + 0.04;
                let inland = smoothstep(0.0, 0.22, land);
                land * 0.45
                    + ridges * ridges * inland * 0.8
                    + (hills * 0.08 + detail * 0.025) * inland.max(0.15)
            }
            PlanetKind::Rocky => {
                let highlands = smoothstep(-0.25, 0.3, continents);
                continents * 0.35 + ridges * ridges * highlands * 0.6 + hills * 0.1 + detail * 0.03
            }
            PlanetKind::Molten => continents * 0.5 + ridges * 0.35 + hills * 0.1 + detail * 0.04,
            PlanetKind::Ice => continents * 0.5 + hills * 0.25 + detail * 0.05,
            PlanetKind::GasGiant => 0.0,
        };
        let e = e.clamp(-1.0, 1.0) * self.relief;
        let e = e + self.landforms(dir, e, cell);
        e + self.underfoot(dir, e, cell)
    }

    /// How strong its landforms are, 1 on a world the size of ours: a small moon's are lower.
    fn vigour(&self) -> f64 {
        (self.relief / 8_000.0).clamp(0.15, 1.1)
    }

    /// What makes a landscape, from tens of kilometres down to a few hundred metres: ranges and
    /// their peaks, canyons, plateaus in steps, dunes, craters where no sea washes them away. Each
    /// in regions of its own, with plains between them.
    fn landforms(&self, dir: V3, elevation: f64, cell: f64) -> f64 {
        if cell > 12_000.0 {
            return 0.0;
        }
        let s = self.seed.wrapping_add(700);
        let at = |wave: f64| dir.map(|c| c * self.radius / wave);
        let shows = |wave: f64| wave > cell * 2.0;
        let region = |k: u64, wave: f64, low: f64, high: f64| {
            smoothstep(low, high, noise(s.wrapping_add(k), at(wave)))
        };
        // The octaves of a landform that show.
        let keep = |wave: f64, octaves: u32| {
            ((wave / (2.0 * cell.max(0.1))).max(1.0).log2() as u32 + 1).min(octaves)
        };
        let mut sum = 0.0;

        // Ranges, jagged peaks on them.
        let high = region(1, 210_000.0, -0.12, 0.22);
        if high > 0.0 && shows(24_000.0) {
            let crest = ridged(s.wrapping_add(10), at(24_000.0), 5, keep(24_000.0, 5));
            sum += high * (crest * crest * 2_900.0 - 350.0);
        }
        // Lone massifs in the plains.
        let lone = region(2, 38_000.0, 0.22, 0.5);
        if lone > 0.0 && shows(5_200.0) {
            let crest = ridged(s.wrapping_add(20), at(5_200.0), 5, keep(5_200.0, 5));
            sum += lone * crest * crest * 900.0;
        }
        // Plateaus: rises cut in steps, a cliff between two.
        let steps = region(3, 90_000.0, 0.02, 0.2);
        if steps > 0.0 && shows(6_400.0) {
            let rise = fbm(s.wrapping_add(30), at(6_400.0), 4, keep(6_400.0, 4)) * 5.0 + 2.5;
            let step = rise.floor();
            sum += steps * (step + smoothstep(0.62, 0.9, rise - step) - 2.5) * 115.0;
        }
        // Canyons: where a noise crosses zero, their walls steep and their floor flat.
        let cut = region(4, 120_000.0, -0.05, 0.12);
        if cut > 0.0 && shows(2_400.0) {
            let bend = noise(s.wrapping_add(41), at(3_100.0)) * 0.05;
            let off = (noise(s.wrapping_add(40), at(17_000.0)) + bend).abs();
            sum -= cut * (1.0 - smoothstep(0.018, 0.062, off)) * 430.0;
        }
        // Hills everywhere, dunes in places.
        if shows(1_700.0) {
            sum += fbm(s.wrapping_add(50), at(1_700.0), 3, keep(1_700.0, 3))
                * (70.0 + 150.0 * region(5, 60_000.0, -0.2, 0.3));
        }
        let sand = region(6, 45_000.0, 0.12, 0.3);
        if sand > 0.0 && shows(260.0) {
            let long = dir.map(|c| c * self.radius / 260.0);
            let wave = noise(s.wrapping_add(60), [long[0], long[1] * 3.0, long[2]]);
            sum += sand * (1.0 - wave.abs() * 2.0).max(0.0) * 16.0;
        }
        if !self.ocean {
            for (k, wide) in [52_000.0, 11_000.0, 2_300.0, 420.0].into_iter().enumerate() {
                if shows(wide * 0.3) {
                    sum += crater(s.wrapping_add(80 + k as u64), at(wide)) * wide * 0.055;
                }
            }
            return sum * self.vigour();
        }
        // Down to the beaches; canyons never under the sea.
        let inland = smoothstep(10.0, 500.0, elevation);
        (sum * self.vigour() * inland).max(-elevation.max(0.0) * 0.8)
    }

    /// What a person sees of the ground around them: rises of a few metres over tens or hundreds
    /// of them, and boulders; gentle in places, rough in others.
    fn underfoot(&self, dir: V3, elevation: f64, cell: f64) -> f64 {
        if cell > 200.0 {
            return 0.0;
        }
        let s = self.seed;
        let at = |wave: f64| dir.map(|c| c * self.radius / wave);
        let rough = smoothstep(-0.25, 0.35, noise(s.wrapping_add(404), at(7_000.0)));
        let mut sum = 0.0;
        for (k, (wave, high)) in [(430.0, 13.0), (190.0, 5.5), (84.0, 2.2), (37.0, 0.9)]
            .into_iter()
            .enumerate()
        {
            if wave > cell * 2.0 {
                sum += noise(s.wrapping_add(410 + k as u64), at(wave)) * high;
            }
        }
        sum *= 0.3 + 0.9 * rough;
        if cell < 8.0 {
            let boulder = noise(s.wrapping_add(420), at(15.0)) - 0.52 + 0.08 * rough;
            sum += (boulder * 16.0).max(0.0);
        }
        if self.ocean {
            // Down to the beaches, and none under the sea.
            sum * smoothstep(2.0, 40.0, elevation)
        } else {
            sum
        }
    }

    /// No ground rises higher than this above the mean radius, metres.
    pub fn max_height(&self) -> f64 {
        if self.kind == PlanetKind::GasGiant {
            0.0
        } else {
            self.relief + 5_200.0 * self.vigour() + 45.0
        }
    }
}

fn smoothstep(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Craters of one size class, one at most in each cell of a lattice, whole within it: how high the
/// ground is there for a crater one cell wide, about -1 in its bowl, its rim above 0.
fn crater(seed: u64, p: V3) -> f64 {
    let cell = p.map(f64::floor);
    let h = hash(seed, cell[0] as i64, cell[1] as i64, cell[2] as i64);
    if h & 3 == 0 {
        return 0.0;
    }
    let part = |shift: u32| ((h >> shift) & 0x3FF) as f64 / 1_023.0;
    let radius = 0.12 + 0.3 * part(8) * part(18);
    let place = |k: usize| radius + (1.0 - 2.0 * radius) * part(28 + 10 * k as u32);
    let off = [0, 1, 2].map(|k| p[k] - cell[k] - place(k));
    let d = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() / radius;
    if d >= 1.0 {
        return 0.0;
    }
    // A flat floor, a wall up to the rim at 0.7, then down to the ground around.
    let bowl = -1.0 + 1.35 * smoothstep(0.3, 0.7, d);
    let shape = if d < 0.7 {
        bowl
    } else {
        0.35 * (1.0 - smoothstep(0.7, 1.0, d))
    };
    shape * radius * 2.4
}

/// A well-mixed 64-bit hash of a lattice corner.
fn hash(seed: u64, x: i64, y: i64, z: i64) -> u64 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^ (h >> 33)
}

/// The gradient at a corner, one of the twelve edges of a cube, dotted with the offset to it.
fn gradient(h: u64, x: f64, y: f64, z: f64) -> f64 {
    match h % 12 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        _ => -y - z,
    }
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Gradient noise (Perlin's), about -1 to 1, smooth everywhere.
pub fn noise(seed: u64, p: V3) -> f64 {
    let cell = [p[0].floor(), p[1].floor(), p[2].floor()];
    let (x, y, z) = (p[0] - cell[0], p[1] - cell[1], p[2] - cell[2]);
    let (i, j, k) = (cell[0] as i64, cell[1] as i64, cell[2] as i64);
    let corner = |a: i64, b: i64, c: i64| {
        gradient(
            hash(seed, i + a, j + b, k + c),
            x - a as f64,
            y - b as f64,
            z - c as f64,
        )
    };
    let (u, v, w) = (fade(x), fade(y), fade(z));
    lerp(
        lerp(
            lerp(corner(0, 0, 0), corner(1, 0, 0), u),
            lerp(corner(0, 1, 0), corner(1, 1, 0), u),
            v,
        ),
        lerp(
            lerp(corner(0, 0, 1), corner(1, 0, 1), u),
            lerp(corner(0, 1, 1), corner(1, 1, 1), u),
            v,
        ),
        w,
    )
}

/// Octaves of noise, each twice as fine and half as strong: about -1 to 1. Only the first `keep`
/// of them are added.
fn fbm(seed: u64, p: V3, octaves: u32, keep: u32) -> f64 {
    let (mut sum, mut amplitude, mut frequency, mut total) = (0.0, 1.0, 1.0, 0.0);
    for octave in 0..octaves {
        let q = [p[0] * frequency, p[1] * frequency, p[2] * frequency];
        if octave < keep {
            sum += noise(seed.wrapping_add(octave as u64), q) * amplitude;
        }
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2.03;
    }
    sum / total
}

/// Ridged noise: sharp crests where the noise crosses zero, each octave weighted by the one
/// before so the ridges carry their own finer ridges. 0 to 1.
fn ridged(seed: u64, p: V3, octaves: u32, keep: u32) -> f64 {
    let (mut sum, mut amplitude, mut frequency, mut total, mut weight) =
        (0.0, 1.0, 1.0, 0.0, 1.0_f64);
    for octave in 0..octaves {
        let q = [p[0] * frequency, p[1] * frequency, p[2] * frequency];
        if octave < keep {
            let crest = 1.0 - noise(seed.wrapping_add(octave as u64), q).abs();
            let crest = crest * crest * weight;
            weight = (crest * 1.6).clamp(0.0, 1.0);
            sum += crest * amplitude;
        } else {
            // About what it would have added.
            sum += 0.45 * weight * amplitude;
            weight *= 0.7;
        }
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2.03;
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procgen::home_system;

    #[test]
    fn landscapes_have_relief_that_shows_from_the_ground() {
        for terrain in [
            Terrain::of(&crate::nav::proxima().planets[1]),
            Terrain::of(&crate::sol::sol().planets[crate::nav::MARS]),
        ] {
            // How much the ground rises and falls within six kilometres.
            let mut rises: Vec<f64> = directions(300)
                .map(|dir| {
                    let highs = (0..40).map(|k| {
                        let a = k as f64 * 2.399_963;
                        let r = 6_000.0 * (k as f64 / 40.0).sqrt() / terrain.radius;
                        let near = unit([dir[0] + r * a.cos(), dir[1] + r * a.sin(), dir[2]]);
                        terrain.height(near)
                    });
                    let (low, high) =
                        highs.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
                    high - low
                })
                .collect();
            rises.sort_by(f64::total_cmp);
            println!("{:?}", [rises[30], rises[150], rises[270], rises[299]]);
            assert!(rises[150] > 350.0, "half of it is flat: {}", rises[150]);
            assert!(rises[270] > 900.0, "{}", rises[270]);
            assert!(rises[15] < 350.0, "plains too: {}", rises[15]);
        }
    }

    fn directions(n: usize) -> impl Iterator<Item = V3> {
        // A Fibonacci sphere: evenly spread directions.
        let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
        (0..n).map(move |i| {
            let y = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
            let r = (1.0 - y * y).sqrt();
            let a = golden * i as f64;
            [r * a.cos(), y, r * a.sin()]
        })
    }

    #[test]
    fn the_same_seed_gives_the_same_ground() {
        let system = home_system(1234, 0);
        let again = home_system(1234, 0);
        for (planet, twin) in system.planets.iter().zip(&again.planets) {
            let (a, b) = (Terrain::of(planet), Terrain::of(twin));
            for dir in directions(50) {
                assert_eq!(a.height(dir), b.height(dir));
            }
        }
        assert_ne!(system.planets[0].seed, system.planets[1].seed);
    }

    #[test]
    fn the_ground_stays_within_its_relief_and_is_smooth() {
        let system = home_system(1234, 0);
        for planet in &system.planets {
            let terrain = Terrain::of(planet);
            for dir in directions(2_000) {
                let h = terrain.height(dir);
                assert!(h.abs() <= terrain.max_height(), "{h}");
                // A step of about ten metres on the ground changes the height by far less than a
                // cliff would: no tears.
                let step = 10.0 / terrain.radius;
                let near = [dir[0] + step, dir[1], dir[2]];
                let len = (near[0] * near[0] + near[1] * near[1] + near[2] * near[2]).sqrt();
                let near = [near[0] / len, near[1] / len, near[2] / len];
                assert!((terrain.height(near) - h).abs() < 50.0, "{}", planet.name);
            }
        }
    }

    #[test]
    fn a_direction_finds_its_column_again() {
        for dir in directions(500) {
            let (face, s, t) = face_of(dir);
            let back = face_direction(face, s, t);
            assert!((0..3).all(|k| (back[k] - dir[k]).abs() < 1e-12));
        }
        let terrain = Terrain::of(&crate::nav::proxima().planets[1]);
        let deepest = terrain.deepest();
        for dir in directions(200) {
            let (face, [i, j]) = terrain.cell_of(dir);
            let (middle, top, _) = terrain.column(deepest, face, i.into(), j.into());
            assert_eq!(terrain.cell_of(middle), (face, [i, j]));
            assert_eq!(terrain.top(dir), top);
            // Whole blocks, each about as wide as it is high.
            assert_eq!((top / BLOCK).fract(), 0.0);
            let (next, _, _) = terrain.column(deepest, face, i64::from(i) + 1, j.into());
            let wide = (0..3)
                .map(|k| (next[k] - middle[k]).powi(2))
                .sum::<f64>()
                .sqrt()
                * terrain.radius;
            assert!((0.3..0.95).contains(&wide), "{wide}");
        }
    }

    #[test]
    fn coarse_blocks_follow_the_ground() {
        let terrain = Terrain::of(&crate::nav::proxima().planets[1]);
        let deepest = terrain.deepest();
        for dir in directions(300) {
            let fine = terrain.top(dir);
            for level in [deepest - 2, deepest - 6] {
                let n = f64::from(Terrain::columns(level));
                let (face, s, t) = face_of(dir);
                let cell = |a: f64| ((a + 1.0) * 0.5 * n) as i64;
                let (_, top, _) = terrain.column(level, face, cell(s), cell(t));
                let block = terrain.block(level);
                assert!(
                    (top - fine).abs() < block * 2.0 + 12.0,
                    "{level} {top} {fine}"
                );
            }
        }
    }

    #[test]
    fn a_viable_world_has_seas_and_land_and_mountains() {
        for index in 0..6 {
            let system = home_system(99, index);
            let planet = system
                .planets
                .iter()
                .find(|p| p.kind == PlanetKind::Viable)
                .unwrap();
            let terrain = Terrain::of(planet);
            let heights: Vec<f64> = directions(4_000).map(|d| terrain.elevation(d)).collect();
            let land = heights.iter().filter(|h| **h > 0.0).count() as f64 / heights.len() as f64;
            let high = heights.iter().cloned().fold(f64::MIN, f64::max);
            assert!((0.2..0.7).contains(&land), "land {land}");
            assert!(high > 2_000.0, "highest {high}");
            assert!(directions(500).all(|d| terrain.height(d) >= 0.0));
        }
    }
}
