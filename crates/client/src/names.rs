//! The names of the bodies, over the view in flight: the star, the planets, the moons, the belts,
//! the portals, the station and the stars of the neighbouring systems, each with how far it is.
//! Those that would fall on another's name give way to it, the greater first, so that moons get
//! theirs as one comes near; those behind a body are not shown.

use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::nav::{self, Anchor, LIGHT_YEAR};

use crate::lang::{french, t};
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Origin, distance_text};
use crate::travel::{Autopilot, Passage};
use crate::{InGame, Screen, Session};

pub struct NamesPlugin;

impl Plugin for NamesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Labels>()
            .add_systems(OnEnter(Screen::Playing), spawn_names)
            .add_systems(
                PostUpdate,
                name_bodies
                    .after(crate::player::follow_camera)
                    .before(bevy::ui::UiSystems::Prepare)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// A name on screen, whichever body it is given to this frame.
#[derive(Component)]
struct NameTag(usize);

/// How many names there are at most at once.
const TAGS: usize = 40;
const WIDTH: f32 = 190.0;
const HEIGHT: f32 = 32.0;
/// Above that line of the screen is where the autopilot goes; in the middle of the bottom, as high,
/// the instruments.
const TOP: f32 = 130.0;
const DESK: Vec2 = Vec2::new(320.0, 130.0);

fn spawn_names(mut commands: Commands) {
    for i in 0..TAGS {
        commands.spawn((
            InGame,
            NameTag(i),
            Text::new(""),
            TextFont::from_font_size(13.0).with_font_weight(FontWeight(600)),
            TextLayout::justify(Justify::Center),
            TextColor(Color::NONE),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(WIDTH),
                ..default()
            },
            GlobalZIndex(-1),
            Pickable::IGNORE,
            Visibility::Hidden,
        ));
    }
}

/// A body that has a name: where it is from the view, its radius, and how much its name matters
/// (least first).
pub struct Named {
    pub name: &'static str,
    /// Its beacon, if one can go there.
    pub beacon: Option<u32>,
    pub from_view: DVec3,
    pub radius: f64,
    rank: u8,
}

/// Whether a nearer one of the bodies hides that one from the view.
fn hidden(body: &Named, all: &[Named]) -> bool {
    let d = body.from_view.length();
    all.iter().any(|other| {
        let near = other.from_view.length();
        near < d * 0.999
            && other.from_view.angle_between(body.from_view) < (other.radius / near).min(1.0).asin()
    })
}

/// A star of another system, in the player's language.
pub fn neighbour_name(name: &'static str) -> &'static str {
    match name {
        "Sun" => t("The Sun", "Le Soleil"),
        "Alpha Centauri A" => t("Alpha Centauri A", "Alpha du Centaure A"),
        "Alpha Centauri B" => t("Alpha Centauri B", "Alpha du Centaure B"),
        other => other,
    }
}

/// The names written over the view now: where (for a click on one), and whose they are.
#[derive(Resource, Default)]
pub struct Labels(pub Vec<(Rect, &'static str, Option<u32>)>);

/// How near a moon that is only a lump of rock has its name over it, metres.
const CRUMBS: f64 = 1.5e9;

/// Every body that has a name in the system shown, from a point of it.
pub fn bodies(cosmos: &Cosmos, universe: f64, view: DVec3, target: Option<u32>) -> Vec<Named> {
    let system = cosmos.system();
    let french = french();
    let near: Vec<bool> = (0..system.planets.len())
        .map(|i| {
            let at = DVec3::from_array(system.planet_state(i, universe).position);
            at.distance(view) < crate::space::ABOUT
        })
        .collect();
    let about = |planet: usize| near.get(planet).is_some_and(|n| *n);
    let mut all: Vec<Named> = cosmos
        .nav
        .beacons_of(cosmos.shown)
        .into_iter()
        // (Of the crumbs, hundreds of them, only those about: see below.)
        .filter(|(id, beacon)| match beacon.anchor {
            Anchor::Moon(i) => {
                let moon = &cosmos.nav.moons(cosmos.shown)[i];
                moon.round() || target == Some(*id) || about(moon.planet)
            }
            _ => true,
        })
        .map(|(id, beacon)| {
            let (at, radius, rank) = match beacon.anchor {
                Anchor::Star => ([0.0; 3], system.star.radius, 1),
                Anchor::Companion(i) => (
                    system.companion_state(i, universe).position,
                    system.companions[i].star.radius,
                    1,
                ),
                Anchor::Planet(i) => (
                    system.planet_state(i, universe).position,
                    system.planets[i].radius,
                    2,
                ),
                Anchor::Moon(i) => (
                    cosmos.nav.moon_position(cosmos.shown, i, universe),
                    cosmos.nav.moons(cosmos.shown)[i].radius,
                    if cosmos.nav.moons(cosmos.shown)[i].round() {
                        4
                    } else {
                        6
                    },
                ),
                Anchor::Portal(i) => (cosmos.nav.portal_position(i, universe), 0.0, 3),
                Anchor::Station => (
                    mmo_protocol::sol::station_state(system, universe).position,
                    0.0,
                    3,
                ),
                // (Its middle, not where ships come out beside it.)
                Anchor::Sight(_) => {
                    let middle = cosmos.nav.world(beacon.frame(id), [0.0; 3], universe);
                    (middle, 0.0, 5)
                }
                Anchor::Belt(_) | Anchor::Platform(_) | Anchor::Town => {
                    (cosmos.nav.beacon_world(id, universe), 0.0, 5)
                }
            };
            Named {
                name: beacon.name(french),
                beacon: Some(id),
                from_view: DVec3::from_array(at) - view,
                radius,
                rank: if target == Some(id) { 0 } else { rank },
            }
        })
        .filter(|b| b.rank != 6 || b.from_view.length() < CRUMBS)
        .collect();
    for (name, at, radius, _) in nav::neighbours(cosmos.shown) {
        all.push(Named {
            name: neighbour_name(name),
            beacon: None,
            from_view: DVec3::from_array(at) - view,
            radius,
            rank: 3,
        });
    }
    all
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn name_bodies(
    (time, graphics): (Res<Time>, Res<crate::graphics::Graphics>),
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    autopilot: Res<Autopilot>,
    passage: Res<Passage>,
    mut labels: ResMut<Labels>,
    flown: Query<&Ship, With<Helmed>>,
    cameras: Query<(&Camera, &Transform, &Projection), With<MainCamera>>,
    mut tags: Query<(
        &NameTag,
        &mut Text,
        &mut TextColor,
        &mut Node,
        &mut Visibility,
    )>,
) {
    // What is shown: a text, where (its top left corner), and whether it is the destination's.
    let mut shown: Vec<(String, Vec2, bool)> = Vec::new();
    labels.0.clear();
    if !flown.is_empty()
        && !passage.in_tunnel(time.elapsed_secs_f64())
        && let Ok((camera, eye, projection)) = cameras.single()
        && let Some(size) = camera.logical_viewport_size()
    {
        let fov = match projection {
            Projection::Perspective(p) => p.fov,
            _ => 1.0,
        };
        let focal = size.y * 0.5 / (fov * 0.5).tan();
        let view = origin.0 + eye.translation.as_dvec3();
        let target = autopilot.engaged().then_some(autopilot.target).flatten();
        let universe = session.universe_time(&time);
        let all = bodies(&cosmos, universe, view, target);
        let mut order: Vec<&Named> = all
            .iter()
            .filter(|b| !hidden(b, &all))
            // Down on a world, or near it, its name is in the panels; it still hides the others.
            .filter(|b| b.radius == 0.0 || b.from_view.length() > b.radius * 1.15)
            .collect();
        order.sort_by(|a, b| {
            let nearer = a.from_view.length().total_cmp(&b.from_view.length());
            a.rank.cmp(&b.rank).then(nearer)
        });
        for body in order {
            let d = body.from_view.length().max(1.0);
            let way = eye.rotation.inverse() * (body.from_view / d).as_vec3();
            if way.z > -0.05 || shown.len() == TAGS {
                continue;
            }
            let center = size * 0.5 + Vec2::new(way.x, -way.y) / -way.z * focal;
            let disc = (body.radius / d).min(0.95).asin().tan() as f32 * focal;
            if center.x < 0.0 || center.x > size.x || center.y < 0.0 || center.y > size.y {
                continue;
            }
            // Under a small disc; beside a great one, clear of the ship in the middle.
            let corner = if disc < 60.0 {
                Vec2::new(center.x - WIDTH * 0.5, center.y + disc + 7.0)
            } else {
                let right = (center.x + disc - WIDTH * 0.5 + 60.0).min(size.x - WIDTH);
                Vec2::new(right, center.y - HEIGHT * 0.5)
            };
            let width = |text: &str| text.chars().count() as f32 * 7.5 + 12.0;
            let taken = shown.iter().any(|(text, at, _)| {
                let wide = (width(text.lines().next().unwrap_or("")) + width(body.name)) * 0.5;
                (at.x - corner.x).abs() < wide && (at.y - corner.y).abs() < HEIGHT
            });
            let middle = corner.x + WIDTH * 0.5 - size.x * 0.5;
            let on_desk = middle.abs() < DESK.x && corner.y > size.y - DESK.y - HEIGHT;
            if taken || on_desk || corner.y < TOP || corner.y > size.y - HEIGHT {
                continue;
            }
            let far = (d - body.radius).max(0.0);
            let far = if far > 0.1 * LIGHT_YEAR {
                format!("{:.2} {}", far / LIGHT_YEAR, t("ly", "al"))
            } else {
                distance_text(far)
            };
            let middle = corner + Vec2::new(WIDTH, HEIGHT) * 0.5;
            let place = Rect::from_center_size(middle, Vec2::new(width(body.name), HEIGHT));
            labels.0.push((place, body.name, body.beacon));
            shown.push((format!("{}\n{far}", body.name), corner, body.rank == 0));
        }
    }
    shown.truncate(graphics.bodies());
    labels.0.truncate(graphics.bodies());
    for (tag, mut text, mut color, mut node, mut seen) in &mut tags {
        let Some((line, at, target)) = shown.get(tag.0) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        seen.set_if_neq(Visibility::Inherited);
        if text.0 != *line {
            text.0.clone_from(line);
        }
        color.set_if_neq(TextColor(if *target {
            crate::ui::ACCENT
        } else {
            Color::srgba(0.85, 0.93, 1.0, 0.85)
        }));
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_body_has_its_name_and_a_planet_hides_what_is_behind() {
        let mut cosmos = Cosmos::default();
        let from = DVec3::from_array(cosmos.nav.beacon_world(0, 0.0));
        let sol = bodies(&cosmos, 0.0, from, None);
        // The Sun, twelve planets, the round moons, three belts, the portal, the station, its
        // sights and the seat of its power; none of the crumbs.
        let round = cosmos.nav.moons(nav::SOL).iter().filter(|m| m.round());
        assert_eq!(sol.len(), 1 + 12 + round.count() + 3 + 2 + 9);
        cosmos.shown = nav::PROXIMA;
        let proxima = bodies(&cosmos, 0.0, DVec3::new(1.0e10, 0.0, 0.0), None);
        assert!(proxima.iter().any(|b| b.name.contains("Alpha")));
        let at = |x: f64, y: f64, radius: f64| Named {
            name: "",
            beacon: None,
            from_view: DVec3::new(x, y, 0.0),
            radius,
            rank: 2,
        };
        let all = [
            at(100.0, 0.0, 10.0),
            at(1_000.0, 20.0, 1.0),
            at(1_000.0, 300.0, 1.0),
        ];
        assert!(!hidden(&all[0], &all));
        assert!(hidden(&all[1], &all));
        assert!(!hidden(&all[2], &all));
    }
}
