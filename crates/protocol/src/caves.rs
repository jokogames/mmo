//! Caves, and the ores in their walls: the same for the server, the game and the bots, from the
//! world's seed; nothing of them is stored but the ore taken out.
//!
//! The ground is cut into regions about two kilometres wide; many have a cave. A cave is a hill of
//! rock some eighty metres across over a hollow the ground sinks into, a dozen metres deep
//! ([`Terrain::elevation_at`] digs it). Inside, under the rock: a great hall, chambers round it,
//! galleries between them, and the way in, a gallery that goes down from the hill's foot along the
//! hollow's slope. Glowing crystals light it here and there. Veins of ore run through the rock,
//! of the kinds the world has; what one takes out ([`Ore`]) is counted to them, and the rock behind
//! it shows, with more veins in it.
//!
//! A cave is placed by a frame of the ground at its middle ([`Frame::Ground`]): its cells are half a
//! metre, counted from that frame's origin, the top of the hollow's floor there.

use crate::PlanetKind;
use crate::nav::{Frame, Site};
use crate::orbit::V3;
use crate::procgen::Rng;
use crate::terrain::{BLOCK, Terrain, face_direction, noise};
use serde::{Deserialize, Serialize};

/// Regions are this power of two of the finest columns a side.
const SPAN: u32 = 12;
/// Out of a hundred regions, so many have a cave.
const OFTEN: u64 = 55;
/// The hollow: its floor this deep under the ground round it, flat this far from the middle, and
/// back up at the ground this far.
pub const DEPTH: f64 = 12.0;
const FLAT: f64 = 20.0;
const RIM: f64 = 44.0;
/// The hill of rock over it: so wide and so high over the ground.
pub const HILL_RADIUS: f64 = 40.0;
const HILL: f64 = 10.0;
/// How far from its region's edges a cave keeps (metres), so only the region of a place matters.
const MARGIN: f64 = 150.0;

/// A cave of a world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cave {
    /// The frame of the ground at its middle.
    pub frame: Frame,
    /// Its middle, from the body's centre (a unit vector, in the body's own frame).
    pub dir: V3,
    pub seed: u64,
}

/// What a cell of a cave is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stone {
    /// Rock, of one of three shades.
    Rock(u8),
    Ore(Ore),
    /// A glowing crystal, of one of two hues.
    Crystal(u8),
}

/// The ores.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ore {
    Iron,
    Copper,
    Titanium,
    Cobalt,
    Gold,
}

pub const ORES: [Ore; 5] = [
    Ore::Iron,
    Ore::Copper,
    Ore::Titanium,
    Ore::Cobalt,
    Ore::Gold,
];

impl Ore {
    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Ore::Iron, false) => "Iron",
            (Ore::Iron, true) => "Fer",
            (Ore::Copper, false) => "Copper",
            (Ore::Copper, true) => "Cuivre",
            (Ore::Titanium, false) => "Titanium",
            (Ore::Titanium, true) => "Titane",
            (Ore::Cobalt, _) => "Cobalt",
            (Ore::Gold, false) => "Gold",
            (Ore::Gold, true) => "Or",
        }
    }

    /// How much ore a cell of it is worth.
    pub fn worth(self) -> u32 {
        match self {
            Ore::Iron => 1,
            Ore::Copper => 2,
            Ore::Titanium | Ore::Cobalt => 3,
            Ore::Gold => 5,
        }
    }

    /// Its colour, linear RGB.
    pub fn color(self) -> [f32; 3] {
        match self {
            Ore::Iron => [0.34, 0.1, 0.04],
            Ore::Copper => [0.03, 0.34, 0.2],
            Ore::Titanium => [0.55, 0.6, 0.68],
            Ore::Cobalt => [0.04, 0.09, 0.55],
            Ore::Gold => [0.95, 0.62, 0.12],
        }
    }
}

/// Whether a world has caves.
pub fn has_caves(terrain: &Terrain) -> bool {
    terrain.landable() && terrain.kind != PlanetKind::GasGiant
}

/// The ores a world has, the commonest first: three of the five.
pub fn ores_of(terrain: &Terrain) -> [Ore; 3] {
    let mut rng = Rng::new(terrain.seed ^ 0x0E5E_0E5E);
    let mut all = ORES;
    for i in (1..all.len()).rev() {
        all.swap(i, (rng.next_u64() % (i as u64 + 1)) as usize);
    }
    // Gold is never the commonest.
    if all[0] == Ore::Gold {
        all.swap(0, 2);
    }
    [all[0], all[1], all[2]]
}

/// The cave of a region of a face, if it has one.
fn cave_in(terrain: &Terrain, body: u32, face: u8, a: u32, b: u32) -> Option<Cave> {
    let n = Terrain::columns(terrain.deepest());
    let regions = n >> SPAN;
    if a >= regions || b >= regions {
        return None;
    }
    let seed = terrain.seed
        ^ (u64::from(a) << 32 | u64::from(b)).wrapping_mul(0xA24B_AED4_963E_E407)
        ^ u64::from(face).wrapping_mul(0x9FB2_1C65_1E98_DF25);
    let mut rng = Rng::new(seed);
    if rng.next_u64() % 100 >= OFTEN {
        return None;
    }
    let wide = 1u32 << SPAN;
    let keep = ((MARGIN / BLOCK) as u32).min(wide / 4);
    let mut spot = || keep + (rng.next_u64() % u64::from(wide - 2 * keep)) as u32;
    let cell = [(a << SPAN) + spot(), (b << SPAN) + spot()];
    let across = |k: u32| (f64::from(k) + 0.5) / f64::from(n) * 2.0 - 1.0;
    let dir = face_direction(face, across(cell[0]), across(cell[1]));
    // Not under a city.
    if crate::town::away(terrain, dir).is_some_and(|far| far < 1_200.0) {
        return None;
    }
    // Not under a sea, nor at its shore.
    if terrain.ocean && terrain.bare_elevation(dir) < 30.0 {
        return None;
    }
    Some(Cave {
        frame: Frame::Ground { body, face, cell },
        dir,
        seed: rng.next_u64(),
    })
}

/// The region of a direction: its face and where.
fn region_of(terrain: &Terrain, dir: V3) -> (u8, u32, u32) {
    let (face, [i, j]) = terrain.cell_of(dir);
    (face, i >> SPAN, j >> SPAN)
}

fn apart(terrain: &Terrain, a: V3, b: V3) -> f64 {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
    dot.acos() * terrain.radius
}

/// The cave whose hollow a direction is in, and how far from its middle (metres).
fn cave_at(terrain: &Terrain, dir: V3) -> Option<(Cave, f64)> {
    let (face, a, b) = region_of(terrain, dir);
    let cave = cave_in(terrain, 0, face, a, b)?;
    let far = apart(terrain, dir, cave.dir);
    (far < RIM.max(HILL_RADIUS)).then_some((cave, far))
}

/// How much the ground sinks in a direction, metres (zero, or below): the hollows of the caves.
pub fn dip(terrain: &Terrain, dir: V3) -> f64 {
    if !has_caves(terrain) {
        return 0.0;
    }
    match cave_at(terrain, dir) {
        Some((_, far)) => -DEPTH * (1.0 - smoothstep(FLAT, RIM, far)),
        None => 0.0,
    }
}

/// Whether a place (a direction from the body's centre) is within `room` metres of a cave.
pub fn near_a_cave(terrain: &Terrain, dir: V3, room: f64) -> bool {
    has_caves(terrain)
        && caves_near(terrain, 0, dir, room + RIM.max(HILL_RADIUS))
            .iter()
            .any(|c| apart(terrain, dir, c.dir) < room + RIM.max(HILL_RADIUS))
}

/// The caves within `reach` metres of a direction (`reach` well under a region's width).
pub fn caves_near(terrain: &Terrain, body: u32, dir: V3, reach: f64) -> Vec<Cave> {
    if !has_caves(terrain) {
        return Vec::new();
    }
    let (face, a, b) = region_of(terrain, dir);
    let mut found = Vec::new();
    for da in -1i64..=1 {
        for db in -1i64..=1 {
            let (a, b) = (i64::from(a) + da, i64::from(b) + db);
            if a < 0 || b < 0 {
                continue;
            }
            if let Some(cave) = cave_in(terrain, body, face, a as u32, b as u32)
                && apart(terrain, dir, cave.dir) < reach
            {
                found.push(cave);
            }
        }
    }
    found
}

/// The cave a frame is the middle of, if it is one's.
pub fn cave_of(terrain: &Terrain, frame: Frame) -> Option<Cave> {
    let Frame::Ground { body, face, cell } = frame else {
        return None;
    };
    let cave = cave_in(terrain, body, face, cell[0] >> SPAN, cell[1] >> SPAN)?;
    (cave.frame == frame).then_some(cave)
}

fn smoothstep(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A hollow of a cave seen from above: a chamber (a dome on the floor) or a gallery between two
/// points, so wide and so high.
#[derive(Clone, Copy, Debug)]
enum Hollow {
    Chamber {
        at: [f64; 2],
        wide: f64,
        high: f64,
    },
    Gallery {
        from: [f64; 2],
        to: [f64; 2],
        wide: f64,
        high: f64,
    },
}

/// A cave's shape, worked out once: its hollows, its ores, the ground under it.
pub struct Shape {
    pub cave: Cave,
    site: Site,
    hollows: Vec<Hollow>,
    ores: [Ore; 3],
    seed: u64,
}

/// The cells of a cave a side, from its middle: what to build.
pub const HALF: i32 = ((RIM + 2.0) / BLOCK) as i32;
/// Its cells go from so far down to so far up (from the hollow's floor at its middle).
pub const LOW: i32 = -4;
pub const HIGH: i32 = ((DEPTH + HILL + 20.0) / BLOCK) as i32;

impl Shape {
    pub fn new(terrain: &Terrain, cave: Cave) -> Self {
        let mut rng = Rng::new(cave.seed);
        let mut hollows = Vec::new();
        let way_in = rng.range64(0.0, std::f64::consts::TAU);
        let polar = |r: f64, a: f64| [r * a.cos(), r * a.sin()];
        // The great hall, in the middle.
        hollows.push(Hollow::Chamber {
            at: polar(rng.range64(0.0, 4.0), rng.range64(0.0, 6.3)),
            wide: rng.range64(9.0, 13.0),
            high: rng.range64(7.0, 10.0),
        });
        // Chambers round it, a gallery to each.
        let many = 2 + rng.next_u64() % 3;
        for k in 0..many {
            let a = way_in + 1.2 + k as f64 * (4.6 / many as f64) + rng.range64(-0.3, 0.3);
            let at = polar(rng.range64(13.0, 19.0), a);
            hollows.push(Hollow::Chamber {
                at,
                wide: rng.range64(4.5, 7.5),
                high: rng.range64(4.0, 6.5),
            });
            hollows.push(Hollow::Gallery {
                from: [0.0, 0.0],
                to: at,
                wide: rng.range64(1.8, 2.6),
                high: rng.range64(3.2, 4.2),
            });
        }
        // The way in, from the hill's foot down the hollow's slope, bending a little.
        let bend = rng.range64(-0.35, 0.35);
        let points = [
            polar(RIM + 3.0, way_in),
            polar(33.0, way_in + bend),
            polar(22.0, way_in + bend * 1.6),
            [0.0, 0.0],
        ];
        for pair in points.windows(2) {
            hollows.push(Hollow::Gallery {
                from: pair[0],
                to: pair[1],
                wide: 2.3,
                high: 3.6,
            });
        }
        Self {
            cave,
            site: Site::new(*terrain, cave.frame),
            hollows,
            ores: ores_of(terrain),
            seed: cave.seed,
        }
    }

    /// Where its chambers' lights hang, metres in the cave's frame: two thirds of the way up.
    pub fn lights(&self) -> Vec<[f64; 3]> {
        self.hollows
            .iter()
            .filter_map(|h| match *h {
                Hollow::Chamber { at, high, .. } => {
                    Some([at[0], self.ground(at[0], at[1]) + high * 0.6, at[1]])
                }
                Hollow::Gallery { .. } => None,
            })
            .collect()
    }

    /// Where one stands in the great hall: its middle, on the floor (metres in the cave's frame).
    pub fn hall(&self) -> [f64; 3] {
        let [x, _, z] = self.lights()[0];
        [x, self.ground(x, z) + BLOCK, z]
    }

    /// Where a cell's middle is, metres in the cave's frame.
    pub fn center(cell: [i32; 3]) -> [f64; 3] {
        cell.map(|c| (f64::from(c) + 0.5) * BLOCK)
    }

    /// The ground under a point of the cave's frame (the hollow's slope in it).
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        f64::from(self.site.height(x as f32, z as f32))
    }

    /// How high the hollows are over the floor at a point (zero where there is rock).
    pub fn hollow(&self, x: f64, z: f64) -> f64 {
        let n = |k: u64, s: f64| noise(self.seed.wrapping_add(k), [x / s, 0.0, z / s]);
        let mut most: f64 = 0.0;
        for hollow in &self.hollows {
            let high = match *hollow {
                Hollow::Chamber { at, wide, high } => {
                    let (dx, dz) = (x - at[0], z - at[1]);
                    let d = (dx * dx + dz * dz).sqrt() / (wide * (1.0 + 0.22 * n(1, 4.0)));
                    if d >= 1.0 {
                        continue;
                    }
                    high * (1.0 - d * d).sqrt()
                }
                Hollow::Gallery {
                    from,
                    to,
                    wide,
                    high,
                } => {
                    let (ax, az) = (to[0] - from[0], to[1] - from[1]);
                    let long = (ax * ax + az * az).max(1e-6);
                    let t = (((x - from[0]) * ax + (z - from[1]) * az) / long).clamp(0.0, 1.0);
                    let (px, pz) = (from[0] + ax * t - x, from[1] + az * t - z);
                    let d = (px * px + pz * pz).sqrt() / (wide * (1.0 + 0.25 * n(2, 3.0)));
                    if d >= 1.0 {
                        continue;
                    }
                    high * (1.0 - d * d).sqrt().max(0.55)
                }
            };
            most = most.max(high);
        }
        if most <= 0.0 {
            return 0.0;
        }
        // Stalactites, and now and then a pillar.
        let drip = (n(3, 1.3) * 0.5 + 0.5).powi(6) * 2.2;
        let pillar = n(4, 2.4) > 0.72;
        if pillar && most > 3.0 {
            return 0.0;
        }
        (most - drip).max(0.0)
    }

    /// The top of the rock at a point: the ground round the hollow, risen into a hill.
    pub fn top(&self, x: f64, z: f64, ground: f64) -> Option<f64> {
        let r = (x * x + z * z).sqrt();
        if r >= HILL_RADIUS {
            return None;
        }
        // What the ground was before it sank.
        let bare = ground + DEPTH * (1.0 - smoothstep(FLAT, RIM, r));
        // A hill of lobes and shoulders, not a dome: its edge comes and goes round it.
        let a = z.atan2(x);
        let edge = HILL_RADIUS
            * (0.82
                + 0.18
                    * noise(
                        self.seed.wrapping_add(7),
                        [a.cos() * 1.6, 0.0, a.sin() * 1.6],
                    ));
        let rise = (1.0 - (r / edge).powi(2)).max(0.0).powf(0.55);
        if rise <= 0.0 {
            return Some(bare);
        }
        let crags = noise(self.seed.wrapping_add(8), [x / 14.0, 0.0, z / 14.0]) * 4.0
            + noise(self.seed.wrapping_add(9), [x / 6.0, 0.0, z / 6.0]) * 2.0
            + noise(self.seed.wrapping_add(10), [x / 2.0, 0.0, z / 2.0]) * 0.6;
        Some(bare + HILL * rise + crags * rise.sqrt())
    }

    /// What a cell of the cave is: none for air (or the ground's own).
    pub fn stone(&self, cell: [i32; 3]) -> Option<Stone> {
        let [x, _, z] = Self::center(cell);
        let ground = self.ground(x, z);
        let top = self.top(x, z, ground)?;
        self.stone_in(cell, ground, top, self.hollow(x, z))
    }

    /// The same, the column worked out already: its ground, the rock's top and the hollow's height.
    pub fn stone_in(&self, cell: [i32; 3], ground: f64, top: f64, hollow: f64) -> Option<Stone> {
        let [x, y, z] = Self::center(cell);
        if y < ground - 1.5 || y > top {
            return None;
        }
        let floor = ground + BLOCK;
        if hollow > 0.0 && y > floor && y < floor + hollow {
            // Crystals, standing on the floor and hanging from the roof.
            let h = crate::terrain::noise(self.seed.wrapping_add(20), [x / 1.1, 0.0, z / 1.1]);
            let tall = ((h - 0.55) * 14.0).clamp(0.0, 3.0) * BLOCK;
            let hue = (cell[0].wrapping_mul(31) ^ cell[2].wrapping_mul(17)) as u8 & 1;
            if y < floor + tall || y > floor + hollow - tall * 0.7 {
                return Some(Stone::Crystal(hue));
            }
            return None;
        }
        let p = [x, y, z];
        let n = |k: u64, s: f64| noise(self.seed.wrapping_add(k), p.map(|c| c / s));
        // The veins are inside: the hill's outer crust is plain rock, but a rare outcrop.
        let crust = y > top - 1.6 && n(29, 7.0) < 0.55;
        for (k, ore) in self.ores.iter().enumerate().filter(|_| !crust) {
            let rare = [0.5, 0.58, 0.66][k];
            if n(30 + k as u64, 2.6 + k as f64 * 0.4) > rare {
                return Some(Stone::Ore(*ore));
            }
        }
        let shade = n(40, 5.0) + n(41, 1.5) * 0.4;
        Some(Stone::Rock(if shade > 0.25 {
            2
        } else if shade < -0.25 {
            0
        } else {
            1
        }))
    }
}

/// Where a cell of a cave is seen from another frame of the same world (a player's): metres.
pub fn seen_from(terrain: &Terrain, from: Frame, cave: Frame, cell: [i32; 3]) -> Option<[f32; 3]> {
    let (at, turn) = Site::new(*terrain, from).seen_from_here(cave)?;
    let c = Shape::center(cell);
    let [x, y, z, w] = turn.map(f64::from);
    let v = c;
    // The cell's middle turned by the cave's frame, then moved to it.
    let t = [
        2.0 * (y * v[2] - z * v[1]),
        2.0 * (z * v[0] - x * v[2]),
        2.0 * (x * v[1] - y * v[0]),
    ];
    let turned = [
        v[0] + w * t[0] + (y * t[2] - z * t[1]),
        v[1] + w * t[1] + (z * t[0] - x * t[2]),
        v[2] + w * t[2] + (x * t[1] - y * t[0]),
    ];
    Some([0, 1, 2].map(|k| at[k] + turned[k] as f32))
}

/// Whether the region scheme agrees with itself: a cave found near a place is the one its frame
/// names, and its hollow is where the ground sinks.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::Nav;

    fn proxima_b() -> (u32, Terrain) {
        let nav = Nav::new();
        let id = nav
            .beacons
            .iter()
            .position(|b| b.en == "Proxima b")
            .unwrap() as u32;
        let (_, _, terrain) = nav.body(id).unwrap();
        (id, terrain)
    }

    fn some_cave(terrain: &Terrain, body: u32) -> Cave {
        let (face, a, b) = region_of(terrain, [0.3, 0.9, 0.3]);
        (0..40)
            .find_map(|k| cave_in(terrain, body, face, a + k, b))
            .expect("caves are common")
    }

    #[test]
    fn a_cave_sinks_the_ground_and_is_found_by_its_frame() {
        let (body, terrain) = proxima_b();
        let cave = some_cave(&terrain, body);
        assert_eq!(cave_of(&terrain, cave.frame), Some(cave));
        assert!((dip(&terrain, cave.dir) + DEPTH).abs() < 1e-6);
        let found = caves_near(&terrain, body, cave.dir, 100.0);
        assert_eq!(found, vec![cave]);
        assert!(near_a_cave(&terrain, cave.dir, 10.0));
    }

    #[test]
    fn inside_a_cave_one_stands_on_rock_under_rock() {
        let (body, terrain) = proxima_b();
        let shape = Shape::new(&terrain, some_cave(&terrain, body));
        // In the great hall: air over the floor, rock under it, a roof over it.
        let column: Vec<Option<Stone>> = (LOW..HIGH).map(|y| shape.stone([0, y, 0])).collect();
        let first_air = column
            .iter()
            .enumerate()
            .skip_while(|(_, s)| s.is_none())
            .find(|(_, s)| s.is_none())
            .map(|(i, _)| i)
            .expect("a hall over the floor");
        assert!(
            column[..first_air]
                .iter()
                .any(|s| matches!(s, Some(Stone::Rock(_) | Stone::Ore(_))))
        );
        assert!(column[first_air..].iter().any(|s| s.is_some()), "a roof");
        // Ores of the world's kinds, in the rock.
        let ores = ores_of(&terrain);
        let mut seen = 0;
        for x in -60..60 {
            for y in 0..30 {
                if let Some(Stone::Ore(ore)) = shape.stone([x, y, 7]) {
                    assert!(ores.contains(&ore));
                    seen += 1;
                }
            }
        }
        assert!(seen > 20, "{seen} cells of ore");
    }
}
