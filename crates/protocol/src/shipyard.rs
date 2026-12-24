//! The shipyard: the ships people are given, each drawn from three things: a model (a dart, a
//! manta, a hauler, a saucer...), a livery, and a number from which all the rest follows (its
//! proportions, wings, engines, fins, markings). The same three make the same ship everywhere, so
//! only they are sent and kept.
//!
//! Voxels as in [`crate::starter`]: a quarter of a metre, the core at the origin, the nose
//! toward -z, the feet on the pad at the same height for all.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::nav::Frame;
use crate::procgen::Rng;
use crate::rules;

/// What a ship is drawn from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Design {
    pub model: u8,
    pub livery: u8,
    pub seed: u32,
}

/// The models' names.
pub const MODELS: [(&str, &str); 14] = [
    ("Shuttle", "Navette"),
    ("Dart", "Dard"),
    ("Manta", "Raie"),
    ("Hammerhead", "Requin-marteau"),
    ("Hauler", "Porteur"),
    ("Saucer", "Soucoupe"),
    ("Catamaran", "Catamaran"),
    ("Halo", "Halo"),
    ("Scarab", "Scarabée"),
    ("Trident", "Trident"),
    ("Dragonfly", "Libellule"),
    ("Tug", "Remorqueur"),
    ("Lone Wolf", "Loup solitaire"),
    ("Windjammer", "Grand voilier"),
];

/// What a voxel is, before the livery says how it is painted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Main,
    Second,
    Trim,
    Dark,
    /// The engines' light, and the lines of light along the edges.
    Glow,
    Edge,
    Glass,
    Metal,
}
use Part::*;

/// The liveries: their names, and the station's paints (as [`crate::starter::paint`]) for each
/// [`Part`], in its order.
const PAINTS: [((&str, &str), [u8; 8]); 12] = [
    (("Pearl", "Nacre"), [1, 16, 2, 3, 25, 29, 34, 7]),
    (("Midnight", "Minuit"), [11, 16, 7, 15, 26, 25, 35, 8]),
    (("Ember", "Braise"), [17, 9, 7, 15, 31, 32, 33, 8]),
    (("Jade", "Jade"), [5, 22, 6, 3, 30, 30, 36, 7]),
    (("Plum", "Prune"), [10, 1, 7, 15, 29, 29, 33, 8]),
    (("Snow", "Neige"), [20, 6, 1, 8, 26, 25, 36, 7]),
    (("Steel", "Acier"), [8, 9, 7, 3, 31, 31, 34, 7]),
    (("Mirror", "Miroir"), [7, 15, 8, 13, 25, 26, 35, 7]),
    (("Coral", "Corail"), [1, 10, 6, 3, 32, 32, 33, 8]),
    (("Abyss", "Abysse"), [13, 5, 8, 15, 25, 30, 36, 8]),
    (("Hornet", "Frelon"), [6, 15, 3, 3, 31, 31, 34, 9]),
    (("Garden", "Jardin"), [20, 22, 6, 23, 30, 25, 36, 7]),
];

/// How many liveries there are.
pub const LIVERIES: u8 = PAINTS.len() as u8;

/// How far a ship goes from its core, in voxels: aside, down (its feet), up, ahead and behind.
const ASIDE: i32 = 18;
const FEET: i32 = -7;
const UP: i32 = 22;
const ALONG: i32 = 26;

/// Farther than this from their own ship on foot, metres, one is lost, and may have it made anew.
pub const LOST: f32 = 100.0;

/// Whether someone on foot there is lost, far from a ship of theirs left at `ship`.
pub fn lost(frame: Frame, at: [f32; 3], ship: &crate::ShipPlace) -> bool {
    let waits = ship.frame == Frame::Station && rules::in_hangar(ship.position);
    if frame == Frame::Station && waits {
        return false;
    }
    let somewhere = matches!(frame, Frame::Ground { .. }) || frame.has_deck();
    somewhere && (frame != ship.frame || rules::distance(at, ship.position) > LOST)
}

/// The voxels of a ship given to someone: drawn from its design, or the first shuttle.
pub fn given(design: Option<Design>) -> Vec<([i32; 3], u8)> {
    design.map_or_else(crate::starter::starter_ship, |d| d.voxels())
}

impl Design {
    /// Any ship.
    pub fn random(seed: u64) -> Design {
        let mut rng = Rng::new(seed);
        Design {
            model: (rng.next_u64() % MODELS.len() as u64) as u8,
            livery: (rng.next_u64() % u64::from(LIVERIES)) as u8,
            seed: rng.next_u64() as u32,
        }
    }

    pub fn is_sane(&self) -> bool {
        (self.model as usize) < MODELS.len() && self.livery < LIVERIES
    }

    pub fn model_name(&self, french: bool) -> &'static str {
        let (en, fr) = MODELS[self.model as usize % MODELS.len()];
        if french { fr } else { en }
    }

    pub fn livery_name(&self, french: bool) -> &'static str {
        let (en, fr) = PAINTS[self.livery as usize % PAINTS.len()].0;
        if french { fr } else { en }
    }

    /// Its voxels, the core aside: where, and what.
    pub fn voxels(&self) -> Vec<([i32; 3], u8)> {
        let mut yard = Yard::new(self.seed);
        match self.model as usize % MODELS.len() {
            0 => yard.shuttle(),
            1 => yard.dart(),
            2 => yard.manta(),
            3 => yard.hammerhead(),
            4 => yard.hauler(),
            5 => yard.saucer(),
            6 => yard.catamaran(),
            7 => yard.halo(),
            8 => yard.scarab(),
            9 => yard.trident(),
            10 => yard.dragonfly(),
            11 => yard.tug(),
            12 => yard.lone_wolf(),
            _ => yard.windjammer(),
        }
        let paints = PAINTS[self.livery as usize % PAINTS.len()].1;
        yard.finish()
            .into_iter()
            .map(|(at, part)| (at, paints[part as usize]))
            .collect()
    }
}

/// How the hull is marked.
#[derive(Clone, Copy)]
struct Marks {
    kind: u32,
    pitch: f32,
    /// How much of the nose is of the second colour.
    nose: f32,
    /// A line of light along the waist.
    line: bool,
}

struct Yard {
    rng: Rng,
    cells: BTreeMap<[i32; 3], Part>,
    marks: Marks,
    /// Whether what is put on one side is on the other too.
    both: bool,
}

/// A long hull: from one z to another, its half width and half height, where its axis is, how
/// pointed its nose and how thin its tail, and how square it is.
#[derive(Clone, Copy)]
struct Hull {
    x: f32,
    y: f32,
    from: f32,
    to: f32,
    wide: f32,
    high: f32,
    /// Where along it (0 to 1) it is widest, and how wide its tail is still (share).
    widest: f32,
    tail: f32,
    square: bool,
    /// The canopy, from and to along it; none if equal.
    canopy: (f32, f32),
}

const HULL: Hull = Hull {
    x: 0.0,
    y: 0.0,
    from: -5.5,
    to: 5.0,
    wide: 1.4,
    high: 0.95,
    widest: 0.6,
    tail: 0.8,
    square: false,
    canopy: (0.2, 0.45),
};

/// A wing: along x from its root to its tip; its front and back edges at both; its height at both.
#[derive(Clone, Copy)]
struct Wing {
    x: (f32, f32),
    front: (f32, f32),
    back: (f32, f32),
    y: (f32, f32),
    thick: f32,
}

impl Yard {
    fn new(seed: u32) -> Self {
        let mut rng = Rng::new(u64::from(seed) ^ 0x51A7_E5EA);
        let marks = Marks {
            kind: (rng.next_u64() % 6) as u32,
            pitch: rng.range(1.1, 2.4),
            nose: rng.range(0.0, 0.22),
            line: rng.unit() < 0.5,
        };
        Yard {
            rng,
            cells: BTreeMap::new(),
            marks,
            both: true,
        }
    }

    fn r(&mut self, low: f32, high: f32) -> f32 {
        self.rng.range(low, high)
    }

    fn chance(&mut self, share: f32) -> bool {
        self.rng.unit() < share
    }

    fn one_of(&mut self, n: u64) -> u64 {
        self.rng.next_u64() % n
    }

    /// Every voxel in a box (metres) asked what it is.
    fn shape(&mut self, lo: [f32; 3], hi: [f32; 3], what: impl Fn(f32, f32, f32) -> Option<Part>) {
        let from = lo.map(|v| (v * 4.0).ceil() as i32);
        let to = hi.map(|v| (v * 4.0).floor() as i32);
        for z in from[2]..=to[2] {
            for y in from[1]..=to[1] {
                for x in from[0]..=to[0] {
                    let Some(part) = what(x as f32 / 4.0, y as f32 / 4.0, z as f32 / 4.0) else {
                        continue;
                    };
                    self.cells.insert([x, y, z], part);
                    if self.both {
                        self.cells.insert([-x, y, z], part);
                    }
                }
            }
        }
    }

    fn block(&mut self, lo: [f32; 3], hi: [f32; 3], part: Part) {
        self.shape(lo, hi, |_, _, _| Some(part));
    }

    fn hull(&mut self, h: Hull) {
        let marks = self.marks;
        let long = h.to - h.from;
        let lo = [h.x - h.wide, h.y - h.high, h.from];
        let hi = [h.x + h.wide, h.y + h.high, h.to];
        self.shape(lo, hi, |x, y, z| {
            let t = (z - h.from) / long;
            let share = if t < h.widest {
                // From the nose, round.
                let u = t / h.widest;
                (u * (2.0 - u)).max(0.0).sqrt()
            } else {
                let u = (t - h.widest) / (1.0 - h.widest);
                1.0 - (1.0 - h.tail) * u * u
            }
            .max(0.16);
            let (a, b) = ((x - h.x) / (h.wide * share), (y - h.y) / (h.high * share));
            let r = if h.square {
                (a * a).powi(3) + (b * b).powi(3)
            } else {
                a * a + b * b
            };
            if r > 1.0 {
                return None;
            }
            if t > h.canopy.0 && t < h.canopy.1 && b > 0.25 && a.abs() < 0.62 {
                return Some(Glass);
            }
            if marks.line && (y - h.y).abs() < 0.13 && r > 0.55 && t > 0.12 {
                return Some(Edge);
            }
            if b < -0.45 {
                return Some(Dark);
            }
            if t < marks.nose {
                return Some(Second);
            }
            let along = (z - h.from) / marks.pitch;
            Some(match marks.kind {
                // Panels.
                0 if along.fract() < 0.16 => Trim,
                // Chevrons.
                1 if (along + (x - h.x).abs() * 0.8).fract() < 0.35 => Second,
                // A stripe along the back.
                2 if a.abs() < 0.34 && b > 0.0 => Second,
                // Two of them.
                3 if (a.abs() - 0.45).abs() < 0.17 => Second,
                // Squares.
                4 if (along.floor() as i32 + (x.abs() * 1.4).floor() as i32) % 2 == 0 => Second,
                // The back half of another colour.
                5 if t > 0.62 => Second,
                _ => Main,
            })
        });
    }

    fn wing(&mut self, w: Wing) {
        let (x0, x1) = w.x;
        let slope = ((w.y.1 - w.y.0) / (x1 - x0).max(0.25)).abs();
        // (Thick enough to hold together however steep.)
        let half = (w.thick / 2.0).max(slope * 0.13 + 0.12);
        let lo = [
            x0,
            w.y.0.min(w.y.1) - half,
            w.front.0.min(w.front.1).min(w.back.1),
        ];
        let hi = [
            x1,
            w.y.0.max(w.y.1) + half,
            w.back.0.max(w.back.1).max(w.front.1),
        ];
        let second = self.marks.kind % 2 == 1;
        self.shape(lo, hi, |x, y, z| {
            let u = (x - x0) / (x1 - x0).max(0.25);
            let front = w.front.0 + (w.front.1 - w.front.0) * u;
            let back = w.back.0 + (w.back.1 - w.back.0) * u;
            let middle = w.y.0 + (w.y.1 - w.y.0) * u;
            if z < front || z > back || (y - middle).abs() > half {
                return None;
            }
            Some(if x > x1 - 0.3 {
                Edge
            } else if z < front + 0.3 {
                Trim
            } else if second && u > 0.45 {
                Second
            } else if (z - front) > (back - front) * 0.8 {
                Dark
            } else {
                Main
            })
        });
    }

    /// An upright fin at `x`: its foot from front to back, how high, how far its top leans back.
    fn fin(&mut self, x: f32, foot: f32, (front, back): (f32, f32), high: f32, lean: f32) {
        self.shape(
            [x, foot, front],
            [x, foot + high, back + lean],
            |_, y, z| {
                let u = (y - foot) / high;
                let (a, b) = (
                    front + lean * u,
                    back + lean * u - (back - front) * 0.35 * u,
                );
                (z >= a && z <= b).then_some(if u > 0.86 {
                    Edge
                } else if u > 0.5 {
                    Second
                } else {
                    Main
                })
            },
        );
    }

    /// An engine: a barrel, its exhaust glowing at the back.
    fn engine(&mut self, x: f32, y: f32, (front, back): (f32, f32), r: f32) {
        self.shape([x - r, y - r, front], [x + r, y + r, back], |px, py, z| {
            let d = ((px - x).powi(2) + (py - y).powi(2)) / (r * r);
            // A rounded mouth ahead.
            let ahead = (z - front) / r;
            let room = if ahead < 0.6 { 0.45 + ahead } else { 1.0 };
            if d > room {
                return None;
            }
            Some(if z > back - 0.3 {
                if d < 0.55 || r < 0.4 { Glow } else { Metal }
            } else if z > back - 1.1 {
                Dark
            } else if ahead < 0.3 || (z - front) % 1.5 < 0.25 {
                Metal
            } else {
                Second
            })
        });
    }

    /// A ring standing across the ship's way.
    fn ring(&mut self, y: f32, (front, back): (f32, f32), radius: f32, thick: f32) {
        let far = radius + thick;
        self.shape([0.0, y - far, front], [far, y + far, back], |x, py, z| {
            let d = (x * x + (py - y).powi(2)).sqrt() - radius;
            (d.abs() <= thick).then_some(if d < 0.13 - thick {
                Edge
            } else if z < front + 0.25 || z > back - 0.25 {
                Trim
            } else {
                Main
            })
        });
    }

    /// A gun, a probe, an antenna: thin, along the way.
    fn rod(&mut self, x: f32, y: f32, front: f32, back: f32, tip: Part) {
        self.shape([x, y, front], [x, y, back], |_, _, z| {
            Some(if z < front + 0.3 { tip } else { Metal })
        });
    }

    /// Engines at the back of a hull, two to four, or one great one.
    fn engines(&mut self, x: f32, y: f32, back: f32) {
        let r = self.r(0.42, 0.72);
        let long = self.r(1.6, 3.4);
        match self.one_of(4) {
            0 => self.engine(0.0, y, (back - long, back + 0.5), r * 1.45),
            1 => {
                self.engine(x, y + r, (back - long, back + 0.4), r * 0.9);
                self.engine(x, y - r * 0.8, (back - long, back + 0.4), r * 0.9);
            }
            2 => {
                self.engine(0.0, y + 0.3, (back - long, back + 0.6), r);
                self.engine(x, y, (back - long * 0.7, back + 0.2), r * 0.8);
            }
            _ => self.engine(x, y, (back - long, back + 0.4), r),
        }
    }

    /// A pair of wings from a hull's side, of any kind.
    fn wings(&mut self, root: f32, span: f32) {
        let tip = root + span;
        let up = self.r(-0.35, 1.0);
        let thick = self.r(0.25, 0.5);
        let (front, back) = match self.one_of(5) {
            // A delta.
            0 => ((-1.6, 3.0), (4.2, 4.4)),
            // Swept back.
            1 => ((0.0, 3.4), (2.8, 5.0)),
            // Swept forward.
            2 => ((0.6, -2.4), (3.4, -0.6)),
            // Straight and long.
            3 => ((0.4, 0.9), (2.4, 2.1)),
            // Broad.
            _ => ((-2.4, 0.8), (3.4, 3.0)),
        };
        self.wing(Wing {
            x: (0.0, tip),
            front,
            back,
            y: (-0.3, -0.3 + up),
            thick,
        });
        // What they bear at their tips.
        match self.one_of(4) {
            0 => self.engine(
                tip - 0.2,
                up - 0.3,
                (front.1 - 0.4, back.1.max(front.1 + 1.8) + 0.3),
                0.42,
            ),
            1 => self.fin(
                tip,
                up - 0.4,
                (front.1, back.1.max(front.1 + 1.0)),
                fin_height(span),
                0.6,
            ),
            2 => self.rod(tip - 0.5, up - 0.5, front.1 - 1.6, back.1, Edge),
            _ => {}
        }
    }

    /// Fins, guns and antennas, as it comes.
    fn trimmings(&mut self, top: f32, side: f32, back: f32) {
        if self.chance(0.45) {
            let (high, long) = (self.r(0.8, 2.0), self.r(1.2, 2.6));
            self.fin(0.0, top * 0.6, (back - long, back), high, lean_of(high));
        }
        if self.chance(0.4) {
            let x = side * 0.7;
            let (high, long) = (self.r(0.7, 1.5), self.r(1.0, 2.0));
            self.fin(x, 0.0, (back - long, back), high + top * 0.6, 0.5);
        }
        if self.chance(0.35) {
            let front = self.r(-6.0, -4.0);
            self.rod(side * 0.75, -0.5, front, 0.0, Edge);
        }
        if self.chance(0.3) {
            let at = self.r(0.5, 2.5);
            self.shape([0.0, 0.0, at], [0.0, top + 1.5, at], |_, y, _| {
                Some(if y > top + 1.2 { Glow } else { Metal })
            });
        }
    }

    fn shuttle(&mut self) {
        let wide = self.r(1.2, 1.9);
        let h = Hull {
            from: -self.r(4.6, 5.9),
            to: self.r(4.2, 5.2),
            wide,
            high: self.r(0.85, 1.2),
            widest: self.r(0.35, 0.8),
            tail: self.r(0.6, 1.0),
            square: self.chance(0.4),
            canopy: (0.16, self.r(0.32, 0.5)),
            ..HULL
        };
        let span = self.r(1.0, 2.5);
        self.wings(wide, span);
        self.engines(wide * 0.75, 0.1, h.to);
        self.hull(h);
        self.trimmings(h.high, wide, h.to);
    }

    fn dart(&mut self) {
        let wide = self.r(0.65, 1.0);
        let h = Hull {
            from: -6.4,
            to: 5.2,
            wide,
            high: self.r(0.6, 0.85),
            widest: self.r(0.75, 0.95),
            tail: 0.9,
            canopy: (self.r(0.3, 0.42), 0.58),
            ..HULL
        };
        // Small wings ahead, greater ones at the back.
        let tip = self.r(1.3, 2.2);
        let ahead = self.r(-3.8, -2.4);
        self.wing(Wing {
            x: (0.0, tip),
            front: (ahead, ahead + 1.0),
            back: (ahead + 1.0, ahead + 1.4),
            y: (0.0, lean_of(tip) * 0.3),
            thick: 0.25,
        });
        let span = self.r(1.8, 3.4);
        let lift = self.r(-0.5, 1.6);
        let sweep = self.r(1.0, 3.6);
        self.wing(Wing {
            x: (0.0, span),
            front: (0.8, 0.8 + sweep),
            back: (4.6, 5.4),
            y: (0.0, lift),
            thick: 0.3,
        });
        let r = self.r(0.8, 1.15);
        self.engine(0.0, 0.0, (2.4, 5.9), r);
        self.hull(h);
        let high = self.r(1.0, 2.2);
        self.fin(0.0, 0.4, (2.6, 5.0), high, 0.9);
        self.trimmings(h.high, 1.2, 5.0);
    }

    fn manta(&mut self) {
        let span = self.r(3.6, 4.5);
        let high = self.r(0.9, 1.25);
        let (nose, notch) = (self.r(4.0, 5.4), self.r(0.8, 2.4));
        let droop = self.r(-0.5, 0.9);
        let marks = self.marks;
        self.shape([0.0, -1.5, -nose], [span, 2.4, 5.0], |x, y, z| {
            let u = x / span;
            let front = -nose + (nose + 1.0) * u * u;
            let back = 4.6 - notch * (1.0 - u) + (0.4 - 2.0 * u) * u;
            if z < front || z > back {
                return None;
            }
            // Thick in the middle, thin at the edges.
            let t = (z - front) / (back - front).max(0.1);
            let thick = high * (1.0 - u).powi(2) * (4.0 * t * (1.0 - t)).max(0.0).sqrt() + 0.14;
            let off = y - droop * u * u;
            if off.abs() > thick {
                return None;
            }
            Some(if x < 0.8 && off > 0.3 && (0.2..0.42).contains(&t) {
                Glass
            } else if u > 0.93 || (z - front < 0.3 && marks.line) {
                Edge
            } else if off < -thick * 0.4 {
                Dark
            } else if ((z - x * 0.7) / marks.pitch).rem_euclid(1.0) < 0.2 {
                Second
            } else {
                Main
            })
        });
        // Its tail, and its engines within its back.
        let long = self.r(5.2, 6.5);
        self.rod(0.0, 0.0, 2.0, long, Metal);
        let x = self.r(0.8, 1.7);
        self.engine(x, 0.1, (1.6, 4.8), 0.5);
        if self.chance(0.6) {
            self.fin(x + 0.5, 0.1, (2.4, 4.2), 1.3, 0.8);
        }
    }

    fn hammerhead(&mut self) {
        let (half, at) = (self.r(3.2, 4.4), self.r(-5.0, -3.8));
        let (deep, high) = (self.r(0.8, 1.2), self.r(0.5, 0.8));
        let wide = self.r(0.8, 1.2);
        let h = Hull {
            from: at,
            to: 5.0,
            wide,
            high: 0.9,
            widest: 0.5,
            tail: self.r(0.7, 1.2).min(1.0),
            canopy: (0.3, 0.45),
            square: self.chance(0.5),
            ..HULL
        };
        self.engines(wide, 0.0, 4.8);
        self.hull(h);
        let bend = self.r(0.0, 1.4);
        self.shape(
            [0.0, -high, at - deep],
            [half, high, at + deep + bend],
            |x, y, z| {
                let u = x / half;
                let z = z - bend * u * u;
                let r = ((z - at) / deep).powi(2) + (y / high).powi(2);
                if r > 1.0 {
                    return None;
                }
                Some(if u > 0.86 {
                    Glass
                } else if u > 0.78 {
                    Edge
                } else if y < -high * 0.4 {
                    Dark
                } else if (u * 5.0).fract() < 0.2 {
                    Trim
                } else {
                    Second
                })
            },
        );
        let span = self.r(1.0, 2.2);
        if self.chance(0.6) {
            self.wing(Wing {
                x: (0.0, wide + span),
                front: (2.0, 3.4),
                back: (4.4, 4.8),
                y: (0.0, 0.5),
                thick: 0.3,
            });
        }
        self.trimmings(0.9, wide, 4.8);
    }

    fn hauler(&mut self) {
        let wide = self.r(1.1, 1.6);
        self.hull(Hull {
            from: -6.2,
            to: -2.6,
            wide,
            high: 1.3,
            widest: 0.5,
            tail: 1.0,
            square: true,
            canopy: (0.15, 0.6),
            y: 0.1,
            ..HULL
        });
        // A spine, and boxes along it.
        self.block([0.0, -0.75, -3.0], [0.75, 0.5, 5.0], Metal);
        let rows = 2 + self.one_of(2) as i32;
        let long = 6.4 / rows as f32;
        let (box_wide, tall) = (self.r(1.6, 2.5), self.r(0.9, 1.6));
        let two = self.chance(0.4);
        for row in 0..rows {
            if self.chance(0.12) {
                continue;
            }
            let front = -2.2 + row as f32 * long;
            for (side, floor) in [(true, -0.9), (false, tall - 0.8)] {
                if !side && !two {
                    continue;
                }
                let part = [Main, Second, Main, Trim][self.one_of(4) as usize];
                let hi = [0.75 + box_wide, floor + tall, front + long - 0.35];
                let lo = [if side { 0.75 } else { 0.0 }, floor, front];
                self.shape(lo, hi, |x, y, z| {
                    let edges = [x > hi[0] - 0.25, y > hi[1] - 0.25 || y < lo[1] + 0.2]
                        .iter()
                        .filter(|e| **e)
                        .count()
                        + usize::from(z < lo[2] + 0.25 || z > hi[2] - 0.25);
                    Some(if edges >= 2 {
                        Dark
                    } else if (z * 2.0).rem_euclid(1.0) < 0.26 && edges == 1 {
                        Metal
                    } else {
                        part
                    })
                });
            }
        }
        let r = self.r(0.6, 0.85);
        self.engine(0.9, 0.0, (3.8, 5.9), r);
        if self.chance(0.5) {
            self.engine(2.4, 0.0, (4.2, 5.8), r * 0.8);
        }
        self.block([wide, 1.3, -3.0], [wide, 2.4, -3.0], Metal);
    }

    fn saucer(&mut self) {
        let radius = self.r(3.4, 4.4);
        let (over, under) = (self.r(0.7, 1.3), self.r(0.6, 1.1));
        let dome = self.r(1.0, 1.7);
        let marks = self.marks;
        let notch = self.chance(0.4);
        self.shape(
            [0.0, -under, -radius],
            [radius, over + dome, radius],
            |x, y, z| {
                let d = (x * x + z * z).sqrt();
                let u = d / radius;
                let r = (x * x + z * z) / (dome * dome) + ((y - over * 0.7) / dome).powi(2);
                if r < 1.0 && y > over * 0.6 {
                    return Some(if y > over * 0.6 + 0.3 { Glass } else { Edge });
                }
                // Two horns ahead.
                if u > 1.0 || (notch && z < -radius * 0.45 && x < 0.9) {
                    return None;
                }
                let edge = 0.28 + 0.1 * (1.0 - u);
                let (top, low) = (
                    edge + (over - edge) * (1.0 - u * u),
                    -edge - (under - edge) * (1.0 - u * u),
                );
                if y > top || y < low {
                    return None;
                }
                let spoke = (x * z).abs() < 0.5 || (x - z.abs()).abs() < 0.3;
                Some(if u > 0.93 {
                    if (x * 1.3 + z).rem_euclid(1.5) < 0.6 {
                        Edge
                    } else {
                        Trim
                    }
                } else if y < low + 0.3 {
                    if (0.45..0.6).contains(&u) { Glow } else { Dark }
                } else if marks.kind % 2 == 0 && spoke {
                    Second
                } else if (0.62..0.72).contains(&u) {
                    Second
                } else {
                    Main
                })
            },
        );
        match self.one_of(3) {
            0 => self.engine(1.2, 0.0, (radius * 0.4, radius + 0.9), 0.55),
            1 => {
                self.engine(0.0, 0.1, (radius * 0.4, radius + 1.2), 0.75);
                self.fin(1.5, 0.2, (1.4, 3.2), 1.6, 0.9);
            }
            _ => self.ring(1.0, (radius * 0.55, radius * 0.55 + 0.6), 1.9, 0.3),
        }
    }

    fn catamaran(&mut self) {
        let x = self.r(2.2, 3.1);
        let wide = self.r(0.7, 1.1);
        let (ahead, back) = (self.r(4.4, 6.4), self.r(4.0, 5.0));
        self.wing(Wing {
            x: (0.0, x),
            front: (-1.4, self.marks.pitch - 2.6),
            back: (2.4, 3.0),
            y: (0.0, 0.0),
            thick: 0.6,
        });
        let r = self.r(0.5, 0.8);
        self.engine(x, 0.0, (back - 2.2, back + 0.8), r);
        self.hull(Hull {
            x,
            from: -ahead,
            to: back,
            wide,
            high: self.marks.pitch * 0.2 + 0.5,
            widest: 0.7,
            tail: 0.8,
            canopy: (0.0, 0.0),
            ..HULL
        });
        let cabin = self.r(1.6, 3.4);
        self.hull(Hull {
            from: -cabin - 0.8,
            to: 3.2,
            wide: 1.1,
            high: 1.0,
            y: 0.2,
            widest: 0.5,
            tail: 0.5,
            canopy: (0.1, 0.5),
            ..HULL
        });
        if self.chance(0.6) {
            let high = self.r(1.0, 2.0);
            self.fin(x, 0.4, (back - 2.0, back), high, 0.8);
            if self.chance(0.5) {
                // A bar from one to the other.
                self.wing(Wing {
                    x: (0.0, x),
                    front: (back - 0.6, back - 0.6),
                    back: (back + 0.6, back + 0.6),
                    y: (high + 0.3, high + 0.3),
                    thick: 0.25,
                });
            }
        }
        if self.chance(0.5) {
            self.rod(x, -0.4, -6.4, -ahead + 1.0, Edge);
        }
    }

    fn halo(&mut self) {
        let radius = self.r(2.4, 3.1);
        let at = self.r(-1.0, 2.6);
        let thick = self.r(0.3, 0.5);
        let deep = self.r(0.7, 1.6);
        // The ring goes under the hull, or through its middle on spokes when it is small.
        let y = radius - 1.1;
        self.ring(y, (at, at + deep), radius, thick);
        if self.chance(0.4) {
            self.ring(y, (at + deep + 0.8, at + deep + 1.3), radius * 0.75, 0.25);
            self.block([0.0, -0.9, at], [0.25, 0.6, at + deep + 1.3], Metal);
        }
        // Spokes, up to it.
        self.block([0.0, 0.0, at + 0.2], [0.0, y + radius, at + 0.5], Metal);
        self.block([0.0, y, at + 0.2], [radius, y, at + 0.5], Metal);
        self.engines(0.8, 0.1, 4.9);
        let h = Hull {
            from: -self.r(5.0, 6.4),
            wide: self.r(0.8, 1.2),
            high: 0.9,
            canopy: (0.18, 0.4),
            ..HULL
        };
        self.hull(h);
        if self.chance(0.5) {
            self.wings(0.9, 1.4);
        }
    }

    fn scarab(&mut self) {
        let (wide, high) = (self.r(2.2, 3.0), self.r(1.3, 1.9));
        let (from, to) = (-self.r(1.6, 2.6), self.r(3.8, 4.8));
        let marks = self.marks;
        self.shape([0.0, -0.8, from], [wide, high, to], |x, y, z| {
            let t = (z - from) / (to - from) * 2.0 - 1.0;
            let up = if y > 0.0 { y / high } else { y / 0.8 };
            let r = (x / wide).powi(2) + up * up + t * t;
            if r > 1.0 {
                return None;
            }
            // Its two shells, parted by a line of light.
            Some(if y > 0.0 && x < 0.13 {
                Edge
            } else if y < 0.0 {
                Dark
            } else if t < -0.62 {
                Trim
            } else if (x * 1.1 + z * 0.6).rem_euclid(marks.pitch) < 0.4 {
                Second
            } else {
                Main
            })
        });
        // Its head, its horns or jaws.
        let head = from + 0.8;
        self.hull(Hull {
            from: head - 2.6,
            to: head + 1.0,
            wide: self.marks.pitch * 0.4 + 0.6,
            high: 0.9,
            widest: 0.6,
            tail: 1.0,
            canopy: (0.15, 0.75),
            ..HULL
        });
        let (reach, open) = (self.r(1.4, 2.8), self.r(0.9, 1.7));
        let jaws = self.chance(0.6);
        let tip = head - 1.6 - reach;
        self.shape([0.0, -0.4, tip], [open + 0.4, 0.2, head], |x, _, z| {
            let u = (head - z) / (head - tip);
            let line = open * (4.0 * u * (1.0 - u * 0.75)).max(0.0).min(1.0) + 0.2;
            (jaws && (x - line).abs() < 0.3).then_some(if u > 0.88 { Edge } else { Metal })
        });
        if !jaws {
            self.rod(0.0, 0.5, tip, head, Edge);
        }
        for k in 0..3 {
            // Legs, folded out.
            let z = -0.8 + k as f32 * 1.6;
            self.shape(
                [wide * 0.6, -1.75, z],
                [wide + 1.1, 0.2, z + 0.25],
                |x, y, _| {
                    let out = x - wide * 0.6;
                    let line = if out < 1.1 { 0.0 } else { -(out - 1.1) * 1.6 };
                    ((y - line).abs() < 0.4).then_some(Metal)
                },
            );
        }
        let r = self.r(0.45, 0.75);
        self.engine(wide * 0.45, 0.3, (to - 2.0, to + 0.4), r);
    }

    fn trident(&mut self) {
        let x = self.r(1.9, 3.0);
        let (long, side) = (self.r(4.6, 6.3), self.r(3.4, 6.2));
        self.wing(Wing {
            x: (0.0, x),
            front: (0.4, 1.0),
            back: (4.4, 4.0),
            y: (0.0, 0.0),
            thick: 0.8,
        });
        let wide = self.r(0.5, 0.8);
        self.hull(Hull {
            x,
            from: -side,
            to: 4.2,
            wide,
            high: wide * 0.9,
            widest: 0.85,
            canopy: (0.0, 0.0),
            ..HULL
        });
        self.engines(x, 0.0, 4.4);
        self.engine(x, 0.0, (2.6, 4.8), wide * 0.95);
        self.hull(Hull {
            from: -long,
            to: 4.8,
            wide: 1.0,
            high: 0.95,
            widest: 0.6,
            canopy: (0.25, 0.48),
            ..HULL
        });
        if self.chance(0.5) {
            self.rod(x, 0.0, -side - 0.6, -side + 0.6, Glow);
        }
        self.trimmings(0.95, 1.1, 4.6);
    }

    fn dragonfly(&mut self) {
        let wide = self.r(0.7, 1.0);
        let h = Hull {
            from: -self.r(4.4, 5.6),
            to: 3.0,
            wide,
            high: wide,
            widest: 0.35,
            tail: 0.35,
            canopy: (0.05, 0.35),
            ..HULL
        };
        // Four wings, two up and two down, or one pair behind the other.
        let span = self.r(3.2, 4.4);
        let (chord, lift) = (self.r(0.8, 1.6), self.r(1.2, 2.6));
        let apart = self.r(0.0, 2.2);
        for (y, z) in [(lift, -0.8), (-1.4, -0.8 + apart)] {
            self.wing(Wing {
                x: (0.0, span),
                front: (z, z + 0.5),
                back: (z + chord + 0.6, z + chord),
                y: (0.1, y),
                thick: 0.25,
            });
        }
        if self.chance(0.5) {
            self.rod(span - 0.1, lift, -3.2, 0.6, Edge);
        }
        // A long thin tail.
        self.block([0.0, -0.13, 2.0], [0.25, 0.13, 6.2], Main);
        self.block([0.0, -0.25, 6.0], [0.4, 0.5, 6.4], Edge);
        let r = self.r(0.5, 0.75);
        self.engine(wide + 0.3, 0.0, (-0.6, 2.8), r);
        self.hull(h);
    }

    fn tug(&mut self) {
        let (wide, high) = (self.r(1.2, 1.6), self.r(1.1, 1.5));
        self.hull(Hull {
            from: -3.6,
            to: 3.6,
            wide,
            high,
            y: high - 1.0,
            widest: 0.35,
            tail: 1.0,
            square: true,
            canopy: (0.12, 0.42),
            ..HULL
        });
        let (x, r) = (self.r(2.4, 3.1), self.r(0.9, 1.25));
        self.engine(x, 0.2, (-self.marks.pitch, 4.9), r);
        self.block([0.0, -0.4, 0.0], [x, 0.6, 1.8], Metal);
        // Its arms ahead, a bumper between them or claws.
        let reach = self.r(4.6, 5.8);
        self.block(
            [wide * 0.7, -0.6, -reach],
            [wide * 0.7 + 0.3, -0.2, -2.0],
            Metal,
        );
        if self.chance(0.5) {
            self.block([0.0, -0.8, -reach - 0.4], [wide + 0.8, 0.1, -reach], Second);
            self.block(
                [0.0, -0.4, -reach - 0.5],
                [wide + 0.8, -0.2, -reach - 0.4],
                Edge,
            );
        } else {
            self.block(
                [wide * 0.4, -0.6, -reach - 0.6],
                [wide * 0.7 + 0.3, -0.2, -reach],
                Edge,
            );
        }
        // A cage over its back.
        if self.chance(0.6) {
            for z in [0.4, 1.8, 3.2] {
                self.shape([0.0, 0.0, z], [wide, high * 2.3, z + 0.25], |x, y, _| {
                    let d = (x / wide).powi(2) + (y / (high * 2.3)).powi(2);
                    (0.72..1.0).contains(&d).then_some(Trim)
                });
            }
        }
        self.trimmings(high * 1.6, wide, 3.6);
    }

    fn lone_wolf(&mut self) {
        // Nothing of it is the same on both sides.
        self.both = false;
        let side = if self.chance(0.5) { 1.0 } else { -1.0 };
        let wide = self.r(1.1, 1.6);
        let (long, high) = (self.r(4.4, 6.0), self.r(0.7, 1.0));
        self.hull(Hull {
            from: -long,
            wide,
            high,
            widest: 0.55,
            canopy: (0.0, 0.0),
            ..HULL
        });
        let x = side * self.r(2.6, 3.4);
        let at = self.r(-3.4, 0.4);
        // The cockpit, out on an arm.
        let (lo, hi) = (x.min(0.0), x.max(0.0));
        self.block([lo, -0.2, at + 0.6], [hi, 0.2, at + 1.6], Metal);
        self.hull(Hull {
            x,
            from: at - 1.6,
            to: at + 2.6,
            wide: 0.85,
            high: 0.85,
            canopy: (0.05, 0.55),
            ..HULL
        });
        // On the other side, an engine or a long wing.
        let out = -side * self.r(1.8, 3.0);
        let (lo, hi) = (out.min(0.0), out.max(0.0));
        self.block([lo, -0.25, 1.6], [hi, 0.1, 3.4], Second);
        let r = self.r(0.7, 1.0);
        self.engine(out, 0.0, (0.2, 5.2), r);
        self.engine(0.2 * side, 0.0, (3.0, 5.6), 0.8);
        if self.chance(0.6) {
            let high = self.r(1.4, 3.0);
            self.fin(out, 0.4, (2.4, 4.6), high, 0.6);
        }
        if self.chance(0.6) {
            self.rod(-side * wide * 0.8, 0.2, -6.4, 0.0, Edge);
        }
        self.both = true;
    }

    fn windjammer(&mut self) {
        let wide = self.r(0.8, 1.2);
        let h = Hull {
            from: -5.8,
            to: 5.0,
            wide,
            high: 0.85,
            widest: 0.5,
            tail: self.r(0.6, 1.0),
            canopy: (0.62, 0.78),
            ..HULL
        };
        // Its sails, one behind the other on their masts.
        let masts = 1 + self.one_of(3) as i32;
        let tall = self.r(3.0, 4.6);
        let twin = self.chance(0.45);
        let marks = self.marks;
        for k in 0..masts {
            let foot = 2.6 - k as f32 * (6.0 / masts as f32);
            let chord = (5.4 / masts as f32).min(3.4);
            let high = tall * (1.0 - 0.14 * k as f32);
            let spread = if twin { 0.42 } else { 0.0 };
            self.shape(
                [0.0, 0.2, foot - chord],
                [spread * high + 0.2, high + 0.6, foot + 0.4],
                |x, y, z| {
                    let u = (y - 0.2) / high;
                    if (x - spread * (y - 0.2)).abs() > 0.13 || u > 1.0 {
                        return None;
                    }
                    // Bellied, narrower to its top.
                    let front = foot - chord * (1.0 - u * 0.75) + chord * 0.2 * (u * 3.0).fract();
                    if z < front || z > foot + 0.1 {
                        return None;
                    }
                    Some(if z > foot - 0.2 {
                        Metal
                    } else if (u * 5.0).fract() < 0.12 {
                        Edge
                    } else if marks.kind < 3 {
                        Main
                    } else {
                        Second
                    })
                },
            );
        }
        let r = self.r(0.45, 0.7);
        self.engine(wide, -0.1, (2.8, 5.5), r);
        self.hull(h);
        // Its bowsprit.
        self.rod(0.0, 0.25, -6.5, -4.6, Edge);
        if self.chance(0.5) {
            self.wings(wide, 1.5);
        }
    }

    /// Within its bounds, in one piece round its core, on its feet.
    fn finish(mut self) -> BTreeMap<[i32; 3], Part> {
        // The post is well inside.
        for z in -2..=2i32 {
            for y in -1..=2i32 {
                for x in -1..=1i32 {
                    self.cells.entry([x, y, z]).or_insert(Dark);
                }
            }
        }
        let cells = &mut self.cells;
        cells.retain(|[x, y, z], _| {
            x.abs() <= ASIDE && z.abs() <= ALONG && (FEET + 1..=UP).contains(y)
        });
        // What floats apart is left out.
        let mut held: BTreeSet<[i32; 3]> = BTreeSet::from([[0, 0, 0]]);
        let mut next = VecDeque::from([[0, 0, 0]]);
        while let Some([x, y, z]) = next.pop_front() {
            for k in 0..27 {
                let near = [x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1];
                if cells.contains_key(&near) && held.insert(near) {
                    next.push_back(near);
                }
            }
        }
        cells.retain(|at, _| held.contains(at));
        // Four feet, under what there is farthest out that can bear them.
        for z in [-10i32, 11] {
            let span = |z: i32| {
                (2..=11i32).rev().find(|x| {
                    [*x, -x]
                        .iter()
                        .all(|x| (FEET + 1..=1).any(|y| cells.contains_key(&[*x, y, z])))
                })
            };
            let Some((x, z)) = (0..8).find_map(|k| {
                let z = z - z.signum() * k;
                span(z).map(|x| (x, z))
            }) else {
                continue;
            };
            for x in [x, -x] {
                let hull = (FEET + 1..=1)
                    .find(|y| cells.contains_key(&[x, *y, z]))
                    .unwrap_or(1);
                for y in FEET..hull {
                    let part = if y == FEET { Metal } else { Dark };
                    cells.insert([x, y, z], part);
                    if y == FEET {
                        cells.insert([x, y, z - 1], part);
                        cells.insert([x, y, z + 1], part);
                    }
                }
            }
        }
        cells.remove(&[0, 0, 0]);
        self.cells
    }
}

/// How high a fin at the end of a wing is, for its span, metres.
fn fin_height(span: f32) -> f32 {
    0.7 + span * 0.3
}

/// How far the top of something so high leans back, metres.
fn lean_of(high: f32) -> f32 {
    high * 0.45
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ship_is_whole_and_fits_its_pad() {
        let mut shapes = BTreeSet::new();
        for model in 0..MODELS.len() as u8 {
            for seed in 0..40u32 {
                let design = Design {
                    model,
                    livery: (seed % u32::from(LIVERIES)) as u8,
                    seed,
                };
                let voxels = design.voxels();
                let name = format!("{} {seed}", design.model_name(false));
                assert!(
                    (900..16_000).contains(&voxels.len()),
                    "{name}: {}",
                    voxels.len()
                );
                let all: BTreeSet<[i32; 3]> = voxels.iter().map(|(at, _)| *at).collect();
                assert!(!all.contains(&[0; 3]) && all.contains(&[0, 1, 0]), "{name}");
                assert_eq!(all.iter().map(|p| p[1]).min(), Some(FEET), "{name}");
                assert!(all.iter().all(|p| p[0].abs() <= ASIDE), "{name}");
                assert!(all.iter().all(|p| p[2].abs() <= ALONG), "{name}");
                // On at least two feet each side.
                let feet: BTreeSet<[i32; 3]> =
                    all.iter().filter(|p| p[1] == FEET).copied().collect();
                assert!(feet.iter().any(|p| p[0] > 0) && feet.iter().any(|p| p[0] < 0));
                assert!(feet.len() >= 12, "{name}: {} feet", feet.len());
                // In one piece, its core with it.
                let around: std::collections::HashSet<[i32; 3]> = all.iter().copied().collect();
                let mut held = std::collections::HashSet::from([[0, 0, 0]]);
                let mut next = vec![[0, 0, 0]];
                while let Some([x, y, z]) = next.pop() {
                    for k in 0..27 {
                        let near = [x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1];
                        if around.contains(&near) && held.insert(near) {
                            next.push(near);
                        }
                    }
                }
                assert_eq!(held.len(), all.len() + 1, "{name} is in pieces");
                shapes.insert(all);
                assert_eq!(design.voxels(), voxels);
            }
        }
        // (Almost) no two alike.
        assert!(shapes.len() > MODELS.len() * 39);
    }

    #[test]
    fn designs_drawn_at_random_are_sane_and_many() {
        let all: BTreeSet<(u8, u8)> = (0..500)
            .map(Design::random)
            .inspect(|d| assert!(d.is_sane()))
            .map(|d| (d.model, d.livery))
            .collect();
        assert!(all.len() > 120, "{}", all.len());
    }
}
