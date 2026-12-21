//! The people's bodies: small figures of smooth, simple shapes (capsules, spheres, rings), cheap to
//! draw, in the classic science fiction of the station. Explorers of 2144 in fitted suits of
//! panels: a base colour with white or gunmetal plates over chest, shoulders, forearms and shins,
//! a lit line of their accent colour down the chest, the arms and the legs, a collar ring, a belt,
//! gloves, boots with white soles, a headset round the back of the head. No two alike: the suit's
//! colours, the skin, the hair (its cut and colour), the build come from a seed (their name).
//! A head, a torso, two arms and two legs, each turning about its joint: walking, running and
//! jumping are animated by swinging them.
//!
//! On their back, in a compact pack, they carry the Compas: the small building module that flies
//! out in build mode ([`crate::compas`]).
//!
//! The body faces -z; it stands on y = 0, about 1.8 m tall.

use bevy::prelude::*;

/// The hips' height: the legs hang from them, the torso stands on them.
pub const HIP: f32 = 0.81;
/// The shoulders' height and how far apart.
const SHOULDER: Vec3 = Vec3::new(0.25, 1.37, 0.0);
/// The neck's height.
const NECK: f32 = 1.45;
/// Where the Compas sits in its holder, from the hips.
pub const COMPAS_DOCK: Vec3 = Vec3::new(0.0, 0.5, 0.24);

/// The Compas in its holder on the body's back: hidden while it flies.
#[derive(Component)]
pub struct DockedCompas;

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limb {
    Torso,
    Head,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

/// How the body moves now: on the body's root, set by whatever moves it (the player's walk,
/// or what the server says of someone else), and read by [`animate`].
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub enum Gait {
    Idle,
    /// Walking or running, this many metres a second.
    Moving(f32),
    Jumping,
}

/// The suits' base colours, sRGB.
const SUITS: [[f32; 3]; 8] = [
    [0.88, 0.89, 0.91],
    [0.16, 0.17, 0.2],
    [0.06, 0.1, 0.24],
    [0.3, 0.33, 0.24],
    [0.62, 0.54, 0.42],
    [0.36, 0.06, 0.1],
    [0.05, 0.22, 0.26],
    [0.42, 0.44, 0.48],
];
/// Their accents, lit: cyan, magenta, amber, green, white.
const ACCENTS: [[f32; 3]; 5] = [
    [0.2, 2.6, 3.6],
    [3.0, 0.3, 2.4],
    [3.4, 1.5, 0.2],
    [0.4, 3.0, 0.9],
    [2.6, 2.8, 3.0],
];
/// Skins, from fair to dark.
const SKINS: [[f32; 3]; 6] = [
    [0.93, 0.76, 0.65],
    [0.85, 0.64, 0.5],
    [0.72, 0.52, 0.38],
    [0.58, 0.4, 0.27],
    [0.42, 0.27, 0.17],
    [0.27, 0.17, 0.11],
];
const HAIRS: [[f32; 3]; 7] = [
    [0.03, 0.025, 0.02],
    [0.16, 0.09, 0.04],
    [0.36, 0.2, 0.08],
    [0.72, 0.55, 0.3],
    [0.55, 0.18, 0.07],
    [0.75, 0.75, 0.76],
    [0.1, 0.35, 0.6],
];

/// What a hairdo is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cut {
    Shaved,
    Short,
    Long,
    Bun,
    Crest,
}

/// Who someone looks like, from their seed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    suit: [f32; 3],
    /// Its plates: white, or gunmetal on a white suit.
    plates: [f32; 3],
    accent: [f32; 3],
    skin: [f32; 3],
    hair: [f32; 3],
    cut: Cut,
    /// Broader or slimmer, taller or shorter.
    broad: f32,
    tall: f32,
}

impl Style {
    pub fn of(seed: u64) -> Self {
        let pick =
            |slot: u64, n: usize| (mix(seed ^ slot.wrapping_mul(0x9E37_79B9)) % n as u64) as usize;
        let unit = |slot: u64| (mix(seed.rotate_left(17) ^ slot) % 10_000) as f32 / 10_000.0;
        let suit = SUITS[pick(1, SUITS.len())];
        let light = suit.iter().sum::<f32>() > 2.0;
        Style {
            suit,
            plates: if light {
                [0.2, 0.22, 0.25]
            } else {
                [0.9, 0.91, 0.93]
            },
            accent: ACCENTS[pick(2, ACCENTS.len())],
            skin: SKINS[pick(3, SKINS.len())],
            hair: HAIRS[pick(4, HAIRS.len())],
            cut: [
                Cut::Shaved,
                Cut::Short,
                Cut::Short,
                Cut::Long,
                Cut::Bun,
                Cut::Crest,
            ][pick(5, 6)],
            broad: 0.92 + unit(6) * 0.16,
            tall: 0.95 + unit(7) * 0.1,
        }
    }

    /// From a name, the same for everyone who sees it.
    pub fn of_name(name: &str) -> Self {
        Self::of(name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        }))
    }
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

struct Look {
    suit: Handle<StandardMaterial>,
    plates: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    sole: Handle<StandardMaterial>,
    skin: Handle<StandardMaterial>,
    hair: Handle<StandardMaterial>,
    eye: Handle<StandardMaterial>,
    accent: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    cut: Cut,
}

impl Look {
    fn new(materials: &mut Assets<StandardMaterial>, style: &Style) -> Self {
        let mut m = |c: [f32; 3], rough: f32, metal: f32| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: rough,
                metallic: metal,
                ..default()
            })
        };
        let a = style.accent;
        Self {
            suit: m(style.suit, 0.62, 0.0),
            plates: m(style.plates, 0.35, 0.1),
            metal: m([0.5, 0.52, 0.56], 0.3, 0.85),
            dark: m([0.06, 0.065, 0.075], 0.5, 0.2),
            sole: m([0.92, 0.93, 0.95], 0.6, 0.0),
            skin: m(style.skin, 0.6, 0.0),
            hair: m(style.hair, 0.75, 0.0),
            eye: m([0.02, 0.02, 0.03], 0.15, 0.0),
            accent: materials.add(StandardMaterial {
                base_color: Color::BLACK,
                emissive: LinearRgba::rgb(a[0], a[1], a[2]),
                ..default()
            }),
            glass: materials.add(StandardMaterial {
                base_color: Color::srgba(0.4, 0.85, 1.0, 0.35),
                emissive: LinearRgba::rgb(a[0] * 0.08, a[1] * 0.08, a[2] * 0.08),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.05,
                ..default()
            }),
            cut: style.cut,
        }
    }
}

/// A piece of a limb: its mesh, its material, where it sits about the joint.
type Piece = (Handle<Mesh>, Handle<StandardMaterial>, Transform);

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn leg(meshes: &mut Assets<Mesh>, l: &Look, side: f32) -> Vec<Piece> {
    vec![
        // The thigh, a pad over the knee, the shin into the boot, its white sole.
        (
            meshes.add(Capsule3d::new(0.072, 0.3)),
            l.suit.clone(),
            at(0.0, -0.2, 0.0),
        ),
        (
            meshes.add(Sphere::new(0.07)),
            l.plates.clone(),
            at(0.0, -0.42, -0.035).with_scale(Vec3::new(1.0, 1.1, 0.7)),
        ),
        (
            meshes.add(Capsule3d::new(0.066, 0.2)),
            l.plates.clone(),
            at(0.0, -0.55, 0.0),
        ),
        (
            meshes.add(Capsule3d::new(0.075, 0.08)),
            l.dark.clone(),
            at(0.0, -0.7, -0.01),
        ),
        (
            meshes.add(Cuboid::new(0.13, 0.035, 0.27)),
            l.sole.clone(),
            at(0.0, -0.792, -0.05),
        ),
        // The lit line down its outer side.
        (
            meshes.add(Capsule3d::new(0.008, 0.26)),
            l.accent.clone(),
            at(side * 0.07, -0.22, 0.0),
        ),
    ]
}

fn torso(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Piece> {
    let mut pieces = vec![
        // The body of the suit, its hips, its chest plate.
        (
            meshes.add(Capsule3d::new(0.17, 0.32)),
            l.suit.clone(),
            at(0.0, 0.33, 0.0).with_scale(Vec3::new(1.12, 1.0, 0.78)),
        ),
        (
            meshes.add(Capsule3d::new(0.15, 0.08)),
            l.suit.clone(),
            at(0.0, 0.02, 0.0).with_scale(Vec3::new(1.15, 1.0, 0.8)),
        ),
        (
            meshes.add(Sphere::new(0.16)),
            l.plates.clone(),
            at(0.0, 0.43, -0.035).with_scale(Vec3::new(1.2, 0.8, 0.75)),
        ),
        // The belt and its buckle.
        (
            meshes.add(Torus::new(0.16, 0.19)),
            l.dark.clone(),
            at(0.0, 0.08, 0.0).with_scale(Vec3::new(1.0, 1.4, 0.8)),
        ),
        (
            meshes.add(Cuboid::new(0.07, 0.045, 0.02)),
            l.metal.clone(),
            at(0.0, 0.08, -0.155),
        ),
        // The collar ring.
        (
            meshes.add(Torus::new(0.075, 0.1)),
            l.metal.clone(),
            at(0.0, 0.62, 0.0),
        ),
        // The lit line down the chest.
        (
            meshes.add(Capsule3d::new(0.009, 0.22)),
            l.accent.clone(),
            at(0.0, 0.3, -0.135),
        ),
    ];
    // The pack on the back, its light, the cradle of the Compas.
    pieces.push((
        meshes.add(Capsule3d::new(0.1, 0.14)),
        l.dark.clone(),
        at(0.0, 0.4, 0.17).with_scale(Vec3::new(1.4, 1.0, 0.6)),
    ));
    for x in [-0.09, 0.09] {
        pieces.push((
            meshes.add(Capsule3d::new(0.01, 0.12)),
            l.accent.clone(),
            at(x, 0.42, 0.225),
        ));
    }
    pieces.push((
        meshes.add(Torus::new(0.07, 0.088)),
        l.metal.clone(),
        at(COMPAS_DOCK.x, COMPAS_DOCK.y - 0.05, COMPAS_DOCK.z),
    ));
    pieces
}

fn head(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Piece> {
    let mut pieces = vec![
        (
            meshes.add(Capsule3d::new(0.048, 0.05)),
            l.skin.clone(),
            at(0.0, 0.03, 0.0),
        ),
        (
            meshes.add(Sphere::new(0.12)),
            l.skin.clone(),
            at(0.0, 0.2, 0.0).with_scale(Vec3::new(0.95, 1.12, 1.0)),
        ),
        // The headset: a band round the back of the head, an ear piece lit, a thin visor.
        (
            meshes.add(Torus::new(0.122, 0.135)),
            l.metal.clone(),
            Transform::from_xyz(0.0, 0.2, 0.01)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(1.0, 1.0, 0.95)),
        ),
        (
            meshes.add(Sphere::new(0.03)),
            l.accent.clone(),
            at(0.125, 0.2, 0.0).with_scale(Vec3::new(0.5, 1.0, 1.0)),
        ),
        (
            meshes.add(Capsule3d::new(0.022, 0.13)),
            l.glass.clone(),
            Transform::from_xyz(0.0, 0.225, -0.108)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
        ),
    ];
    match l.cut {
        Cut::Shaved => {}
        Cut::Short => pieces.push((
            meshes.add(Sphere::new(0.128)),
            l.hair.clone(),
            at(0.0, 0.245, 0.025).with_scale(Vec3::new(1.0, 0.85, 1.0)),
        )),
        Cut::Long => {
            pieces.push((
                meshes.add(Sphere::new(0.13)),
                l.hair.clone(),
                at(0.0, 0.245, 0.03),
            ));
            pieces.push((
                meshes.add(Capsule3d::new(0.1, 0.12)),
                l.hair.clone(),
                at(0.0, 0.1, 0.07).with_scale(Vec3::new(1.15, 1.0, 0.6)),
            ));
        }
        Cut::Bun => {
            pieces.push((
                meshes.add(Sphere::new(0.127)),
                l.hair.clone(),
                at(0.0, 0.245, 0.025).with_scale(Vec3::new(1.0, 0.9, 1.0)),
            ));
            pieces.push((
                meshes.add(Sphere::new(0.06)),
                l.hair.clone(),
                at(0.0, 0.33, 0.1),
            ));
        }
        Cut::Crest => pieces.push((
            meshes.add(Capsule3d::new(0.035, 0.16)),
            l.hair.clone(),
            Transform::from_xyz(0.0, 0.32, 0.0)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(1.0, 1.0, 1.4)),
        )),
    }
    for x in [-0.042, 0.042] {
        pieces.push((
            meshes.add(Sphere::new(0.015)),
            l.eye.clone(),
            at(x, 0.2, -0.112),
        ));
    }
    pieces
}

/// The Compas: a white sphere, a band of gunmetal round it, a lit eye, two small fins.
fn compas(meshes: &mut Assets<Mesh>, l: &Look) -> Vec<Piece> {
    let mut pieces = vec![
        (
            meshes.add(Sphere::new(0.075)),
            l.sole.clone(),
            Transform::IDENTITY,
        ),
        (
            meshes.add(Torus::new(0.07, 0.086)),
            l.metal.clone(),
            Transform::IDENTITY,
        ),
        (
            meshes.add(Sphere::new(0.028)),
            l.accent.clone(),
            at(0.0, 0.0, 0.065),
        ),
    ];
    for x in [-1.0f32, 1.0] {
        pieces.push((
            meshes.add(Sphere::new(0.04)),
            l.dark.clone(),
            at(x * 0.085, 0.01, 0.0).with_scale(Vec3::new(0.45, 0.25, 1.1)),
        ));
    }
    pieces
}

fn arm(meshes: &mut Assets<Mesh>, l: &Look, side: f32) -> Vec<Piece> {
    vec![
        (
            meshes.add(Capsule3d::new(0.056, 0.26)),
            l.suit.clone(),
            at(0.0, -0.16, 0.0),
        ),
        // The forearm's guard, the glove.
        (
            meshes.add(Capsule3d::new(0.054, 0.17)),
            l.plates.clone(),
            at(0.0, -0.42, 0.0),
        ),
        (
            meshes.add(Sphere::new(0.052)),
            l.dark.clone(),
            at(0.0, -0.6, 0.0).with_scale(Vec3::new(0.9, 1.2, 1.0)),
        ),
        (
            meshes.add(Torus::new(0.048, 0.06)),
            l.accent.clone(),
            at(0.0, -0.52, 0.0),
        ),
        // The shoulder's plate.
        (
            meshes.add(Sphere::new(0.08)),
            l.plates.clone(),
            at(side * 0.01, 0.01, 0.0).with_scale(Vec3::new(1.1, 0.7, 1.05)),
        ),
    ]
}

/// A joint of a body, and the body's root (the entity `spawn_avatar` was given), which holds its
/// [`Gait`] and [`Stride`].
#[derive(Component)]
pub struct Part(Entity);

/// Where a body is in its stride.
#[derive(Component, Default)]
pub struct Stride(f32);

/// The body, spawned under `parent` (which should carry a [`Gait`] and a [`Stride`]), its joints
/// tagged with their [`Limb`]. `own`: the player's own body, whose Compas flies out in build mode
/// (another's stays in its holder).
pub fn spawn_avatar(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    own: bool,
    style: Style,
) {
    let root = parent.target_entity();
    let look = Look::new(materials, &style);
    let parts = [
        (
            Limb::LeftLeg,
            leg(meshes, &look, -1.0),
            Vec3::new(-0.1, HIP, 0.0),
        ),
        (
            Limb::RightLeg,
            leg(meshes, &look, 1.0),
            Vec3::new(0.1, HIP, 0.0),
        ),
        (Limb::Torso, torso(meshes, &look), Vec3::new(0.0, HIP, 0.0)),
        (Limb::Head, head(meshes, &look), Vec3::new(0.0, NECK, 0.0)),
        (
            Limb::LeftArm,
            arm(meshes, &look, -1.0),
            SHOULDER * Vec3::new(-1.0, 1.0, 1.0),
        ),
        (Limb::RightArm, arm(meshes, &look, 1.0), SHOULDER),
    ];
    let mut module = Some(compas(meshes, &look));
    for (limb, pieces, joint) in parts {
        parent
            .spawn((
                limb,
                Part(root),
                Rest(joint * Vec3::new(style.broad, style.tall, 1.0)),
                Transform::from_translation(joint * Vec3::new(style.broad, style.tall, 1.0))
                    .with_scale(Vec3::new(style.broad, style.tall, style.broad)),
                Visibility::default(),
            ))
            .with_children(|p| {
                for (mesh, material, transform) in pieces {
                    p.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform));
                }
                if limb == Limb::Torso
                    && let Some(module) = module.take()
                {
                    // Its eye looks back, out of the holder.
                    let mut holder = p.spawn((
                        Transform::from_translation(COMPAS_DOCK),
                        Visibility::default(),
                    ));
                    if own {
                        holder.insert(DockedCompas);
                    }
                    holder.with_children(|c| {
                        for (mesh, material, transform) in module {
                            c.spawn((Mesh3d(mesh), MeshMaterial3d(material), transform));
                        }
                    });
                }
            });
    }
}

/// Where a joint sits when the body stands still.
#[derive(Component)]
pub struct Rest(Vec3);

/// Every body's limbs, swung by its gait: a stride's phase runs with the distance covered.
pub fn animate(
    time: Res<Time>,
    mut bodies: Query<(Entity, &Gait, &mut Stride)>,
    mut limbs: Query<(&Part, &Limb, &Rest, &mut Transform)>,
) {
    let poses: std::collections::HashMap<Entity, Pose> = bodies
        .iter_mut()
        .map(|(entity, gait, mut stride)| (entity, Pose::of(&time, *gait, &mut stride.0)))
        .collect();
    for (part, limb, rest, mut transform) in &mut limbs {
        if let Some(pose) = poses.get(&part.0) {
            pose.place(*limb, rest, &mut transform);
        }
    }
}

/// How a body is held this frame.
struct Pose {
    t: f32,
    swing: f32,
    lean: f32,
    bob: f32,
    jumping: bool,
}

impl Pose {
    fn of(time: &Time, gait: Gait, phase: &mut f32) -> Self {
        let t = time.elapsed_secs();
        let dt = time.delta_secs();
        let (swing, lean, bob) = match gait {
            Gait::Moving(speed) => {
                // A stride of about 1.4 m walking, longer running.
                *phase += dt * speed / (0.7 + speed * 0.06) * std::f32::consts::PI;
                let amp = (0.35 + speed * 0.07).min(0.95);
                let s = phase.sin() * amp;
                let run = ((speed - 3.0) / 5.0).clamp(0.0, 1.0);
                (
                    s,
                    0.25 * run,
                    (phase.sin() * 2.0).abs() * 0.03 * (0.5 + run),
                )
            }
            _ => {
                *phase = 0.0;
                (0.0, 0.0, (t * 1.6).sin() * 0.006)
            }
        };
        Self {
            t,
            swing,
            lean,
            bob,
            jumping: gait == Gait::Jumping,
        }
    }

    fn place(&self, limb: Limb, rest: &Rest, transform: &mut Transform) {
        let Self {
            t,
            swing,
            lean,
            bob,
            jumping,
        } = *self;
        let angle = match (limb, jumping) {
            (Limb::LeftLeg, false) => swing,
            (Limb::RightLeg, false) => -swing,
            (Limb::LeftArm, false) => -swing * 0.8 - lean * 0.6 + (t * 1.6).sin() * 0.03,
            (Limb::RightArm, false) => swing * 0.8 - lean * 0.6 - (t * 1.6).sin() * 0.03,
            (Limb::LeftLeg, true) => 0.7,
            (Limb::RightLeg, true) => -0.35,
            (Limb::LeftArm, true) | (Limb::RightArm, true) => 2.4,
            (Limb::Torso, _) | (Limb::Head, _) => -lean,
        };
        let side = match limb {
            Limb::LeftArm => Quat::from_rotation_z(-0.06),
            Limb::RightArm => Quat::from_rotation_z(0.06),
            _ => Quat::IDENTITY,
        };
        transform.rotation = Quat::from_rotation_x(angle) * side;
        // The upper body leans forward from the hips: what hangs from it moves with it.
        let hip = Vec3::new(0.0, HIP, 0.0);
        let upper = matches!(limb, Limb::Head | Limb::LeftArm | Limb::RightArm);
        let at = if upper {
            hip + Quat::from_rotation_x(-lean) * (rest.0 - hip)
        } else {
            rest.0
        };
        transform.translation = at + Vec3::Y * bob;
    }
}
