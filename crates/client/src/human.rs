//! How people are made: their bodies sculpted by code, once, and shared by everyone. Each part (a
//! torso, a head, a hand...) is a field of rounded shapes melted into each other (muscles, a jaw, a
//! nose, fingers, the plates of a suit), whose surface is then drawn with small faces; each point
//! of it knows what it is of (skin, suit, hair...), and takes its colour from who wears it.
//!
//! A body faces -z and stands on y = 0, about 1.8 m tall. The players' are drawn part by part, for
//! their joints to turn ([`crate::avatar`]); those of the station's people are posed once, all in
//! one mesh ([`crate::station`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Where the joints are: the hips' height, a leg's place beside the middle, the knee under the
/// hip; from the hips, the shoulders and the neck; the elbow under the shoulder.
pub const HIP: f32 = 0.93;
pub const LEG: f32 = 0.095;
pub const KNEE: f32 = -0.43;
pub const SHOULDER: Vec3 = Vec3::new(0.19, 0.49, 0.01);
pub const NECK: f32 = 0.55;
pub const ELBOW: f32 = -0.29;

/// What a point of a body is of: an index into the colours of who wears it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Of {
    Suit,
    Plates,
    Dark,
    Sole,
    Metal,
    Skin,
    Lips,
    Hair,
    Glove,
}

/// The colours of someone, linear, by [`Of`].
pub type Colors = [[f32; 3]; 9];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cut {
    Shaved,
    Short,
    Long,
    Bun,
    Swept,
    Curly,
}

pub const CUTS: [Cut; 6] = [
    Cut::Shaved,
    Cut::Short,
    Cut::Long,
    Cut::Bun,
    Cut::Swept,
    Cut::Curly,
];

/// The parts of a body; `true`: on the right. The build (0 broader in the shoulders, 1 in the
/// hips) changes the torso and the head.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part {
    Torso {
        build: u8,
        coat: bool,
    },
    Head {
        build: u8,
        cut: Cut,
    },
    UpperArm(bool),
    /// From the elbow, without the hand.
    Forearm(bool),
    Hand(bool),
    Thigh(bool),
    /// From the knee, with the foot.
    Shin(bool),
}

#[derive(Clone, Copy)]
enum Form {
    /// From a point to another, a radius at each.
    Cone(Vec3, Vec3, f32, f32),
    Egg(Vec3, Vec3),
    /// A ring about the y axis, flattened along z.
    Ring(Vec3, f32, f32, f32),
}

impl Form {
    fn far(&self, p: Vec3) -> f32 {
        match *self {
            Form::Cone(a, b, ra, rb) => {
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
                p.distance(a + ab * t) - (ra + (rb - ra) * t)
            }
            Form::Egg(c, r) => {
                let q = p - c;
                let k0 = (q / r).length();
                let k1 = (q / (r * r)).length();
                if k1 < 1e-6 {
                    -r.min_element()
                } else {
                    k0 * (k0 - 1.0) / k1
                }
            }
            Form::Ring(c, radius, tube, flat) => {
                let q = p - c;
                let round = Vec2::new(q.x, q.z / flat).length() - radius;
                Vec2::new(round * flat.max(0.7), q.y).length() - tube
            }
        }
    }
}

/// A shape of a part: what it is of, how softly it melts into those before it (metres).
struct Shape {
    form: Form,
    of: Of,
    soft: f32,
    /// Taken away rather than added.
    cut: bool,
}

/// A part being made: its shapes, then what is painted over and trimmed.
struct Field {
    shapes: Vec<Shape>,
    /// How the surface is moved, and what it is of, where it is not as the shapes say.
    trim: fn(Vec3, f32) -> f32,
    paint: fn(Vec3, Of) -> Of,
    hair: Option<Cut>,
}

fn melt(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

impl Field {
    fn new() -> Self {
        Field {
            shapes: Vec::new(),
            trim: |_, d| d,
            paint: |_, of| of,
            hair: None,
        }
    }

    fn add(&mut self, of: Of, soft: f32, form: Form) {
        let cut = false;
        self.shapes.push(Shape {
            form,
            of,
            soft,
            cut,
        });
    }

    fn take(&mut self, soft: f32, form: Form) {
        self.shapes.push(Shape {
            form,
            of: Of::Skin,
            soft,
            cut: true,
        });
    }

    /// How far a point is from the surface (less than 0 inside), and what it is of.
    fn at(&self, p: Vec3) -> (f32, Of) {
        let mut d = f32::INFINITY;
        let mut of = (f32::INFINITY, Of::Skin);
        for s in &self.shapes {
            let here = s.form.far(p);
            if s.cut {
                d = -melt(-d, here, s.soft);
                continue;
            }
            d = if d.is_finite() {
                melt(d, here, s.soft)
            } else {
                here
            };
            if here < of.0 {
                of = (here, s.of);
            }
        }
        let d = (self.trim)(p, d);
        let mut of = (self.paint)(p, of.1);
        if let Some(cut) = self.hair {
            let hair = hair(cut, p);
            if hair < d {
                of = Of::Hair;
            }
            return (d.min(hair), of);
        }
        (d, of)
    }
}

/// How far the hair is, in the head's frame.
fn hair(cut: Cut, p: Vec3) -> f32 {
    let egg = |c: [f32; 3], r: [f32; 3]| Form::Egg(c.into(), r.into()).far(p);
    // Over the forehead, before the ears and down to the nape.
    let line = |y: f32| -((p.y - y) + (p.z + 0.05) * 0.85) / 1.31;
    let angle = p.x.atan2(p.z + 0.02);
    let strands = (angle * 34.0 + p.y * 25.0).sin() * 0.0012;
    match cut {
        Cut::Shaved => egg([0.0, 0.212, 0.021], [0.0785, 0.0895, 0.0945]).max(line(0.222)),
        Cut::Short => {
            let cap = egg([0.0, 0.218, 0.022], [0.084, 0.096, 0.1]) + strands;
            cap.max(line(0.232))
        }
        Cut::Long => {
            let cap = egg([0.0, 0.217, 0.024], [0.087, 0.096, 0.101]) + strands;
            let fall = egg([0.0, 0.09, 0.055], [0.092, 0.16, 0.05]) + strands;
            melt(cap.max(line(0.236)), fall, 0.03)
        }
        Cut::Bun => {
            let cap = egg([0.0, 0.216, 0.023], [0.081, 0.093, 0.099]) + strands;
            let bun = p.distance(Vec3::new(0.0, 0.262, 0.125)) - 0.036 + strands;
            melt(cap.max(line(0.234)), bun, 0.014)
        }
        Cut::Swept => {
            // Close at the sides, high and thrown back on top.
            let sides = egg([0.0, 0.212, 0.022], [0.0795, 0.0895, 0.0955]).max(line(0.222));
            let top = egg([0.008, 0.272, 0.0], [0.062, 0.046, 0.094])
                + (p.x * 190.0 + p.z * 30.0).sin() * 0.0018;
            melt(sides, top, 0.02)
        }
        Cut::Curly => {
            let curls = (p.x * 130.0).sin() * (p.y * 130.0).sin() * (p.z * 130.0).sin() * 0.006;
            let cap = egg([0.0, 0.228, 0.03], [0.101, 0.104, 0.11]) + curls;
            cap.max(line(0.228))
        }
    }
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn torso(build: u8, coat: bool) -> Field {
    let mut f = Field::new();
    let hips = if build == 1 { 1.05 } else { 1.0 };
    let wide = if build == 1 { 0.92 } else { 1.0 };
    use Form::*;
    f.add(
        Of::Suit,
        0.0,
        Egg(v(0.0, 0.0, 0.004), v(0.168 * hips, 0.115, 0.112)),
    );
    f.add(Of::Suit, 0.09, Egg(v(0.0, 0.17, 0.0), v(0.13, 0.15, 0.092)));
    f.add(
        Of::Suit,
        0.07,
        Egg(v(0.0, 0.36, 0.008), v(0.16 * wide, 0.17, 0.115)),
    );
    let s = 0.155 * wide;
    f.add(
        Of::Suit,
        0.07,
        Cone(v(-s, 0.485, 0.01), v(s, 0.485, 0.01), 0.058, 0.058),
    );
    f.add(
        Of::Suit,
        0.05,
        Cone(v(0.0, 0.46, 0.025), v(0.0, 0.56, 0.012), 0.08, 0.057),
    );
    for x in [-1.0, 1.0] {
        // The chest, the shoulder blades, the seat.
        let (c, r) = if build == 1 {
            (v(0.066 * x, 0.355, -0.078), v(0.062, 0.06, 0.056))
        } else {
            (v(0.07 * x, 0.4, -0.068), v(0.082, 0.062, 0.046))
        };
        f.add(Of::Suit, 0.035, Egg(c, r));
        f.add(
            Of::Suit,
            0.04,
            Egg(v(0.075 * x, 0.4, 0.085), v(0.065, 0.085, 0.04)),
        );
        f.add(
            Of::Suit,
            0.04,
            Egg(v(0.075 * x, -0.03, 0.06), v(0.085, 0.09, 0.07)),
        );
    }
    if coat {
        f.add(
            Of::Suit,
            0.03,
            Cone(v(0.0, 0.05, 0.0), v(0.0, -0.33, 0.0), 0.142, 0.178),
        );
        f.trim = |p, d| d.max(-0.36 - p.y).max(p.z.abs() - 0.15);
        f.paint = |p, of| match () {
            // Its opening, its hem, its belt.
            _ if p.z < 0.0 && p.x.abs() < 0.012 => Of::Plates,
            _ if p.y < -0.335 => Of::Plates,
            _ if (0.085..0.125).contains(&p.y) => Of::Dark,
            _ => of,
        };
    } else {
        // Plates: the breast, the back, the hips; a belt.
        f.add(
            Of::Plates,
            0.006,
            Egg(v(0.0, 0.435, -0.012), v(0.148 * wide, 0.085, 0.118)),
        );
        for x in [-1.0, 1.0] {
            f.add(
                Of::Plates,
                0.006,
                Egg(v(0.135 * x, -0.01, 0.0), v(0.045, 0.07, 0.075)),
            );
        }
        f.paint = |p, of| match () {
            _ if (0.085..0.128).contains(&p.y) && p.x.abs() < 0.03 && p.z < 0.0 => Of::Metal,
            _ if (0.085..0.128).contains(&p.y) => Of::Dark,
            // Seams down the sides.
            _ if of == Of::Suit && (p.x.abs() - 0.112).abs() < 0.006 && p.y > 0.13 => Of::Dark,
            _ if of == Of::Plates && p.x.abs() < 0.006 && p.y > 0.3 => Of::Dark,
            _ => of,
        };
    }
    f.add(
        Of::Metal,
        0.004,
        Ring(v(0.0, 0.57, 0.008), 0.066, 0.013, 1.0),
    );
    f
}

fn head(build: u8, cut: Cut) -> Field {
    let mut f = Field::new();
    use Form::*;
    let fine = build == 1;
    let jaw = if fine { 0.047 } else { 0.055 };
    f.add(
        Of::Skin,
        0.0,
        Egg(v(0.0, 0.205, 0.018), v(0.075, 0.087, 0.091)),
    );
    f.add(
        Of::Skin,
        0.04,
        Egg(v(0.0, 0.147, -0.028), v(jaw, 0.058, 0.056)),
    );
    let chin = if fine { 0.016 } else { 0.021 };
    f.add(
        Of::Skin,
        0.03,
        Egg(v(0.0, 0.102, -0.062), v(chin * 1.2, chin * 0.9, chin)),
    );
    f.add(
        Of::Skin,
        0.03,
        Cone(v(0.0, -0.03, 0.016), v(0.0, 0.11, 0.008), 0.054, 0.049),
    );
    for x in [-1.0, 1.0] {
        f.add(
            Of::Skin,
            0.025,
            Egg(v(0.037 * x, 0.158, -0.05), v(0.024, 0.02, 0.022)),
        );
        f.add(
            Of::Skin,
            0.02,
            Egg(v(0.047 * x, 0.122, -0.012), v(0.014, 0.024, 0.03)),
        );
    }
    let brow = if fine { 0.0115 } else { 0.0145 };
    f.add(
        Of::Skin,
        0.022,
        Cone(
            v(-0.034, 0.206, -0.066),
            v(0.034, 0.206, -0.066),
            brow,
            brow,
        ),
    );
    for x in [-1.0, 1.0] {
        f.take(
            0.014,
            Egg(v(0.0315 * x, 0.183, -0.094), v(0.019, 0.013, 0.018)),
        );
    }
    // The nose: its bridge, its tip, its wings.
    let tip = if fine { 0.0095 } else { 0.0115 };
    f.add(
        Of::Skin,
        0.012,
        Cone(v(0.0, 0.198, -0.076), v(0.0, 0.158, -0.098), 0.006, tip),
    );
    for x in [-1.0, 1.0] {
        f.add(
            Of::Skin,
            0.006,
            Egg(v(0.0105 * x, 0.153, -0.088), v(0.0075, 0.0065, 0.009)),
        );
    }
    // The mouth.
    f.add(
        Of::Skin,
        0.012,
        Egg(v(0.0, 0.127, -0.071), v(0.026, 0.017, 0.016)),
    );
    let full = if fine { 0.0056 } else { 0.0045 };
    f.add(
        Of::Lips,
        0.003,
        Egg(v(0.0, 0.1315, -0.0835), v(0.021, full, 0.0062)),
    );
    f.add(
        Of::Lips,
        0.003,
        Egg(v(0.0, 0.1225, -0.0825), v(0.018, full * 1.15, 0.0068)),
    );
    for x in [-1.0f32, 1.0] {
        // The lids, the brows, the ears.
        let eye = v(0.0315 * x, 0.1835, -0.0715);
        f.add(
            Of::Skin,
            0.003,
            Egg(eye + v(0.0, 0.0085, -0.001), v(0.0165, 0.0072, 0.0138)),
        );
        f.add(
            Of::Skin,
            0.003,
            Egg(eye + v(0.0, -0.0098, 0.0), v(0.0155, 0.005, 0.013)),
        );
        let thin = if fine { 0.0026 } else { 0.0038 };
        let (inner, outer) = (v(0.0165 * x, 0.2015, -0.0845), v(0.048 * x, 0.206, -0.0695));
        f.add(Of::Hair, 0.002, Cone(inner, outer, thin, thin * 0.7));
        f.add(
            Of::Skin,
            0.006,
            Egg(v(0.0765 * x, 0.176, 0.016), v(0.0085, 0.028, 0.0175)),
        );
        f.take(
            0.006,
            Egg(v(0.087 * x, 0.178, 0.011), v(0.006, 0.016, 0.009)),
        );
    }
    f.hair = Some(cut);
    f
}

fn upper_arm(x: f32) -> Field {
    let mut f = Field::new();
    use Form::*;
    f.add(
        Of::Suit,
        0.0,
        Cone(v(0.0, 0.0, 0.0), v(0.0, ELBOW, 0.0), 0.053, 0.041),
    );
    f.add(
        Of::Suit,
        0.03,
        Egg(v(0.012 * x, -0.03, 0.0), v(0.056, 0.08, 0.062)),
    );
    f.add(
        Of::Suit,
        0.03,
        Egg(v(0.0, -0.15, -0.014), v(0.042, 0.085, 0.043)),
    );
    f.add(
        Of::Suit,
        0.03,
        Egg(v(0.0, -0.14, 0.018), v(0.04, 0.09, 0.038)),
    );
    // The shoulder's plate.
    f.add(
        Of::Plates,
        0.004,
        Egg(v(0.02 * x, -0.006, 0.0), v(0.058, 0.062, 0.07)),
    );
    f.paint = |p, of| match () {
        _ if (-0.215..-0.2).contains(&p.y) => Of::Dark,
        _ => of,
    };
    f
}

fn forearm(x: f32) -> Field {
    let mut f = Field::new();
    use Form::*;
    f.add(
        Of::Suit,
        0.0,
        Cone(v(0.0, 0.0, 0.0), v(0.0, -0.245, 0.0), 0.041, 0.028),
    );
    f.add(
        Of::Suit,
        0.03,
        Egg(v(0.004 * x, -0.07, 0.0), v(0.043, 0.085, 0.045)),
    );
    // Its guard, and the glove's cuff.
    f.add(
        Of::Plates,
        0.003,
        Cone(v(0.003 * x, -0.09, 0.0), v(0.0, -0.185, 0.0), 0.0475, 0.04),
    );
    f.add(
        Of::Glove,
        0.003,
        Cone(v(0.0, -0.225, 0.0), v(0.0, -0.25, 0.0), 0.034, 0.033),
    );
    f
}

fn hand(x: f32) -> Field {
    let mut f = Field::new();
    use Form::*;
    // Its palm toward the body, its fingers a little closed.
    let inward = -x;
    f.add(
        Of::Glove,
        0.0,
        Cone(v(0.0, -0.235, 0.0), v(0.0, -0.265, 0.0), 0.027, 0.024),
    );
    f.add(
        Of::Glove,
        0.02,
        Egg(v(0.0, -0.3, -0.002), v(0.0175, 0.05, 0.041)),
    );
    for (z, long, thick) in [
        (-0.029, 0.066, 0.0098),
        (-0.0095, 0.074, 0.0102),
        (0.0105, 0.069, 0.0098),
        (0.0285, 0.054, 0.0086),
    ] {
        let knuckle = v(0.0, -0.335, z);
        let middle = knuckle + v(0.005 * inward, -long * 0.5, z * 0.05);
        let end = middle + v(0.016 * inward, -long * 0.42, 0.0);
        f.add(Of::Glove, 0.006, Cone(knuckle, middle, thick, thick * 0.94));
        f.add(
            Of::Glove,
            0.004,
            Cone(middle, end, thick * 0.94, thick * 0.8),
        );
    }
    let root = v(0.006 * inward, -0.278, -0.03);
    let bend = v(0.016 * inward, -0.318, -0.052);
    f.add(Of::Glove, 0.012, Cone(root, bend, 0.0135, 0.0115));
    f.add(
        Of::Glove,
        0.004,
        Cone(
            bend,
            bend + v(0.006 * inward, -0.03, -0.004),
            0.0115,
            0.0092,
        ),
    );
    f
}

fn thigh(x: f32) -> Field {
    let mut f = Field::new();
    use Form::*;
    f.add(
        Of::Suit,
        0.0,
        Cone(v(0.0, 0.0, 0.0), v(0.0, KNEE, 0.0), 0.085, 0.053),
    );
    f.add(
        Of::Suit,
        0.04,
        Egg(v(0.008 * x, -0.17, -0.02), v(0.07, 0.15, 0.068)),
    );
    f.add(
        Of::Suit,
        0.04,
        Egg(v(0.0, -0.2, 0.025), v(0.06, 0.14, 0.055)),
    );
    f.paint = |p, of| match () {
        // A strap, and a pocket on it.
        _ if (-0.2..-0.17).contains(&p.y) => Of::Dark,
        _ => of,
    };
    f
}

fn shin(x: f32) -> Field {
    let mut f = Field::new();
    use Form::*;
    f.add(
        Of::Suit,
        0.0,
        Cone(v(0.0, 0.0, 0.0), v(0.0, -0.4, 0.008), 0.053, 0.036),
    );
    f.add(
        Of::Suit,
        0.03,
        Egg(v(0.003 * x, -0.12, 0.022), v(0.049, 0.105, 0.046)),
    );
    f.add(
        Of::Plates,
        0.005,
        Egg(v(0.0, 0.0, -0.028), v(0.043, 0.06, 0.037)),
    );
    f.add(
        Of::Plates,
        0.004,
        Cone(v(0.0, -0.1, -0.014), v(0.0, -0.2, -0.008), 0.044, 0.038),
    );
    // The boot: its leg, its heel, its foot.
    f.add(
        Of::Dark,
        0.004,
        Cone(v(0.0, -0.255, 0.006), v(0.0, -0.42, 0.01), 0.051, 0.043),
    );
    f.add(
        Of::Dark,
        0.03,
        Egg(v(0.0, -0.455, 0.03), v(0.04, 0.05, 0.05)),
    );
    f.add(
        Of::Dark,
        0.035,
        Cone(
            v(0.0, -0.45, -0.01),
            v(0.006 * x, -0.472, -0.135),
            0.047,
            0.036,
        ),
    );
    f.trim = |p, d| d.max(-0.5 - p.y);
    f.paint = |p, of| match () {
        _ if p.y < -0.478 => Of::Sole,
        _ if (-0.29..-0.275).contains(&p.y) => Of::Metal,
        _ => of,
    };
    f
}

/// A part's surface.
pub struct Sculpted {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    of: Vec<Of>,
    indices: Vec<u32>,
}

impl Part {
    fn field(self) -> Field {
        let side = |right: bool| if right { 1.0 } else { -1.0 };
        match self {
            Part::Torso { build, coat } => torso(build, coat),
            Part::Head { build, cut } => head(build, cut),
            Part::UpperArm(right) => upper_arm(side(right)),
            Part::Forearm(right) => forearm(side(right)),
            Part::Hand(right) => hand(side(right)),
            Part::Thigh(right) => thigh(side(right)),
            Part::Shin(right) => shin(side(right)),
        }
    }

    /// The box it is in, and how small its faces are, finely made or not.
    fn frame(self, fine: bool) -> (Vec3, Vec3, f32) {
        let k = if fine { 1.0 } else { 1.7 };
        match self {
            Part::Torso { .. } => (v(-0.26, -0.4, -0.2), v(0.26, 0.63, 0.2), 0.0125 * k),
            Part::Head { .. } => (v(-0.13, -0.1, -0.14), v(0.13, 0.35, 0.18), 0.0046 * k),
            Part::UpperArm(_) => (v(-0.1, -0.36, -0.1), v(0.1, 0.08, 0.1), 0.0115 * k),
            Part::Forearm(_) => (v(-0.07, -0.31, -0.07), v(0.07, 0.06, 0.07), 0.0095 * k),
            Part::Hand(_) => (v(-0.06, -0.43, -0.09), v(0.06, -0.19, 0.06), 0.0052 * k),
            Part::Thigh(_) => (v(-0.12, -0.5, -0.12), v(0.12, 0.1, 0.12), 0.0135 * k),
            Part::Shin(_) => (v(-0.08, -0.52, -0.2), v(0.08, 0.08, 0.1), 0.0115 * k),
        }
    }

    /// Its surface, sculpted the first time it is asked for.
    pub fn sculpted(self, fine: bool) -> Arc<Sculpted> {
        type Made = Mutex<HashMap<(Part, bool), Arc<Sculpted>>>;
        static MADE: OnceLock<Made> = OnceLock::new();
        let made = MADE.get_or_init(Default::default);
        let mut made = made.lock().unwrap_or_else(|e| e.into_inner());
        made.entry((self, fine))
            .or_insert_with(|| {
                let (min, max, cell) = self.frame(fine);
                Arc::new(sculpt(&self.field(), min, max, cell))
            })
            .clone()
    }
}

/// The surface of a field, by a net of points: one in each small cube it goes through, joined to
/// its neighbours'.
fn sculpt(field: &Field, min: Vec3, max: Vec3, cell: f32) -> Sculpted {
    // Cubes looked at by blocks: far from the surface, a whole block is passed over.
    const BLOCK: i32 = 6;
    let size = ((max - min) / cell).ceil().as_ivec3() + 1;
    let blocks = (size + BLOCK - 1) / BLOCK;
    let place = |c: IVec3| min + c.as_vec3() * cell;
    let index = |c: IVec3| (c.x + size.x * (c.y + size.y * c.z)) as usize;
    let mut far = vec![1.0f32; (size.x * size.y * size.z) as usize];
    let reach = cell * BLOCK as f32 * 0.5 * 1.9;
    for z in 0..blocks.z {
        for y in 0..blocks.y {
            for x in 0..blocks.x {
                let first = IVec3::new(x, y, z) * BLOCK;
                let middle = place(first) + Vec3::splat(cell * (BLOCK - 1) as f32 * 0.5);
                let there = field.at(middle).0;
                // (The fields of eggs are not quite distances: with some room.)
                let passed = there.abs() > reach * 1.5;
                for c in (0..BLOCK * BLOCK * BLOCK)
                    .map(|i| first + IVec3::new(i % BLOCK, i / BLOCK % BLOCK, i / (BLOCK * BLOCK)))
                {
                    if c.cmplt(size).all() {
                        far[index(c)] = if passed { there } else { field.at(place(c)).0 };
                    }
                }
            }
        }
    }
    let mut out = Sculpted {
        positions: Vec::new(),
        normals: Vec::new(),
        of: Vec::new(),
        indices: Vec::new(),
    };
    let corner = |i: i32| IVec3::new(i & 1, i >> 1 & 1, i >> 2);
    let mut points: HashMap<IVec3, u32> = HashMap::new();
    for z in 0..size.z - 1 {
        for y in 0..size.y - 1 {
            for x in 0..size.x - 1 {
                let c = IVec3::new(x, y, z);
                let d: [f32; 8] = std::array::from_fn(|i| far[index(c + corner(i as i32))]);
                let inside = d.iter().filter(|d| **d < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                // The middle of where the surface crosses the cube's edges.
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                for a in 0..8usize {
                    for axis in 0..3 {
                        let b = a | 1 << axis;
                        if b != a && (d[a] < 0.0) != (d[b] < 0.0) {
                            let t = d[a] / (d[a] - d[b]);
                            let (p, q) = (corner(a as i32).as_vec3(), corner(b as i32).as_vec3());
                            sum += p.lerp(q, t);
                            count += 1.0;
                        }
                    }
                }
                let mut p = place(c) + sum / count * cell;
                let slope = |p: Vec3| {
                    let e = cell * 0.35;
                    let along = |axis: Vec3| field.at(p + axis * e).0 - field.at(p - axis * e).0;
                    v(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * e)
                };
                // Brought onto the surface itself.
                let s = slope(p);
                let step = s * field.at(p).0 / s.length_squared().max(0.2);
                p -= step.clamp_length_max(cell * 0.5);
                points.insert(c, out.positions.len() as u32);
                out.positions.push(p.to_array());
                out.normals.push(slope(p).normalize_or(Vec3::Y).to_array());
                out.of.push(field.at(p).1);
            }
        }
    }
    // Round each edge of the lattice the surface crosses, a face between the four cubes about it.
    for &c in points.keys() {
        for axis in 0..3 {
            let mut step = IVec3::ZERO;
            step[axis] = 1;
            let (a, b) = (far[index(c)] < 0.0, far[index(c + step)] < 0.0);
            if a == b {
                continue;
            }
            let (mut u, mut w) = (IVec3::ZERO, IVec3::ZERO);
            u[(axis + 1) % 3] = 1;
            w[(axis + 2) % 3] = 1;
            let four = [c, c - u, c - u - w, c - w].map(|c| points.get(&c).copied());
            let [Some(p), Some(q), Some(r), Some(s)] = four else {
                continue;
            };
            out.indices.extend(if a {
                [p, q, r, p, r, s]
            } else {
                [p, r, q, p, s, r]
            });
        }
    }
    out
}

/// A mesh being put together of parts, each placed, in someone's colours.
#[derive(Default)]
pub struct Body {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Body {
    pub fn part(&mut self, part: Part, fine: bool, at: Transform, colors: &Colors) {
        let made = part.sculpted(fine);
        let first = self.positions.len() as u32;
        let turn = at.rotation;
        let place = |p: &[f32; 3]| at.transform_point(Vec3::from(*p)).to_array();
        self.positions.extend(made.positions.iter().map(place));
        self.normals.extend(
            made.normals
                .iter()
                .map(|n| (turn * Vec3::from(*n)).to_array()),
        );
        self.colors.extend(made.of.iter().map(|of| {
            let c = colors[*of as usize];
            [c[0], c[1], c[2], 1.0]
        }));
        self.indices.extend(made.indices.iter().map(|i| first + i));
        if let Part::Head { .. } = part {
            for x in [-1.0, 1.0] {
                self.eye(at, x);
            }
        }
    }

    /// An eye: its white, its iris, its pupil and a glint, as rings about where it looks.
    fn eye(&mut self, head: Transform, x: f32) {
        const ROUND: u32 = 12;
        const RADIUS: f32 = 0.0128;
        let middle = v(0.0315 * x, 0.1835, -0.0725);
        let iris = [0.1, 0.16, 0.2];
        let white = [0.72, 0.7, 0.68];
        let rings: [(f32, [f32; 3]); 8] = [
            (0.0, [0.005; 3]),
            (0.2, [0.005; 3]),
            (0.21, iris),
            (0.45, iris.map(|c| c * 0.6)),
            (0.47, [0.02; 3]),
            (0.5, white),
            (0.9, white),
            (1.4, white.map(|c| c * 0.7)),
        ];
        let first = self.positions.len() as u32;
        for (angle, color) in rings {
            for k in 0..ROUND {
                let turn = Vec2::from_angle(k as f32 / ROUND as f32 * std::f32::consts::TAU);
                let out = v(turn.x * angle.sin(), turn.y * angle.sin(), -angle.cos());
                self.positions
                    .push(head.transform_point(middle + out * RADIUS).to_array());
                self.normals.push((head.rotation * out).to_array());
                self.colors.push([color[0], color[1], color[2], 1.0]);
            }
        }
        for ring in 0..rings.len() as u32 - 1 {
            for k in 0..ROUND {
                let (a, b) = (
                    first + ring * ROUND + k,
                    first + ring * ROUND + (k + 1) % ROUND,
                );
                let (c, d) = (a + ROUND, b + ROUND);
                self.indices.extend([a, b, c, b, d, c]);
            }
        }
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_closed_and_looks_outward() {
        let mut parts = vec![
            Part::Torso {
                build: 0,
                coat: false,
            },
            Part::Torso {
                build: 1,
                coat: true,
            },
        ];
        parts.extend(CUTS.map(|cut| Part::Head { build: 0, cut }));
        for right in [false, true] {
            parts.extend([
                Part::UpperArm(right),
                Part::Forearm(right),
                Part::Hand(right),
                Part::Thigh(right),
                Part::Shin(right),
            ]);
        }
        let mut all = 0;
        for part in parts {
            let made = part.sculpted(false);
            let faces = made.indices.len() / 3;
            assert!((150..16_000).contains(&faces), "{part:?} {faces}");
            all += faces;
            // Each edge between two faces, and only two.
            let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
            let mut outward = 0;
            for t in made.indices.chunks(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    *edges.entry((a.min(b), a.max(b))).or_default() += 1;
                }
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(made.positions[i as usize]));
                let n = Vec3::from(made.normals[t[0] as usize]);
                outward += i32::from((b - a).cross(c - a).dot(n) >= 0.0);
            }
            let open = edges.values().filter(|n| **n % 2 != 0).count();
            assert_eq!(open, 0, "{part:?}");
            assert!(
                outward as f32 > faces as f32 * 0.97,
                "{part:?} {outward} of {faces}"
            );
        }
        assert!(all > 5_000);
    }
}
