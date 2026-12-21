//! Atmospheres seen from space: a glowing limb, the blue (or sulphur, or dust) of the day side
//! fading across the terminator, the night side dark. Drawn by a shader (`atmosphere.wgsl`) that
//! follows each view ray through the air, on two shells around the planet: the outer one is drawn
//! while the camera is outside the air, the inner one (turned inside out) while it is within.

use bevy::asset::embedded_asset;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use mmo_protocol::{Planet, PlanetKind};

use crate::Screen;
use crate::system::Star;

pub struct AtmospherePlugin;

impl Plugin for AtmospherePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "atmosphere.wgsl");
        app.add_plugins(MaterialPlugin::<AtmosphereMaterial>::default())
            .add_systems(
                PostUpdate,
                follow_planets
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct AtmosphereUniform {
    center: Vec4,
    color: Vec4,
    sun: Vec4,
    shape: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct AtmosphereMaterial {
    #[uniform(0)]
    air: AtmosphereUniform,
}

impl Material for AtmosphereMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/atmosphere.wgsl".into()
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

/// A shell of air around a planet.
#[derive(Component)]
struct Air;

/// What the air of each kind of world looks like: the colour it scatters, how strongly, and its
/// scale height (metres over which it thins by e). None for a world without air.
pub fn air_of(planet: &Planet) -> Option<([f32; 3], f32, f64)> {
    let tint = planet.color;
    match planet.kind {
        PlanetKind::Viable => Some(([0.28, 0.55, 1.0], 1.3, 10_000.0)),
        PlanetKind::Rocky => Some(([0.85, 0.6, 0.42], 0.45, 5_000.0)),
        PlanetKind::Molten => Some(([1.0, 0.55, 0.2], 0.9, 14_000.0)),
        PlanetKind::Ice => Some(([0.55, 0.78, 1.0], 0.7, 25_000.0)),
        PlanetKind::GasGiant => Some((
            [
                0.5 + tint[0] * 0.5,
                0.5 + tint[1] * 0.5,
                0.5 + tint[2] * 0.5,
            ],
            1.0,
            planet.radius * 0.003,
        )),
    }
}

/// Makes atmospheres while the system is spawned.
#[derive(SystemParam)]
pub struct Atmospheres<'w> {
    materials: ResMut<'w, Assets<AtmosphereMaterial>>,
}

impl Atmospheres<'_> {
    /// The two shells of a planet's air, to spawn as children of the planet; none for a world
    /// without air.
    pub fn add(&mut self, planet: &Planet, meshes: &mut Assets<Mesh>) -> Vec<impl Bundle> {
        let Some((color, strength, height)) = air_of(planet) else {
            return Vec::new();
        };
        let top = planet.radius + height * 7.0;
        // A little larger than the top: the shell's flat facets must not cut into the air.
        let shell = Sphere::new((top * 1.002) as f32)
            .mesh()
            .ico(6)
            .expect("fine");
        let inner = shell
            .clone()
            .with_inverted_winding()
            .expect("an indexed triangle list");
        [(shell, 0.0), (inner, 1.0)]
            .into_iter()
            .map(|(mesh, side)| {
                let air = AtmosphereUniform {
                    center: Vec4::new(0.0, 0.0, 0.0, planet.radius as f32),
                    color: Vec4::new(color[0], color[1], color[2], strength),
                    sun: Vec4::new(1.0, 0.0, 0.0, top as f32),
                    shape: Vec4::new(height as f32, side, 0.0, 0.0),
                };
                (
                    Air,
                    crate::graphics::DrawnIf(crate::graphics::Param::Air),
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(self.materials.add(AtmosphereMaterial { air })),
                    // Its bounds would be taken from the mesh; the air is always worth drawing.
                    bevy::camera::visibility::NoFrustumCulling,
                )
            })
            .collect()
    }
}

/// Each frame, the shader is told where the planet is in the scene and where its star lies.
fn follow_planets(
    stars: Query<&GlobalTransform, With<Star>>,
    shells: Query<(&GlobalTransform, &MeshMaterial3d<AtmosphereMaterial>), With<Air>>,
    mut materials: ResMut<Assets<AtmosphereMaterial>>,
) {
    let Ok(star) = stars.single() else {
        return;
    };
    for (at, material) in &shells {
        let Some(mut material) = materials.get_mut(&material.0) else {
            continue;
        };
        let center = at.translation();
        let sun = (star.translation() - center).normalize_or(Vec3::X);
        let air = &mut material.air;
        air.center = center.extend(air.center.w);
        air.sun = sun.extend(air.sun.w);
    }
}
