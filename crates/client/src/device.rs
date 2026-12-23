//! The active blocks: the logic's gates, the pulse, the activator, a ship's piloting post. Each is
//! a voxel of its grid like any other (solid, aimed at, placed and taken off), but drawn as a small
//! machine: white bevelled corners held by steel, and on every open side a screen set back behind
//! them, where `device.wgsl` draws what the block is, asleep or at work. The activator has a button
//! on its screens, out when it is off and pressed in when it is on; the blocks that look somewhere
//! (lasers, thrusters, seekers...) have their lens on that side, and their other screens' signs
//! point to it.
//!
//! The mesher ([`crate::voxel`]) asks for them here; they go in the same meshes as the rest.

use bevy::asset::embedded_asset;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use mmo_protocol::logic::{Kind, is_lit, way_of};

use crate::voxel::{Faces, Finish, Voxel};

/// What the shader is told a block is, in its vertices' alpha: the kind (the logic's in their
/// order, then these), and what is added to it.
const POST: u8 = 20;
const LINK: u8 = 21;
const BEAM: u8 = 22;
const FLAME: u8 = 23;
const ON: u8 = 32;
const CAP: u8 = 64;

/// The casing, in voxels: the corners' size and bevel, the steel between them, how far in it is
/// and how thick, how deep the screens are and where they start under the steel.
const CORNER: f32 = 0.2;
const BEVEL: f32 = 0.05;
const STEEL_IN: f32 = 0.03;
const STEEL: f32 = 0.14;
const DEPTH: f32 = 0.08;
const SCREEN: f32 = 0.12;

/// The activator's button: its radius, how far it stands out, off and on; and its sides.
const BUTTON: f32 = 0.235;
const OUT: [f32; 2] = [0.03, -0.045];
const SIDES: usize = 20;
/// The lasers' lens: its radius, how far it stands out.
const LENS: f32 = 0.31;
const LENS_OUT: f32 = 0.05;

const WHITE: [f32; 4] = [0.6, 0.64, 0.7, 1.0];
const DARK: [f32; 4] = [0.05, 0.057, 0.07, 1.0];

/// The screens' material: how bright they are; and that of the lasers' beams, added to what is
/// behind them.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct ScreenMaterial {
    #[uniform(0)]
    pub light: Vec4,
    pub added: bool,
}

impl Default for ScreenMaterial {
    fn default() -> Self {
        Self {
            light: Vec4::splat(1.0),
            added: false,
        }
    }
}

impl Material for ScreenMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/device.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.added {
            AlphaMode::Add
        } else {
            AlphaMode::Opaque
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

pub struct DevicePlugin;

impl Plugin for DevicePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "device.wgsl");
        app.add_plugins(MaterialPlugin::<ScreenMaterial>::default());
    }
}

/// A colour with its strongest part at one: what a screen glows with.
fn hue(c: [f32; 4]) -> [f32; 3] {
    let most = c[0].max(c[1]).max(c[2]).max(1e-3);
    [c[0] / most, c[1] / most, c[2] / most]
}

/// The colour and code of a link's light, for the vertices of its mesh.
pub fn link_color(color: [f32; 4], on: bool) -> [f32; 4] {
    let [r, g, b] = hue(color);
    [r, g, b, (LINK + if on { ON } else { 0 }) as f32]
}

/// The same for what goes out of a block at work: a laser's beam, a thruster's flame.
pub fn beam_color(color: [f32; 4], kind: Kind) -> [f32; 4] {
    let [r, g, b] = hue(color);
    let code = match kind {
        Kind::Pull => BEAM,
        Kind::Thruster => FLAME + ON,
        _ => BEAM + ON,
    };
    [r, g, b, code as f32]
}

/// The six sides, in the order the mesher gives which are open: -x, +x, -y, +y, -z, +z.
pub const SIDES_OF: [IVec3; 6] = [
    IVec3::NEG_X,
    IVec3::X,
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
];

/// Where a block goes: its middle and the size of a voxel, metres.
#[derive(Clone, Copy)]
pub struct Spot {
    pub center: Vec3,
    pub scale: f32,
}

/// One block's faces, added to those of its grid: `color` its paint's, `open` the sides on
/// nothing or on glass, where a screen shows.
pub fn draw(
    out: &mut HashMap<Finish, Faces>,
    spot: Spot,
    voxel: Voxel,
    color: [f32; 4],
    open: [bool; 6],
) {
    let kind = Kind::of(voxel);
    let on = kind.is_none() || is_lit(voxel);
    let lit = if on { ON } else { 0 };
    let code = kind.map_or(POST, |k| k.index() as u8) + lit;
    let looks = way_of(voxel).map(IVec3::from_array);
    let [r, g, b] = hue(color);
    let light = |code: u8| [r, g, b, code as f32];
    let put = |p: Vec3| spot.center + p * spot.scale;

    // The corners, and the steel from one to the next.
    for corner in 0..8 {
        let side = Vec3::new(
            if corner & 1 == 0 { -1.0 } else { 1.0 },
            if corner & 2 == 0 { -1.0 } else { 1.0 },
            if corner & 4 == 0 { -1.0 } else { 1.0 },
        );
        let faces = out.entry(Finish::Polished).or_default();
        let middle = side * (0.5 - CORNER / 2.0);
        bevelled(faces, &put, middle, Vec3::splat(CORNER / 2.0), BEVEL, WHITE);
    }
    for along in 0..3 {
        let (u, v) = ((along + 1) % 3, (along + 2) % 3);
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let mut middle = Vec3::ZERO;
            middle[u] = su * (0.5 - STEEL_IN - STEEL / 2.0);
            middle[v] = sv * (0.5 - STEEL_IN - STEEL / 2.0);
            let mut half = Vec3::splat(STEEL / 2.0);
            half[along] = 0.5 - CORNER + BEVEL;
            let faces = out.entry(Finish::Metal).or_default();
            bevelled(faces, &put, middle, half, 0.035, DARK);
        }
    }

    // The screens.
    for (normal, _) in SIDES_OF.iter().zip(open).filter(|(_, open)| *open) {
        let n = normal.as_vec3();
        // Up; on a laser's sides, the way it looks.
        let up = match (looks, normal.y) {
            (Some(way), _) if way.dot(*normal) == 0 => way.as_vec3(),
            (_, 0) => Vec3::Y,
            (_, y) => Vec3::NEG_Z * y as f32,
        };
        let right = up.cross(n);
        // (Behind a laser, only the rings of what is at work.)
        let behind = looks == Some(-*normal);
        let shown = if behind { POST + lit } else { code };
        let half = 0.5 - SCREEN;
        let at = n * (0.5 - DEPTH);
        let faces = out.entry(Finish::Screen).or_default();
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        faces.polygon(
            &corners.map(|(x, y)| put(at + (right * x + up * y) * half)),
            n,
            light(shown),
            // (A little of it is under the steel: what is seen of it goes from -1 to 1.)
            Some(&corners.map(|(x, y)| Vec2::new(x, y) * half / (0.5 - STEEL_IN - STEEL))),
        );
        // The button, or the lens: its cap, its bevel and its side.
        let (radius, top, lip) = if kind == Some(Kind::Activator) {
            (BUTTON, 0.5 + OUT[on as usize], 0.02)
        } else if looks == Some(*normal) {
            (LENS, 0.5 + LENS_OUT, 0.05)
        } else {
            continue;
        };
        let round = |k: usize| {
            let (s, c) = (k as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
            (Vec2::new(c, s), right * c + up * s)
        };
        let mut cap = Vec::with_capacity(SIDES);
        let mut uvs = Vec::with_capacity(SIDES);
        for k in 0..SIDES {
            let (uv, way) = round(k);
            cap.push(put(n * top + way * (radius - lip)));
            uvs.push(uv);
        }
        faces.polygon(&cap, n, light(code + CAP), Some(&uvs));
        let faces = out.entry(Finish::Polished).or_default();
        for k in 0..SIDES {
            let ((_, a), (_, b)) = (round(k), round(k + 1));
            let out = (a + b).normalize();
            let ring = |r: f32, h: f32| [put(n * h + a * r), put(n * h + b * r)];
            let [a0, b0] = ring(radius, 0.5 - DEPTH);
            let [a1, b1] = ring(radius, top - lip);
            let [a2, b2] = ring(radius - lip, top);
            faces.polygon(&[a0, b0, b1, a1], out, WHITE, None);
            faces.polygon(&[a1, b1, b2, a2], (out + n).normalize(), WHITE, None);
        }
    }
}

/// A box with its edges and corners cut, `middle` and `half` in voxels from the block's middle.
fn bevelled(
    faces: &mut Faces,
    put: &impl Fn(Vec3) -> Vec3,
    middle: Vec3,
    half: Vec3,
    bevel: f32,
    color: [f32; 4],
) {
    let inner = half - bevel;
    let signs = [-1.0, 1.0];
    for a in 0..3 {
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        for s in signs {
            let mut n = Vec3::ZERO;
            n[a] = s;
            // The side, going round it.
            let side = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
                let mut p = Vec3::ZERO;
                p[a] = s * half[a];
                p[u] = x * inner[u];
                p[v] = y * inner[v];
                put(middle + p)
            });
            faces.polygon(&side, n, color, None);
            // The edge it shares with the next axis's sides.
            for t in signs {
                let mut n = Vec3::ZERO;
                n[a] = s;
                n[u] = t;
                let edge = [(true, -1.0), (true, 1.0), (false, 1.0), (false, -1.0)].map(
                    |(outer, along)| {
                        let mut p = Vec3::ZERO;
                        p[a] = s * if outer { half[a] } else { inner[a] };
                        p[u] = t * if outer { inner[u] } else { half[u] };
                        p[v] = along * inner[v];
                        put(middle + p)
                    },
                );
                faces.polygon(&edge, n.normalize(), color, None);
            }
        }
    }
    for k in 0..8 {
        let s = Vec3::new(signs[k & 1], signs[(k >> 1) & 1], signs[(k >> 2) & 1]);
        let tip = [0, 1, 2].map(|a| {
            let mut p = s * inner;
            p[a] = s[a] * half[a];
            put(middle + p)
        });
        faces.polygon(&tip, s.normalize(), color, None);
    }
}
