//! The camera and what lies behind everything: the real sky, every catalogued star bright enough
//! seen from where the player is (`mmo_protocol::stars`), each placed where it truly lies, on a
//! sphere that travels with the camera so it never gets closer. No picture of the sky: the
//! stars are drawn again only when the player changes system, and cost one draw call.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::cluster::ClusterConfig;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

use mmo_protocol::{milkyway, nav, stars};

use crate::Screen;

/// How far the sky is drawn: beyond every orbit of the system (a light-week and more), within the
/// camera's far plane. The projection is reversed and infinite, so depth stays precise however far
/// this is.
const STARS_RADIUS: f64 = 2.0e14;
/// The glow lies just behind the stars.
const GLOW_RADIUS: f32 = 2.2e14;
pub const FAR_PLANE: f32 = 1.0e16;
/// Clusters of the view in the browser. WebGL2 holds at most 16 384 light indices over all of
/// them; past that the rest go dark, in tiles and changing from frame to frame. Few clusters keep
/// every station light within it, whatever the view.
pub const WEB_CLUSTERS: u32 = 256;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "stars.wgsl");
        embedded_asset!(app, "glow.wgsl");
        app.add_plugins(MaterialPlugin::<StarsMaterial>::default())
            .add_plugins(MaterialPlugin::<GlowMaterial>::default());
        // The Sun's shadows only keep it from lighting the deck through the hull: coarse will do.
        app.insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.6, 0.7, 1.0),
                brightness: 160.0,
                ..default()
            })
            .init_resource::<SkySeen>()
            .init_resource::<SkyStars>()
            .add_systems(Startup, (spawn_camera, spawn_glow))
            .add_systems(Update, draw_stars)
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

/// The stars' material: how bright the sky is drawn, and the magnitude at which a star is a
/// single faint pixel (see `stars.wgsl`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct StarsMaterial {
    /// x: brightness, y: the magnitude of a one-pixel star.
    #[uniform(0)]
    light: Vec4,
}

impl Material for StarsMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://mmo_client/stars.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/stars.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The glow's material: the map, and how bright it is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct GlowMaterial {
    #[texture(0)]
    #[sampler(1)]
    map: Handle<Image>,
    #[uniform(2)]
    light: Vec4,
}

impl Material for GlowMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/glow.wgsl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The glow of the galaxy seen from the Sun, worked out by `mmo-starmap` from the model of
/// `mmo_protocol::milkyway`: the same from every system the game has, a few light years apart.
const GLOW_MAP: &[u8] = include_bytes!("../assets/glow.bin");
/// How bright the glow's brightest part (the galaxy's bulge) is drawn.
const GLOW: f32 = 0.3;

#[derive(Component)]
struct Glow;

/// The Milky Way's diffuse light, on a sphere behind the stars.
fn spawn_glow(
    mut commands: Commands,
    graphics: Res<crate::graphics::Graphics>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<GlowMaterial>>,
) {
    let (w, h) = (milkyway::MAP_WIDTH as u32, milkyway::MAP_HEIGHT as u32);
    let rgba: Vec<u8> = GLOW_MAP
        .chunks(3)
        .flat_map(|c| [c[0], c[1], c[2], 255])
        .collect();
    let mut map = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Round the sky the map wraps.
    map.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    // Seen from the inside: the sphere is turned inside out.
    let sphere = Sphere::new(GLOW_RADIUS)
        .mesh()
        .uv(64, 32)
        .with_inverted_winding()
        .expect("an indexed triangle list");
    commands.spawn((
        Sky,
        Glow,
        Mesh3d(meshes.add(sphere)),
        MeshMaterial3d(materials.add(GlowMaterial {
            map: images.add(map),
            light: Vec4::splat(GLOW * graphics.sky()),
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
}

/// The magnitude of a star drawn as one faint pixel at the default brightness: about what an eye
/// sees on a dark night.
const PIXEL_MAGNITUDE: f32 = 6.5;
/// Stars fainter than this, seen from where the player is, are not drawn at all.
const FAINTEST: f64 = 8.5;

/// Where the sky is seen from, and the stars it leaves out (those the system draws itself).
#[derive(Resource, Default)]
struct SkySeen(Option<usize>);

/// The stars a click on the sky can pick: their way from the viewer (the game's frame, which is
/// the scene's), how bright they look, their catalogue id; the viewer, light years from the Sun.
#[derive(Resource, Default)]
pub struct SkyStars {
    pub viewer: [f64; 3],
    pub stars: Vec<(Vec3, f32, u32)>,
}

/// Fainter than this, a star is not picked by a click.
const PICKED: f64 = 7.0;

impl SkyStars {
    /// The star a look along `way` points at: the brightest near enough to it, within some
    /// pixels' worth (`around`, radians).
    pub fn at(&self, way: Vec3, around: f32) -> Option<u32> {
        let way = way.normalize_or_zero();
        self.stars
            .iter()
            .filter_map(|(dir, magnitude, id)| {
                let aside = dir.angle_between(way);
                // Bright stars are picked from a little further off.
                let reach = around * (1.0 + (PICKED as f32 - magnitude).max(0.0) * 0.3);
                (aside < reach).then_some((magnitude + aside / around, *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

/// The sky from the shown system: every catalogued star bright enough from there, each a small
/// square on the sky's sphere that the shader turns into a point of its brightness and colour.
#[allow(clippy::too_many_arguments)]
fn draw_stars(
    mut commands: Commands,
    cosmos: Res<crate::space::Cosmos>,
    mut seen: ResMut<SkySeen>,
    mut pickable: ResMut<SkyStars>,
    graphics: Res<crate::graphics::Graphics>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StarsMaterial>>,
    old: Query<Entity, (With<Sky>, Without<Glow>)>,
) {
    if seen.0 == Some(cosmos.shown) {
        return;
    }
    seen.0 = Some(cosmos.shown);
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let catalog = stars::Catalog::parse(stars::BRIGHT).expect("the shipped catalogue is sound");
    let viewer = nav::catalog_position(cosmos.shown);
    let left_out = &nav::drawn_stars(cosmos.shown);
    let mesh = star_mesh(&catalog, viewer, left_out);
    pickable.viewer = viewer;
    pickable.stars = catalog
        .stars()
        .filter(|s| !left_out.contains(&s.id))
        .filter_map(|s| {
            let magnitude = s.magnitude_from(viewer);
            let p = s.position_ly();
            let way = DVec3::new(p[0] - viewer[0], p[1] - viewer[1], p[2] - viewer[2]);
            (magnitude <= PICKED && way.length() > 1e-3)
                .then(|| (way.normalize().as_vec3(), magnitude as f32, s.id))
        })
        .collect();
    commands.spawn((
        Sky,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StarsMaterial {
            light: Vec4::new(graphics.sky(), PIXEL_MAGNITUDE, 0.0, 0.0),
        })),
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        Transform::default(),
    ));
}

/// The squares of the stars seen from `viewer` (light years from the Sun), but those `left_out`:
/// four corners each, all at the star's place on the sky, its colour and apparent magnitude in
/// their colour.
fn star_mesh(catalog: &stars::Catalog, viewer: [f64; 3], left_out: &[u32]) -> Mesh {
    let mut positions = Vec::new();
    let mut corners = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for star in catalog.stars() {
        if left_out.contains(&star.id) {
            continue;
        }
        let magnitude = star.magnitude_from(viewer);
        if magnitude > FAINTEST {
            continue;
        }
        let p = star.position_ly();
        let way = DVec3::new(p[0] - viewer[0], p[1] - viewer[1], p[2] - viewer[2]);
        if way.length() < 1e-3 {
            continue;
        }
        let at = (way.normalize() * STARS_RADIUS).as_vec3().to_array();
        let c = star.color();
        let first = positions.len() as u32;
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            positions.push(at);
            corners.push(corner);
            colors.push([c[0], c[1], c[2], magnitude as f32]);
        }
        indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// As bright as the player wants the sky.
fn sky_light(
    graphics: Res<crate::graphics::Graphics>,
    mut stars: ResMut<Assets<StarsMaterial>>,
    mut glow: ResMut<Assets<GlowMaterial>>,
) {
    let all: Vec<_> = stars.ids().collect();
    for id in all {
        if let Some(mut material) = stars.get_mut(id) {
            material.light.x = graphics.sky();
        }
    }
    let all: Vec<_> = glow.ids().collect();
    for id in all {
        if let Some(mut material) = glow.get_mut(id) {
            material.light = Vec4::splat(GLOW * graphics.sky());
        }
    }
}

fn keep_sky_around_camera(
    camera: Query<&Transform, (With<MainCamera>, Without<Sky>)>,
    mut sky: Query<&mut Transform, With<Sky>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for mut sky in &mut sky {
        sky.translation = camera.translation;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_leaves_out_the_stars_the_system_draws() {
        let catalog = stars::Catalog::parse(stars::BRIGHT).unwrap();
        let count = |mesh: &Mesh| mesh.count_vertices() / 4;
        let all = star_mesh(&catalog, [0.0; 3], &[]);
        let without_sun = star_mesh(&catalog, [0.0; 3], &nav::drawn_stars(nav::SOL));
        // The Sun is in the catalogue, at the viewer: never on the sky's sphere.
        assert_eq!(count(&all), count(&without_sun));
        let proxima = nav::catalog_position(nav::PROXIMA);
        let there = star_mesh(&catalog, proxima, &nav::drawn_stars(nav::PROXIMA));
        let everything = star_mesh(&catalog, proxima, &[stars::PROXIMA_CENTAURI]);
        assert_eq!(count(&there) + 3, count(&everything));
        // Thousands of stars, as on a dark night and a little more.
        assert!(count(&all) > 20_000, "{}", count(&all));
    }

    #[test]
    fn a_click_picks_the_brightest_star_it_points_at() {
        let sky = SkyStars {
            viewer: [0.0; 3],
            stars: vec![
                (Vec3::X, 5.0, 1),
                (Vec3::new(1.0, 0.003, 0.0).normalize(), 1.0, 2),
                (Vec3::Y, -1.0, 3),
            ],
        };
        assert_eq!(sky.at(Vec3::X, 0.002), Some(2));
        assert_eq!(sky.at(Vec3::new(1.0, -0.001, 0.0), 0.001), Some(1));
        assert_eq!(sky.at(Vec3::Z, 0.002), None);
    }

    #[test]
    fn the_glow_is_brightest_toward_the_galactic_centre() {
        let (w, h) = (milkyway::MAP_WIDTH, milkyway::MAP_HEIGHT);
        assert_eq!(GLOW_MAP.len(), w * h * 3);
        let brightest = (0..w * h)
            .max_by_key(|i| {
                GLOW_MAP[i * 3] as u32 + GLOW_MAP[i * 3 + 1] as u32 + GLOW_MAP[i * 3 + 2] as u32
            })
            .unwrap();
        let u = ((brightest % w) as f64 + 0.5) / w as f64;
        let v = ((brightest / w) as f64 + 0.5) / h as f64;
        let (l, b) = milkyway::galactic_coordinates(milkyway::sky_map_direction(u, v));
        assert!((l < 20.0 || l > 340.0) && b.abs() < 10.0, "l {l} b {b}");
    }
}
