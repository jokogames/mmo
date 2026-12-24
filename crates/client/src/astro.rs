//! The rarer things of the sky ([`mmo_protocol::exotic`]) as they are seen: black holes and the
//! discs falling into them, supernovae under way, the clouds dead stars leave (`astro.wgsl`), and
//! the beams of the pulsars.
//!
//! Pulsars turn up to hundreds of times a second: drawn so, they would only flicker, and flicker
//! hurts. They are drawn slowed down, a turn in two seconds at the fastest; what is known of one
//! gives its true pace.

use bevy::asset::embedded_asset;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use mmo_protocol::{Cloud, CloudKind, Star, StarKind};

use crate::space::WorldPos;
use crate::{Screen, Session};

pub struct AstroPlugin;

impl Plugin for AstroPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "astro.wgsl");
        app.add_plugins(MaterialPlugin::<AstroMaterial>::default())
            .add_systems(
                PostUpdate,
                (
                    grow.before(bevy::transform::TransformSystems::Propagate),
                    follow.after(bevy::transform::TransformSystems::Propagate),
                )
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(Update, sweep.run_if(in_state(Screen::Playing)));
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct AstroUniform {
    center: Vec4,
    color: Vec4,
    kind: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct AstroMaterial {
    #[uniform(0)]
    astro: AstroUniform,
}

impl Material for AstroMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/astro.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// Something `astro.wgsl` draws: the metres its unit of length is.
#[derive(Component)]
struct Drawn(f32);

/// A supernova's shell, as wide as it has flown since.
#[derive(Component)]
struct Shell(Star);

/// A pulsar's beams: radians a second.
#[derive(Component)]
struct Beams(f32);

/// No cloud is drawn wider than this: farther than anything of a system, and one is within it.
const WIDEST: f64 = 1.0e15;
/// The box a hole's light is bent in, in radii of its horizon.
const BENT: f32 = 16.5;
/// A pulsar's beams, metres, and how fast they are drawn turning at most, seconds a turn.
const BEAM: f32 = 4.0e6;
const FASTEST: f64 = 2.0;

/// Makes the rare things while the system is spawned.
#[derive(SystemParam)]
pub struct Astro<'w> {
    materials: ResMut<'w, Assets<AstroMaterial>>,
}

impl Astro<'_> {
    fn thing(
        &mut self,
        meshes: &mut Assets<Mesh>,
        unit: f32,
        around: f32,
        color: Vec4,
        kind: Vec4,
    ) -> impl Bundle + use<> {
        // Seen from within too: its far side is what is drawn.
        let sphere = Sphere::new(around)
            .mesh()
            .ico(5)
            .expect("fine")
            .with_inverted_winding()
            .expect("an indexed triangle list");
        let astro = AstroUniform {
            center: Vec4::new(0.0, 0.0, 0.0, unit),
            color,
            kind,
        };
        (
            Drawn(unit),
            Mesh3d(meshes.add(sphere)),
            MeshMaterial3d(self.materials.add(AstroMaterial { astro })),
            Transform::from_scale(Vec3::splat(unit)),
            Visibility::default(),
            NoFrustumCulling,
            bevy::light::NotShadowCaster,
        )
    }

    /// What a star has about it that is no plain ball of light, to hang on it.
    pub fn on_star(
        &mut self,
        entity: &mut EntityCommands,
        star: &Star,
        now: f64,
        meshes: &mut Assets<Mesh>,
        plain: &mut Assets<StandardMaterial>,
    ) {
        let [r, g, b] = star.color;
        match star.kind {
            StarKind::BlackHole { feeding } => {
                let unit = star.radius as f32;
                let kind = Vec4::new(0.0, 0.0, f32::from(u8::from(feeding)), 0.0);
                let color = Vec4::new(r, g, b, 3.2);
                let hole = self.thing(meshes, unit, BENT, color, kind);
                // (Its disc leans, for it not to be seen edge on.)
                entity.with_child(hole);
            }
            StarKind::Supernova { .. } => {
                let unit = star.extent(now) as f32;
                let color = Vec4::new(r, g, b, 3.0);
                let shell = self.thing(meshes, unit, 1.02, color, Vec4::new(1.0, 0.0, 0.0, 3.3));
                entity.with_child((shell, Shell(star.clone())));
            }
            StarKind::Pulsar { period } => {
                let pace = std::f64::consts::TAU / period.max(FASTEST);
                let material = plain.add(StandardMaterial {
                    base_color: Color::linear_rgb(r * 3.0, g * 3.0, b * 3.0),
                    alpha_mode: AlphaMode::Add,
                    unlit: true,
                    cull_mode: None,
                    double_sided: true,
                    ..default()
                });
                let beam = meshes.add(beam_mesh(star.radius as f32));
                entity.with_children(|star| {
                    star.spawn((
                        Beams(pace as f32),
                        Transform::default(),
                        Visibility::default(),
                    ))
                    .with_children(|axis| {
                        for side in [0.0, std::f32::consts::PI] {
                            axis.spawn((
                                Mesh3d(beam.clone()),
                                MeshMaterial3d(material.clone()),
                                // Off the axis it turns about: so they sweep.
                                Transform::from_rotation(Quat::from_rotation_z(1.05 + side)),
                                NoFrustumCulling,
                                bevy::light::NotShadowCaster,
                            ));
                        }
                    });
                });
            }
            StarKind::Shining | StarKind::WhiteDwarf => {}
        }
    }

    /// The cloud round a system's star.
    pub fn cloud(&mut self, cloud: &Cloud, meshes: &mut Assets<Mesh>) -> impl Bundle + use<> {
        let kind = match cloud.kind {
            CloudKind::Remnant => 2.0,
            CloudKind::Pulsar => 3.0,
            CloudKind::Planetary => 4.0,
        };
        let [r, g, b] = cloud.color;
        let unit = cloud.radius.min(WIDEST) as f32;
        let seed = (cloud.radius / 1.0e15) as f32 % 17.0;
        (
            WorldPos(DVec3::ZERO),
            self.thing(
                meshes,
                unit,
                1.02,
                Vec4::new(r, g, b, 0.22),
                Vec4::new(kind, 0.0, 0.0, seed),
            ),
        )
    }
}

/// A beam: a cone of light along +y, bright by the star, gone at its end.
fn beam_mesh(star: f32) -> Mesh {
    use bevy::mesh::{Indices, PrimitiveTopology};
    const ROUND: u32 = 24;
    const ALONG: u32 = 12;
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    // One cone in another, for its middle to be brighter and its edge to be lost in the dark.
    for shell in 1..=12 {
        let out = shell as f32 / 12.0;
        let (wide, bright) = (0.1 * out * out, 0.2 * (1.0 - out * 0.93).powi(2));
        let first = positions.len() as u32;
        for k in 0..=ALONG {
            let u = k as f32 / ALONG as f32;
            let y = star * 0.9 + (BEAM - star) * u * u;
            let r = star * 0.12 + y * wide;
            for i in 0..ROUND {
                let turn = Vec2::from_angle(i as f32 / ROUND as f32 * std::f32::consts::TAU);
                positions.push([turn.x * r, y, turn.y * r]);
                colors.push([1.0, 1.0, 1.0, bright * (1.0 - u).powi(2)]);
            }
        }
        for k in 0..ALONG {
            for i in 0..ROUND {
                let (a, b) = (first + k * ROUND + i, first + k * ROUND + (i + 1) % ROUND);
                indices.extend([a, b, a + ROUND, b, b + ROUND, a + ROUND]);
            }
        }
    }
    let normals = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// The shells of supernovae fly out.
fn grow(
    time: Res<Time>,
    session: Res<Session>,
    mut shells: Query<(&Shell, &mut Drawn, &mut Transform)>,
) {
    let now = session.universe_time(&time);
    for (shell, mut drawn, mut at) in &mut shells {
        drawn.0 = shell.0.extent(now) as f32;
        at.scale = Vec3::splat(drawn.0);
    }
}

/// The beams of the pulsars sweep round.
fn sweep(time: Res<Time>, mut beams: Query<(&Beams, &mut Transform)>) {
    for (beams, mut at) in &mut beams {
        at.rotation =
            Quat::from_rotation_y((time.elapsed_secs() * beams.0) % std::f32::consts::TAU);
    }
}

/// Each frame, the shader is told where its things are in the scene.
fn follow(
    time: Res<Time>,
    things: Query<(&Drawn, &GlobalTransform, &MeshMaterial3d<AstroMaterial>)>,
    mut materials: ResMut<Assets<AstroMaterial>>,
) {
    for (drawn, at, material) in &things {
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.astro.center = at.translation().extend(drawn.0);
            material.astro.kind.y = time.elapsed_secs();
        }
    }
}
