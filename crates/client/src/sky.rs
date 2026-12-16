//! The camera and what lies behind everything: the real sky, the Milky Way and its stars from a
//! map (see `milkyway.wgsl`), on a sphere that travels with the camera so it never gets closer.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{
    CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::light::cluster::ClusterConfig;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::Screen;

/// How far the sky is drawn: beyond every orbit of the system (a light-week and more), within the
/// camera's far plane. The projection is reversed and infinite, so depth stays precise however far
/// this is.
const SKY_RADIUS: f32 = 2.0e14;
pub const FAR_PLANE: f32 = 1.0e16;
/// Clusters of the view in the browser. WebGL2 holds at most 16 384 light indices over all of
/// them; past that the rest go dark, in tiles and changing from frame to frame. Few clusters keep
/// every station light within it, whatever the view.
pub const WEB_CLUSTERS: u32 = 256;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "milkyway.wgsl");
        app.add_plugins(MaterialPlugin::<MilkyWayMaterial>::default());
        // The Sun's shadows only keep it from lighting the deck through the hull: coarse will do.
        app.insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.6, 0.7, 1.0),
                brightness: 160.0,
                ..default()
            })
            .add_systems(Startup, (spawn_camera, spawn_stars))
            .add_systems(Update, drift_in_menu.run_if(in_state(Screen::Menu)))
            .add_systems(
                Update,
                sky_light.run_if(resource_changed::<crate::graphics::Graphics>),
            )
            .add_systems(
                PostUpdate,
                keep_sky_around_camera.before(TransformSystems::Propagate),
            );
    }
}

#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
struct Sky;

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Tonemapping::None,
        // Voxels need no smoothing of their edges: not drawing every pixel four times is worth more.
        Msaa::Off,
        Bloom {
            intensity: 0.1,
            ..Bloom::NATURAL
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 60f32.to_radians(),
            near: 0.1,
            far: FAR_PLANE,
            ..default()
        }),
        Transform::from_xyz(0.0, 0.0, 0.0),
        clusters(),
    ));
}

/// How the view is cut for the lights: Bevy's default where lights are held in storage buffers,
/// [`WEB_CLUSTERS`] in the browser.
fn clusters() -> ClusterConfig {
    if cfg!(target_arch = "wasm32") {
        ClusterConfig::FixedZ {
            total: WEB_CLUSTERS,
            z_slices: 8,
            z_config: default(),
            dynamic_resizing: true,
        }
    } else {
        ClusterConfig::default()
    }
}

/// The sky's material: the map, and how bright it is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct MilkyWayMaterial {
    #[texture(0)]
    #[sampler(1)]
    map: Handle<Image>,
    #[uniform(2)]
    brightness: Vec4,
}

impl Material for MilkyWayMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/milkyway.wgsl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The map of the sky, inside the game's binary.
const MAP: &[u8] = include_bytes!("../assets/milkyway.jpg");

fn spawn_stars(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<MilkyWayMaterial>>,
) {
    let mut map = Image::from_buffer(
        MAP,
        ImageType::Extension("jpg"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("the sky's map is a valid JPEG");
    // Around the sky, the map wraps: right ascension 24h meets 0h.
    map.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    // Seen from the inside: the sphere is turned inside out.
    let sphere = Sphere::new(SKY_RADIUS)
        .mesh()
        .uv(96, 48)
        .with_inverted_winding()
        .expect("an indexed triangle list");
    commands.spawn((
        Sky,
        Mesh3d(meshes.add(sphere)),
        MeshMaterial3d(materials.add(MilkyWayMaterial {
            map: images.add(map),
            brightness: Vec4::splat(0.9),
        })),
        NoFrustumCulling,
        Transform::default(),
    ));
}

/// As bright as the player wants the sky.
fn sky_light(
    graphics: Res<crate::graphics::Graphics>,
    mut materials: ResMut<Assets<MilkyWayMaterial>>,
) {
    let all: Vec<_> = materials.ids().collect();
    for id in all {
        if let Some(mut material) = materials.get_mut(id) {
            material.brightness = Vec4::splat(graphics.sky());
        }
    }
}

fn keep_sky_around_camera(
    camera: Query<&Transform, (With<MainCamera>, Without<Sky>)>,
    mut sky: Query<&mut Transform, With<Sky>>,
) {
    let (Ok(camera), Ok(mut sky)) = (camera.single(), sky.single_mut()) else {
        return;
    };
    sky.translation = camera.translation;
}

/// Behind the menu, the camera turns slowly among the stars.
fn drift_in_menu(time: Res<Time>, mut camera: Query<&mut Transform, With<MainCamera>>) {
    let Ok(mut camera) = camera.single_mut() else {
        return;
    };
    let t = time.elapsed_secs() * 0.02;
    camera.translation = Vec3::ZERO;
    // Turning about a slanted axis, and slowly rolling: no horizon to settle on.
    let axis = Vec3::new(0.35, 1.0, 0.25).normalize();
    camera.rotation = Quat::from_axis_angle(axis, t) * Quat::from_rotation_z(t * 0.7);
}
