//! What stands between the eye and the view (`lens.wgsl`, over the whole screen). The star is seen
//! with its corona, and never bare: outside, the visor of one's suit (or the ship's canopy) turns
//! dark as the view comes round to it, and the windows of the station that look out on space do the
//! same from within. Then the image is graded as the graphics settings ask.

use bevy::anti_alias::fxaa::fxaa;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::Core3dSystems;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

use crate::graphics::{Graphics, Param};
use crate::lang::t;
use crate::sky::MainCamera;
use crate::space::Cosmos;
use crate::station::{Insides, Station};
use crate::system::Star;
use crate::terrain::Ground;
use crate::travel::Passage;
use crate::ui::{self, BRIGHT, Icon, Icons, WARM};
use crate::voxel::{Finish, Grid, Solid, VoxelBody};
use crate::{InGame, Screen};

/// The visor begins to darken this far outside the view, radians: it is dark before the star shows.
const AHEAD: f32 = 0.5;

pub struct LensPlugin;

impl Plugin for LensPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lens.wgsl");
        app.add_plugins(FullscreenMaterialPlugin::<Lens>::default())
            .init_resource::<Sunward>()
            .add_systems(OnEnter(Screen::Playing), spawn_note)
            .add_systems(Update, (wear, note))
            .add_systems(
                PostUpdate,
                look_at_star
                    .after(crate::player::follow_camera)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// See `lens.wgsl`.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default)]
pub struct Lens {
    star: Vec4,
    color: Vec4,
    view: Vec4,
    grade: Vec4,
    film: Vec4,
    sight: Vec4,
}

impl FullscreenMaterial for Lens {
    fn fragment_shader() -> ShaderRef {
        "embedded://mmo_client/lens.wgsl".into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        // After the glow, before edges are smoothed.
        system
            .in_set(Core3dSystems::PostProcess)
            .after(tonemapping)
            .before(fxaa)
    }
}

/// How dark the visor is, from 0 to 1.
#[derive(Resource, Default)]
struct Sunward(f32);

fn wear(mut commands: Commands, cameras: Query<Entity, (With<MainCamera>, Without<Lens>)>) {
    for camera in &cameras {
        commands.entity(camera).insert(Lens::default());
    }
}

/// The first voxel a look meets within reach and how far it is, panes of glass let through.
pub fn first_solid(grid: &Grid, from: Vec3, way: Vec3, reach: f32) -> Option<(IVec3, f32)> {
    let mut gone = 0.0;
    for _ in 0..24 {
        let start = from + way * gone;
        let (cell, _) = grid.raycast(start, way, reach - gone)?;
        let on = (grid.center(cell) - start).dot(way).max(0.0);
        if grid.finish(grid.get(cell)) != Finish::Glass {
            return Some((cell, gone + on));
        }
        // On from beyond the pane.
        gone += on + grid.scale;
        if gone >= reach {
            return None;
        }
    }
    None
}

/// Whether a grid stands in the way of a look.
fn stands(grid: &Grid, from: Vec3, way: Vec3, reach: f32) -> bool {
    first_solid(grid, from, way, reach).is_some()
}

/// Where a look enters a box, if it does.
pub fn enters(from: Vec3, way: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let a = (min - from) / way;
    let b = (max - from) / way;
    let first = a.min(b).max_element().max(0.0);
    let last = a.max(b).min_element();
    (first <= last).then_some(first)
}

/// Whether a ball hides a point so far along a look.
pub fn hides(to: Vec3, radius: f32, way: Vec3, far: f32) -> bool {
    let along = to.dot(way);
    along > 0.0 && along < far && (to - way * along).length() < radius
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn look_at_star(
    time: Res<Time>,
    graphics: Res<Graphics>,
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    mut sunward: ResMut<Sunward>,
    mut cameras: Query<(&Transform, &Projection, &Camera, &mut Lens), With<MainCamera>>,
    stars: Query<&Transform, (With<Star>, Without<MainCamera>)>,
    bodies: Query<(&Transform, &Ground), (Without<MainCamera>, Without<Star>)>,
    stations: Query<&Transform, (With<Station>, Without<MainCamera>)>,
    insides: Query<&VoxelBody, With<Insides>>,
    solids: Query<(&Solid, &GlobalTransform)>,
) {
    let Ok((eye, projection, camera, mut lens)) = cameras.single_mut() else {
        return;
    };
    let size = camera.logical_viewport_size().unwrap_or(Vec2::ONE);
    let fov = match projection {
        Projection::Perspective(p) => p.fov,
        _ => 1.0,
    };
    let high = (fov * 0.5).tan();
    let half = Vec2::new(high * size.x / size.y.max(1.0), high);
    let tunnel = passage.in_tunnel(time.elapsed_secs_f64());
    let mut dark = 0.0;
    lens.star = Vec4::ZERO;
    if let Ok(star) = stars.single()
        && !tunnel
    {
        let to = star.translation - eye.translation;
        let far = to.length().max(1.0);
        let way = to / far;
        let local = eye.rotation.inverse() * way;
        let spread = (cosmos.lit_by().map_or(1.0, |(star, _)| star.radius as f32) / far)
            .min(0.99)
            .asin();
        if local.z < -0.02 {
            let flat = local.xy() / -local.z;
            lens.star = flat.extend(spread.tan()).extend(1.0);
        }
        // Dark as soon as any of it can show in the view, and a little before.
        let corner = half.length().atan();
        let aside = local.dot(Vec3::NEG_Z).clamp(-1.0, 1.0).acos() - spread;
        dark = 1.0 - ((aside - corner) / AHEAD).clamp(0.0, 1.0);
        dark = dark * dark * (3.0 - 2.0 * dark);
        if dark > 0.0 {
            let behind_a_world = bodies.iter().any(|(at, ground)| {
                let center = at.translation - eye.translation;
                // (Standing on it, one is a little over its mean height, or under.)
                let radius = (ground.terrain.radius as f32).min(center.length() * 0.999_9);
                hides(center, radius, way, far)
            });
            let behind_the_hull = || {
                let (Ok(station), Ok(body)) = (stations.single(), insides.single()) else {
                    return false;
                };
                let back = station.rotation.inverse();
                let from = back * (eye.translation - station.translation);
                from.length() < 900.0 && stands(&body.grid, from, back * way, 700.0)
            };
            let behind_a_tower = || {
                solids.iter().any(|(solid, at)| {
                    let into = at.affine().inverse();
                    let from = into.transform_point3(eye.translation);
                    let way = into.transform_vector3(way).normalize_or(Vec3::Z);
                    enters(from, way, solid.min, solid.max).is_some_and(|first| {
                        let across = (solid.max - solid.min).length();
                        let start = from + way * (first - solid.grid.scale).max(0.0);
                        stands(&solid.grid, start, way, across + solid.grid.scale * 2.0)
                    })
                })
            };
            if behind_a_world || behind_the_hull() || behind_a_tower() {
                dark = 0.0;
            }
        }
        let strength = graphics.pick(Param::Glare, &[0.0, 0.55, 1.0, 1.6]);
        lens.color = star_color(&cosmos).extend(strength);
    }
    // At once into the dark, softly out of it.
    let k = 1.0 - (-2.2 * time.delta_secs()).exp();
    sunward.0 = if dark > sunward.0 {
        dark
    } else {
        sunward.0 + (dark - sunward.0) * k
    };
    let percents = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5];
    let strengths = [0.0, 0.25, 0.5, 0.75, 1.0];
    lens.view = half.extend(time.elapsed_secs_wrapped()).extend(sunward.0);
    lens.grade = Vec4::new(
        graphics.pick(Param::Brightness, &percents),
        graphics.pick(Param::Contrast, &percents),
        graphics.pick(Param::Gamma, &percents),
        graphics.pick(Param::Saturation, &percents),
    );
    lens.film = Vec4::new(
        graphics.pick(Param::Warmth, &[-1.0, -0.5, 0.0, 0.5, 1.0]),
        graphics.pick(Param::Vignette, &strengths),
        graphics.pick(Param::Fringe, &strengths) * 0.05,
        graphics.pick(Param::Grain, &strengths),
    );
    let (far, near) = graphics.pick(Param::Visor, &[(0.66, 0.14), (0.46, 0.08), (0.28, 0.045)]);
    lens.sight = Vec4::new(graphics.get(Param::Sight) as f32, far, near, 0.0);
}

/// The star's colour, its brightest part at one.
fn star_color(cosmos: &Cosmos) -> Vec3 {
    let c = Vec3::from_array(cosmos.lit_by().map_or([1.0; 3], |(star, _)| star.color));
    // (Seen through all that light, paler than it is.)
    (c / c.max_element().max(0.01))
        .powf(1.6)
        .lerp(Vec3::ONE, 0.1)
}

/// The line that says the visor is dark.
#[derive(Component)]
struct Note;
#[derive(Component)]
struct NoteText;

fn spawn_note(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        InGame,
        Note,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(16.0),
            top: Val::Px(106.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(9.0),
            ..ui::panel(UiRect::axes(Val::Px(11.0), Val::Px(6.0)))
        },
        ui::glass(WARM),
        children![
            ui::icon(&icons, Icon::Sun, 20.0, WARM),
            (NoteText, ui::label("", 13.0, 600, BRIGHT)),
        ],
    ));
}

#[allow(clippy::too_many_arguments)]
fn note(
    sunward: Res<Sunward>,
    helm: Option<Res<crate::ship::Helm>>,
    deck: Option<Res<crate::station::Deck>>,
    stations: Query<&GlobalTransform, With<Station>>,
    eyes: Query<&GlobalTransform, With<MainCamera>>,
    mut notes: Query<&mut Visibility, With<Note>>,
    mut texts: Query<&mut Text, With<NoteText>>,
) {
    let (Ok(mut seen), Ok(mut text)) = (notes.single_mut(), texts.single_mut()) else {
        return;
    };
    seen.set_if_neq(ui::shown(sunward.0 > 0.5));
    if sunward.0 <= 0.5 {
        return;
    }
    let aboard = deck.is_some_and(|deck| {
        let (Ok(station), Ok(eye)) = (stations.single(), eyes.single()) else {
            return false;
        };
        let from = station
            .affine()
            .inverse()
            .transform_point3(eye.translation());
        deck.room_at(from.x, from.z)
            .is_some_and(|r| from.y > 0.0 && from.y < r.ceiling)
            || crate::station::halls::within(from)
    });
    ui::set_text(
        &mut text,
        if aboard {
            t("Window tinted", "Vitre teintée")
        } else if helm.is_some_and(|h| h.ship.is_some()) {
            t("Canopy tinted", "Verrière teintée")
        } else {
            t("Visor down", "Visière baissée")
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walls_hide_the_star_and_panes_do_not() {
        let mut grid = Grid::new(0.25);
        let wall = grid.paint([0.5; 3], Finish::Matte);
        let pane = grid.paint([0.5; 3], Finish::Glass);
        for y in -4..4 {
            for z in -4..4 {
                grid.set(IVec3::new(8, y, z), pane);
                grid.set(IVec3::new(9, y, z), pane);
            }
        }
        let from = Vec3::new(0.1, 0.1, 0.1);
        assert!(!stands(&grid, from, Vec3::X, 50.0));
        grid.set(IVec3::new(20, 0, 0), wall);
        assert!(stands(&grid, from, Vec3::X, 50.0));
        assert!(!stands(&grid, from, Vec3::NEG_X, 50.0));
    }

    #[test]
    fn a_world_hides_what_is_behind_it_alone() {
        let way = Vec3::Z;
        assert!(hides(Vec3::new(1.0, 0.0, 50.0), 3.0, way, 100.0));
        assert!(!hides(Vec3::new(5.0, 0.0, 50.0), 3.0, way, 100.0));
        assert!(!hides(Vec3::new(1.0, 0.0, -50.0), 3.0, way, 100.0));
        assert!(!hides(Vec3::new(1.0, 0.0, 150.0), 3.0, way, 100.0));
        let (min, max) = (Vec3::splat(-1.0), Vec3::splat(1.0));
        assert_eq!(enters(Vec3::new(0.1, 0.2, -5.0), way, min, max), Some(4.0));
        assert_eq!(enters(Vec3::new(3.1, 0.2, -5.0), way, min, max), None);
    }
}
