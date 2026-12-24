//! The menu of a right click, the mouse free, on anything one sees: a world, the star, a portal or a
//! relay, a station, a ship, a base, someone, a piece of furniture, the ground. For now it holds "Head
//! there" and "Infos". What is under the mouse is found by a ray from the view: the nearest thing it
//! meets; or the name written over the view, when the click is on one.

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::deck::{self, Prop, Role};
use mmo_protocol::nav::{self, Anchor, Frame};
use mmo_protocol::{PlanetKind, Source, StarKind, orbit, rules, stars};

use crate::asteroid::Asteroid;
use crate::compas::Compas;
use crate::fauna::{Creature, Fauna, Plan};
use crate::lang::{french, t};
use crate::lens::{enters, first_solid, hides};
use crate::names::{self, Labels};
use crate::others::Other;
use crate::player::{self, Footing, Player, Underfoot, keys_direction};
use crate::ship::{Helm, Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Origin, distance_text, number};
use crate::station::{Deck, Insides, Person, Station, room_here};
use crate::system::Frames;
use crate::travel::{Autopilot, Goal, Passage, set_off};
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, Lights, SOFT};
use crate::voxel::{Finish, Solid, VoxelBody};
use crate::{InGame, Screen, Session};

pub struct ContextPlugin;

impl Plugin for ContextPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Context>()
            .init_resource::<Stroll>()
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (ask, point, choose, draw, stroll)
                    .chain()
                    .after(crate::travel::walk_to_ship)
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            );
    }
}

/// The menu, while it is open.
#[derive(Resource, Default)]
pub struct Context {
    /// Where a right click was made, to be looked into.
    pub asked: Option<Vec2>,
    pub open: Option<Open>,
    /// Where the right button went down, and how far the mouse has gone since.
    pressed: Option<(Vec2, f32)>,
}

/// What was clicked, and what is said of it.
pub struct Open {
    at: Vec2,
    pub kind: &'static str,
    pub title: String,
    distance: f64,
    go: Result<Go, &'static str>,
    lines: Vec<(&'static str, String)>,
    words: &'static str,
    pub infos: bool,
    /// Drawn as it is now.
    drawn: bool,
}

impl Open {
    /// Its infos too.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn unfold(&mut self) {
        self.infos = true;
        self.drawn = false;
    }
}

/// How to head there.
#[derive(Clone, Debug)]
pub enum Go {
    /// By the autopilot: to a beacon, and down beside a base if one is given.
    Beacon(u32, Option<u64>),
    /// By the autopilot to a world, and down on it about a place (the way from its centre, in its
    /// own turning frame).
    Land(u32, [f32; 3]),
    /// By ship, to a point of the frame one is in.
    Fly(Goal),
    /// On foot, to so near a point of the ground or of the deck.
    Walk(Vec3, f32),
}

/// A walk by oneself to a point: what is left of the way.
#[derive(Resource, Default)]
pub struct Stroll {
    way: Vec<Vec2>,
    stop: f32,
    nearest: f32,
    since: f64,
    moving: bool,
}

fn forget(mut context: ResMut<Context>, mut stroll: ResMut<Stroll>) {
    *context = Context::default();
    *stroll = Stroll::default();
}

/// How far the mouse may go between the button down and up for it to be a click, pixels.
const STILL: f32 = 5.0;

/// A click of the right button, the mouse free; or the reasons to close the menu.
#[allow(clippy::too_many_arguments)]
fn ask(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    windows: Query<(&Window, &CursorOptions), With<PrimaryWindow>>,
    interactions: Query<&Interaction>,
    compas: Option<Res<Compas>>,
    mut context: ResMut<Context>,
) {
    let Ok((window, cursor)) = windows.single() else {
        return;
    };
    let over_ui = interactions.iter().any(|i| *i != Interaction::None);
    let away = !over_ui
        && (buttons.just_pressed(MouseButton::Left) || buttons.just_pressed(MouseButton::Right));
    let building = compas.is_some_and(|c| c.active);
    if context.open.is_some() && (away || building || keys.just_pressed(KeyCode::Escape)) {
        context.open = None;
    }
    if buttons.just_pressed(MouseButton::Right) {
        let free = cursor.grab_mode != CursorGrabMode::Locked && !over_ui && !building;
        context.pressed = window
            .cursor_position()
            .filter(|_| free)
            .map(|at| (at, 0.0));
    }
    if let Some((at, gone)) = context.pressed {
        let gone = gone + motion.delta.length();
        context.pressed = Some((at, gone));
        if !buttons.pressed(MouseButton::Right) {
            context.pressed = None;
            if gone < STILL {
                context.asked = Some(at);
            }
        }
    }
}

/// A creature as it is described: its species, how it is built, its length and height in metres,
/// whether it is grown.
struct Beast {
    name: String,
    plan: Plan,
    long: f32,
    tall: f32,
    grown: bool,
}

/// What is under the mouse.
enum Thing {
    Beacon(u32),
    Neighbour(&'static str),
    /// A star of the sky, by its catalogue id.
    Sky(u32),
    /// A place on the ground of a world seen from above (its beacon, and the way from its centre
    /// in its own frame).
    Surface(u32, [f32; 3]),
    Station(Vec3),
    Asteroid(Vec3),
    Ship(Entity, Vec3),
    Someone(Entity, Vec3),
    Person(Role, Vec3),
    Creature(Beast, Vec3),
    Aboard(Vec3, Option<(Finish, [f32; 4])>),
    Ground(Vec3),
}

/// Where a look comes nearest to a line standing up from `feet`, if that near.
fn meets_body(from: Vec3, way: Vec3, feet: Vec3, up: Vec3) -> Option<f32> {
    (0..8).find_map(|k| {
        let part = feet + up * (0.25 + k as f32 * 0.2);
        let along = (part - from).dot(way);
        (along > 0.3 && (part - from - way * along).length() < 0.34).then_some(along)
    })
}

type Scene<'w, 's> = (
    Query<'w, 's, &'static GlobalTransform, With<Station>>,
    Query<'w, 's, &'static VoxelBody, With<Insides>>,
    Query<'w, 's, (&'static Solid, &'static GlobalTransform)>,
    Query<'w, 's, &'static GlobalTransform, With<Asteroid>>,
    Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static VoxelBody,
            &'static GlobalTransform,
        ),
    >,
    Query<'w, 's, (Entity, &'static Other, &'static GlobalTransform)>,
    Query<
        'w,
        's,
        (
            &'static Person,
            &'static GlobalTransform,
            &'static Visibility,
        ),
    >,
    Query<'w, 's, &'static GlobalTransform>,
    Query<
        'w,
        's,
        (
            &'static Creature,
            &'static GlobalTransform,
            &'static Visibility,
        ),
    >,
);

/// The nearest thing under the mouse, and what is said of it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn point(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    (deck, frames, labels, underfoot, fauna): (
        Res<Deck>,
        Res<Frames>,
        Res<Labels>,
        Res<Underfoot>,
        Res<Fauna>,
    ),
    cameras: Query<(&Camera, &GlobalTransform, &Projection), With<MainCamera>>,
    flown: Query<(Entity, &Ship, Option<&ChildOf>), With<Helmed>>,
    walkers: Query<(&Footing, &GlobalTransform, Option<&ChildOf>), With<Player>>,
    scene: Scene,
    mut context: ResMut<Context>,
    sky: Res<crate::sky::SkyStars>,
) {
    let Some(at) = context.asked.take() else {
        return;
    };
    let (stations, insides, solids, rocks, ships, others, people, places, creatures) = scene;
    let (Ok((camera, eye, projection)), Ok((footing, body, under)), Ok(station)) =
        (cameras.single(), walkers.single(), stations.single())
    else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(eye, at) else {
        return;
    };
    let (from, way) = (ray.origin, *ray.direction);
    let universe = session.universe_time(&time);
    let pilot = flown.single().ok();
    // The frame one is in, whatever moves there, and where it is in the scene.
    let (frame, holder) = match pilot {
        Some((_, ship, parent)) => (ship.frame, parent),
        None => (footing.frame, under),
    };
    let home = holder
        .and_then(|p| places.get(p.parent()).ok())
        .unwrap_or(station)
        .affine()
        .inverse();

    let mut found: Vec<(f32, Thing)> = Vec::new();
    let inside = station.affine().inverse();
    let (near, look) = (inside.transform_point3(from), inside.transform_vector3(way));
    let by_station = near.length() < 60_000.0;
    if near.length() < 1_500.0
        && let Ok(hull) = insides.single()
        && let Some((cell, d)) = first_solid(&hull.grid, near, look, 1_500.0)
    {
        let met = near + look * d;
        let voxel = hull.grid.get(cell);
        let paint = (hull.grid.finish(voxel), hull.grid.color(voxel));
        let aboard = met.y > -1.0 && deck.room_at(met.x, met.z).is_some();
        found.push((
            d,
            if aboard {
                Thing::Aboard(met, Some(paint))
            } else {
                Thing::Station(met)
            },
        ));
    }
    for (solid, at) in solids.iter().filter(|_| by_station) {
        let into = at.affine().inverse();
        let start = into.transform_point3(from);
        let look = into.transform_vector3(way).normalize_or(Vec3::Z);
        if let Some(first) = enters(start, look, solid.min, solid.max) {
            let begin = (first - solid.grid.scale).max(0.0);
            let reach = (solid.max - solid.min).length() + solid.grid.scale * 2.0;
            if let Some((_, d)) = first_solid(&solid.grid, start + look * begin, look, reach) {
                let met = at.transform_point(start + look * (begin + d));
                let d = met.distance(from);
                found.push((d, Thing::Station(inside.transform_point3(met))));
            }
        }
    }
    for rock in rocks.iter().filter(|_| by_station) {
        let to = rock.translation() - from;
        let along = to.dot(way);
        if hides(to, rules::ASTEROID_RADIUS, way, f32::INFINITY) {
            let d = along - rules::ASTEROID_RADIUS * 0.9;
            found.push((
                d.max(1.0),
                Thing::Asteroid(inside.transform_point3(rock.translation())),
            ));
        }
    }
    for (entity, ship, grid, at) in &ships {
        let to = at.translation() - from;
        let along = to.dot(way);
        // (Far off, a little around it will do.)
        let aside = (to - way * along).length();
        if along < -ship.extent || aside > ship.extent + along.max(0.0) * 0.008 {
            continue;
        }
        let into = at.affine().inverse();
        let start = into.transform_point3(from);
        let look = into.transform_vector3(way).normalize_or(Vec3::Z);
        let skip = (along - ship.extent - 2.0).max(0.0);
        let met = first_solid(
            &grid.grid,
            start + look * skip,
            look,
            ship.extent * 2.0 + 6.0,
        )
        .map(|(_, d)| d + skip)
        .or((aside < along * 0.008 && along > 60.0).then_some(along));
        if let Some(d) = met {
            let place = home.transform_point3(at.translation());
            found.push((d, Thing::Ship(entity, place)));
        }
    }
    for (entity, _, at) in &others {
        if let Some(d) = meets_body(from, way, at.translation(), *at.up()) {
            found.push((
                d,
                Thing::Someone(entity, home.transform_point3(at.translation())),
            ));
        }
    }
    for (person, at, seen) in &people {
        if *seen != Visibility::Hidden
            && let Some(d) = meets_body(from, way, at.translation(), *at.up())
        {
            found.push((
                d,
                Thing::Person(person.role, home.transform_point3(at.translation())),
            ));
        }
    }
    for (creature, at, seen) in &creatures {
        let Some(species) = fauna
            .species(creature)
            .filter(|_| *seen != Visibility::Hidden)
        else {
            continue;
        };
        let (long, tall) = (
            species.long * creature.grown(),
            species.tall * creature.grown(),
        );
        // Balls along its back, down to its feet.
        let met = (0..9).find_map(|k| {
            let (z, y) = ((k % 3) as f32 - 1.0, (k / 3) as f32);
            let part =
                at.translation() + at.up() * tall * (0.2 + 0.3 * y) + at.back() * long * 0.3 * z;
            let along = (part - from).dot(way);
            let r = (long * 0.17).max(tall * 0.17) + along * 0.006;
            (along > 0.3 && (part - from - way * along).length() < r).then_some(along)
        });
        if let Some(d) = met {
            let beast = Beast {
                name: species.name.clone(),
                plan: species.plan,
                long,
                tall,
                grown: creature.grown() > 0.7,
            };
            let place = home.transform_point3(at.translation());
            found.push((d - long * 0.2, Thing::Creature(beast, place)));
        }
    }
    // The ground one stands on, followed until the look goes into it.
    if let Some(site) = underfoot.0.as_ref().filter(|_| pilot.is_none()) {
        let (start, look) = (home.transform_point3(from), home.transform_vector3(way));
        let mut d = 0.0;
        while d < 4_000.0 {
            let p = start + look * d;
            let over = p.y - site.height(p.x, p.z);
            if over <= 0.0 {
                found.push((d, Thing::Ground(p)));
                break;
            }
            d += (over * 0.4).clamp(0.1, 25.0);
        }
    }
    // The portals' rings.
    for (id, beacon) in (0u32..).zip(&cosmos.nav.beacons) {
        if !matches!(beacon.anchor, Anchor::Portal(_)) || beacon.system != cosmos.shown {
            continue;
        }
        let Some(place) = frames.beacons.get(&id).and_then(|e| places.get(*e).ok()) else {
            continue;
        };
        let into = place.affine().inverse();
        let (start, look) = (into.transform_point3(from), into.transform_vector3(way));
        let d = -start.z / look.z;
        let across = (start + look * d).xy().length();
        if d > 0.0 && across < nav::PORTAL_RADIUS + nav::PORTAL_TUBE + d * 0.008 {
            found.push((d, Thing::Beacon(id)));
        }
    }
    // The bodies, as their names know them.
    let view = origin.0 + eye.translation().as_dvec3();
    let fov = match projection {
        Projection::Perspective(p) => p.fov,
        _ => 1.0,
    };
    let height = camera.logical_viewport_size().map_or(720.0, |s| s.y);
    // Some pixels around a point of light.
    let around = f64::from(12.0 * 2.0 * (fov * 0.5).tan() / height);
    let bodies = names::bodies(&cosmos, universe, view, None);
    for body in &bodies {
        let d = body.from_view.length().max(1.0);
        let aside = body.from_view.angle_between(way.as_dvec3());
        let disc = (body.radius / d).min(1.0).asin();
        if aside < disc.max(around) && !(body.radius == 0.0 && d < 3.0e5) {
            let thing = match body.beacon {
                Some(id) => surface(&cosmos, id, body.from_view, way.as_dvec3(), universe)
                    .map_or(Thing::Beacon(id), |spot| Thing::Surface(id, spot)),
                None => Thing::Neighbour(body.name),
            };
            found.push(((d - body.radius * 0.999) as f32, thing));
        }
    }
    // A name written over the view goes first: it is what was aimed at.
    let written = labels.0.iter().find(|(place, ..)| place.contains(at));
    let thing = match written {
        Some((_, name, beacon)) => Some(match beacon {
            Some(id) => Thing::Beacon(*id),
            None => Thing::Neighbour(name),
        }),
        None => found
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, thing)| thing),
    };
    // Nothing else: a star of the sky, if the look points at one.
    let thing = thing.or_else(|| sky.at(way, (around as f32) * 0.6).map(Thing::Sky));
    let Some(thing) = thing else {
        return;
    };
    let here = Here {
        cosmos: &cosmos,
        deck: &deck,
        session: &session,
        universe,
        view,
        frame,
        flying: pilot.map(|(entity, ship, _)| (entity, ship.extent)),
        feet: home.transform_point3(body.translation()),
        eye: home.transform_point3(from),
        ships: &ships,
        others: &others,
        underfoot: &underfoot,
    };
    context.open = Some(describe(thing, &here, at));
}

/// What is needed to say what a thing is, and how to head there.
struct Here<'a, 'w, 's> {
    cosmos: &'a Cosmos,
    deck: &'a Deck,
    session: &'a Session,
    universe: f64,
    view: DVec3,
    frame: Frame,
    /// The ship flown, and its size.
    flying: Option<(Entity, f32)>,
    feet: Vec3,
    eye: Vec3,
    ships: &'a Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static VoxelBody,
            &'static GlobalTransform,
        ),
    >,
    others: &'a Query<'w, 's, (Entity, &'static Other, &'static GlobalTransform)>,
    underfoot: &'a Underfoot,
}

impl Here<'_, '_, '_> {
    /// By ship, to so near a point of the frame one is in.
    fn fly(&self, at: Vec3, stop: f32, name: &str) -> Result<Go, &'static str> {
        if let (Frame::Ground { .. }, Some(_)) = (self.frame, self.flying) {
            return Err(t(
                "Leave the ship first (F)",
                "Sortez d'abord du vaisseau (F)",
            ));
        }
        Ok(Go::Fly(Goal {
            frame: self.frame,
            at,
            stop: stop + self.flying.map_or(12.0, |(_, extent)| extent),
            name: name.to_string(),
        }))
    }

    /// On foot, to so near a point of the deck or of the ground.
    /// At the controls, the ship goes there instead, as near as it can.
    fn walk(&self, at: Vec3, stop: f32) -> Result<Go, &'static str> {
        if self.flying.is_some() {
            return self.fly(at, stop.max(20.0), t("There", "Là-bas"));
        }
        Ok(Go::Walk(at, stop))
    }
}

/// Where a look meets the ground of a world one can land on, seen from afar: the way from its
/// centre, in its own turning frame.
fn surface(cosmos: &Cosmos, id: u32, center: DVec3, way: DVec3, universe: f64) -> Option<[f32; 3]> {
    let (_, body, terrain) = cosmos.nav.body(id)?;
    if !terrain.landable() {
        return None;
    }
    let way = way.normalize_or_zero();
    let along = center.dot(way);
    let gap = along * along - (center.length_squared() - terrain.radius * terrain.radius);
    if gap < 0.0 || along <= 0.0 {
        return None;
    }
    let hit = way * (along - gap.sqrt()) - center;
    let spin = crate::terrain::spin_of(cosmos, body, universe);
    Some((spin.inverse() * hit.normalize()).as_vec3().to_array())
}

/// A star of the sky: what the catalogues know of it, and the way there if there is one yet.
fn sky_star(open: &mut Open, id: u32, here: &Here) {
    let catalog = stars::Catalog::parse(stars::BRIGHT).ok();
    let Some(star) = catalog
        .as_ref()
        .and_then(|c| c.stars().find(|s| s.id == id))
    else {
        return;
    };
    let viewer = nav::catalog_position(here.cosmos.shown);
    let p = star.position_ly();
    let ly = ((p[0] - viewer[0]).powi(2) + (p[1] - viewer[1]).powi(2) + (p[2] - viewer[2]).powi(2))
        .sqrt();
    open.kind = t("Star", "Étoile");
    open.title = stars::proper_name(id)
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} {id}", t("Star", "Étoile")));
    open.distance = ly * nav::LIGHT_YEAR;
    open.lines.push((
        t("Brightness", "Éclat"),
        format!(
            "{} {}",
            t("magnitude", "magnitude"),
            number(star.magnitude_from(viewer), 1)
        ),
    ));
    if let Some(bv) = star.color_index() {
        let kelvin = 4600.0 * (1.0 / (0.92 * bv + 1.7) + 1.0 / (0.92 * bv + 0.62));
        open.lines.push((
            t("Surface", "Surface"),
            format!("{} K", number((kelvin / 100.0).round() * 100.0, 0)),
        ));
    }
    let light = 10f64.powf(0.4 * (stars::SUN_ABSOLUTE_MAGNITUDE - star.absolute_magnitude()));
    open.lines.push((
        t("Light", "Lumière"),
        format!(
            "{} × {}",
            number(light, if light < 10.0 { 2 } else { 0 }),
            t("the Sun", "le Soleil")
        ),
    ));
    let planets: Vec<&str> = stars::PLANETS
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split('\t');
            (f.next()?.parse::<u32>().ok()? == id)
                .then(|| f.next())
                .flatten()
        })
        .collect();
    if !planets.is_empty() {
        open.lines.push((
            t("Known planets", "Planètes connues"),
            planets.len().to_string(),
        ));
        open.lines.push((
            t("Among them", "Dont"),
            planets
                .iter()
                .take(3)
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    open.words = t(
        "A real star, where the catalogues put it (AT-HYG: Tycho-2, Gaia, Hipparcos).",
        "Une vraie étoile, là où les catalogues la placent (AT-HYG : Tycho-2, Gaia, Hipparcos).",
    );
    // Every one of them can be gone to.
    let star_beacon = mmo_protocol::reach::system_of_star(id)
        .and_then(|system| here.cosmos.nav.star_beacon(system));
    open.go = match star_beacon {
        Some(beacon) => Ok(Go::Beacon(beacon, None)),
        None => Err(t("Out of reach", "Hors d'atteinte")),
    };
}

/// What a star is.
pub fn star_kind(kind: StarKind) -> &'static str {
    match kind {
        StarKind::Shining => t("Star", "Étoile"),
        StarKind::WhiteDwarf => t("White dwarf", "Naine blanche"),
        // (Magnetars and the quiet ones turn in seconds.)
        StarKind::Pulsar { period } if period > 5.0 => t("Neutron star", "Étoile à neutrons"),
        StarKind::Pulsar { .. } => t("Pulsar", "Pulsar"),
        StarKind::BlackHole { .. } => t("Black hole", "Trou noir"),
        StarKind::Supernova { .. } => t("Supernova under way", "Supernova en cours"),
    }
}

/// Where what the game shows of a place comes from; none for what people built.
pub fn source(nav: &nav::Nav, beacon: &nav::Beacon) -> Option<&'static str> {
    let system = nav.system(beacon.system);
    let real = match beacon.anchor {
        Anchor::Star => system.source != Source::Made,
        Anchor::Companion(i) => !system.companions[i].made && system.source != Source::Made,
        Anchor::Planet(_) => system.source == Source::Real,
        Anchor::Moon(i) => nav.moons(beacon.system)[i].known,
        Anchor::Belt(_) => true,
        Anchor::Station
        | Anchor::Portal(_)
        | Anchor::Platform(_)
        | Anchor::Sight(_)
        | Anchor::Town => return None,
    };
    Some(if real {
        t("real data", "données réelles")
    } else {
        t("procedural", "procédural")
    })
}

/// What is known of a star that is no ordinary one, and how the game shows it.
fn about_star(open: &mut Open, star: &mmo_protocol::Star, universe: f64) {
    let suns = star.mass / orbit::SOLAR_MASS;
    let radius = match star.kind {
        StarKind::BlackHole { .. } => t("Horizon", "Horizon"),
        _ => t("Radius", "Rayon"),
    };
    open.lines = vec![
        (radius, distance_text(star.radius)),
        (
            t("Mass", "Masse"),
            format!(
                "{} × {}",
                number(suns, if suns < 1_000.0 { 2 } else { 0 }),
                t("the Sun", "le Soleil")
            ),
        ),
    ];
    open.words = match star.kind {
        StarKind::Shining | StarKind::WhiteDwarf => t(
            "Never look at it bare: your visor, the canopy and the windows darken before it.",
            "Ne le regardez jamais à nu : la visière, la verrière et les vitres s'assombrissent devant lui.",
        ),
        StarKind::Pulsar { period } => {
            let pace = if period == mmo_protocol::exotic::UNKNOWN_TURN {
                t("nobody knows", "nul ne le sait").to_string()
            } else if period < 1.0 {
                format!("{} ms", number(period * 1_000.0, 1))
            } else {
                format!("{} s", number(period, 2))
            };
            open.lines.push((t("Turns in", "Tourne en"), pace));
            t(
                "What a dead star left, as heavy as the Sun, as wide as a city. Its beams are shown slowed down.",
                "Le reste d'une étoile morte, lourd comme le Soleil, large comme une ville. Ses faisceaux sont montrés au ralenti.",
            )
        }
        StarKind::BlackHole { feeding: true } => t(
            "Its disc is seen above and below at once: its gravity bends the light round it.",
            "On voit son disque dessus et dessous à la fois : sa gravité courbe la lumière autour de lui.",
        ),
        StarKind::BlackHole { feeding: false } => t(
            "Nothing falls into it: only a thin ring of light betrays it.",
            "Rien n'y tombe : seul un mince anneau de lumière le trahit.",
        ),
        StarKind::Supernova { since } => {
            open.lines
                .push((t("Exploded", "A explosé il y a"), days(universe - since)));
            open.lines
                .push((t("Shell", "Coquille"), distance_text(star.extent(universe))));
            t(
                "Its shell flies out at ten thousand kilometres a second.",
                "Sa coquille s'étend de dix mille kilomètres par seconde.",
            )
        }
    };
}

pub fn kind_of(kind: PlanetKind) -> &'static str {
    match kind {
        PlanetKind::Molten => t("Molten world", "Monde en fusion"),
        PlanetKind::Rocky => t("Rocky planet", "Planète rocheuse"),
        PlanetKind::Viable => t("Living world", "Monde vivant"),
        PlanetKind::Ice => t("Ice world", "Monde de glace"),
        PlanetKind::GasGiant => t("Gas giant", "Géante gazeuse"),
    }
}

/// A gravity at a ground, against the Earth's.
fn gravity(mass: f64, radius: f64) -> String {
    format!(
        "{} g",
        number(orbit::G * mass / (radius * radius) / 9.81, 2)
    )
}

fn days(seconds: f64) -> String {
    let (days, hours) = (seconds.abs() / 86_400.0, seconds.abs() / 3_600.0);
    if days > 800.0 {
        format!("{} {}", number(days / 365.25, 1), t("years", "ans"))
    } else if days > 2.0 {
        format!("{} {}", number(days, 1), t("days", "jours"))
    } else {
        format!("{} h", number(hours, 1))
    }
}

fn role_of(role: Role) -> (&'static str, &'static str) {
    match role {
        Role::Explorer => (
            t("Explorer", "Explorateur"),
            t(
                "Back from a mission, or about to leave on one.",
                "De retour de mission, ou sur le point de repartir.",
            ),
        ),
        Role::Scientist => (
            t("Scientist", "Scientifique"),
            t(
                "Looking for a way out of the Big Rip.",
                "Cherche une issue au Big Rip.",
            ),
        ),
        Role::Technician => (
            t("Technician", "Technicien"),
            t(
                "Keeps the station in one piece.",
                "Garde la station en un seul morceau.",
            ),
        ),
        Role::Medic => (
            t("Medic", "Soignant"),
            t(
                "Looks after those who come back.",
                "Veille sur ceux qui reviennent.",
            ),
        ),
        Role::Steward => (
            t("Steward", "Intendant"),
            t(
                "Sees that everyone aboard wants for nothing.",
                "Veille à ce que personne à bord ne manque de rien.",
            ),
        ),
        Role::Resident => (t("Resident", "Résident"), t("Lives aboard.", "Vit à bord.")),
    }
}

/// How a creature is built, and what one sees of its ways.
fn plan_of(plan: Plan) -> (&'static str, &'static str) {
    match plan {
        Plan::Crawler => (
            t("many-legged crawler", "rampant à pattes multiples"),
            t("Combs the ground.", "Passe le sol au peigne fin."),
        ),
        Plan::Flyer => (
            t("winged flyer", "volant ailé"),
            t(
                "Rides the winds of its world.",
                "Monte les vents de son monde.",
            ),
        ),
        Plan::Hopper => (
            t("leaping hopper", "sauteur bondissant"),
            t("Goes by great leaps.", "Va par grands bonds."),
        ),
        Plan::Spider => (
            t("eight-legged stilt", "échassier à huit pattes"),
            t("Steps over everything.", "Enjambe tout."),
        ),
        Plan::Crab => (
            t("clawed shell", "carapace à pinces"),
            t("Keeps its claws ready.", "Garde ses pinces prêtes."),
        ),
        Plan::Worm => (
            t("ringed worm", "ver annelé"),
            t("Goes where it goes.", "Va où il va."),
        ),
        Plan::Grazer => (
            t("four-legged grazer", "brouteur quadrupède"),
            t("Grazes in a herd.", "Broute en troupeau."),
        ),
        Plan::Tower => (
            t("long-necked giant", "géant au long cou"),
            t("Sees far, says little.", "Voit loin, dit peu."),
        ),
        Plan::Strider => (
            t("two-legged strider", "arpenteur bipède"),
            t("Always on its way.", "Toujours en chemin."),
        ),
        Plan::Shell => (
            t("shelled walker", "marcheur à carapace"),
            t("In no hurry at all.", "Absolument pas pressé."),
        ),
        Plan::Drifter => (
            t("drifter, full of gas", "dériveur gonflé de gaz"),
            t("Hangs on the wind.", "Se laisse porter par le vent."),
        ),
    }
}

/// What a piece of furniture is called.
fn furniture(prop: &Prop) -> &'static str {
    match prop {
        Prop::Planter { .. } => t("Tree", "Arbre"),
        Prop::Bench { .. } => t("Bench", "Banc"),
        Prop::Kiosk { .. } => t("Kiosk", "Borne"),
        Prop::Pillar { .. } => t("Station map", "Plan de la station"),
        Prop::Container { .. } => t("Container", "Conteneur"),
        Prop::Statue { .. } => t("Statue", "Statue"),
        Prop::Bed { .. } => t("Bed", "Lit"),
        Prop::Desk { .. } => t("Desk", "Bureau"),
        Prop::Sofa { .. } => t("Sofa", "Canapé"),
        Prop::Table { .. } => t("Table", "Table"),
        Prop::Console { .. } => t("Console", "Console"),
        Prop::Rack { .. } => t("Rack", "Baie"),
        Prop::Tank { .. } => t("Tank", "Cuve"),
        Prop::Holo { .. } => t("Hologram", "Hologramme"),
        Prop::Plot { .. } => t("Plants", "Plantations"),
        Prop::Machine { .. } => t("Machine", "Machine"),
        Prop::Screen { .. } => t("Screen", "Écran"),
        Prop::Cot { .. } => t("Hospital bed", "Lit d'hôpital"),
        Prop::Telescope { .. } => t("Telescope", "Télescope"),
    }
}

fn matter(finish: Finish) -> &'static str {
    match finish {
        Finish::Matte => t("Matte panel", "Panneau mat"),
        Finish::Polished => t("Polished panel", "Panneau poli"),
        Finish::Metal => t("Metal", "Métal"),
        Finish::Glow => t("Light", "Lumière"),
        Finish::Glass => t("Glass", "Verre"),
        Finish::Screen => t("Active block", "Bloc actif"),
    }
}

fn describe(thing: Thing, here: &Here, at: Vec2) -> Open {
    let mut open = Open {
        at,
        kind: "",
        title: String::new(),
        distance: 0.0,
        go: Err(""),
        lines: Vec::new(),
        words: "",
        infos: false,
        drawn: false,
    };
    let from_eye = |p: Vec3| f64::from(p.distance(here.eye));
    let station_name = t("Everlasting Encounter", "Éternelle Rencontre");
    match thing {
        Thing::Beacon(id) => beacon(&mut open, id, here),
        Thing::Neighbour(name) => {
            open.kind = t("Star", "Étoile");
            open.title = name.to_string();
            open.go = Err(t("Out of reach for now", "Hors d'atteinte pour l'instant"));
            for (other, at, radius, _) in nav::neighbours(here.cosmos.shown) {
                if names::neighbour_name(other) != name {
                    continue;
                }
                open.distance = (DVec3::from_array(at) - here.view).length();
                let of_the_sun = radius / orbit::SOLAR_RADIUS;
                open.lines.push((
                    t("Radius", "Rayon"),
                    format!("{} × {}", number(of_the_sun, 2), t("the Sun", "le Soleil")),
                ));
                // Where its worlds can be reached, by the portal.
                let system = if other == "Sun" {
                    nav::SOL
                } else {
                    nav::PROXIMA
                };
                // (The others by a leap.)
                let alpha = match other {
                    "Alpha Centauri A" => Some(stars::ALPHA_CENTAURI_A),
                    "Alpha Centauri B" => Some(stars::ALPHA_CENTAURI_B),
                    _ => None,
                };
                let system = alpha.map_or(Some(system), mmo_protocol::reach::system_of_star);
                if let Some(star) = system.and_then(|s| here.cosmos.nav.star_beacon(s)) {
                    open.go = Ok(Go::Beacon(star, None));
                }
            }
        }
        Thing::Sky(id) => sky_star(&mut open, id, here),
        Thing::Surface(id, spot) => {
            beacon(&mut open, id, here);
            if open.go.is_ok() {
                open.go = Ok(Go::Land(id, spot));
            }
        }
        Thing::Station(at) => {
            open.kind = t("Station", "Station");
            open.title = station_name.to_string();
            station(&mut open, here);
            let near = here.frame == Frame::Station;
            open.distance = if near { from_eye(at) } else { open.distance };
            if near {
                open.go = here.fly(at, 60.0, station_name);
            }
        }
        Thing::Asteroid(at) => {
            open.kind = t("Asteroid", "Astéroïde");
            open.title = t("The great asteroid", "Le grand astéroïde").to_string();
            open.distance = from_eye(at);
            open.lines = vec![
                (
                    t("Diameter", "Diamètre"),
                    distance_text(f64::from(rules::ASTEROID_RADIUS) * 2.0),
                ),
                (
                    t("Mining", "Minage"),
                    format!(
                        "{} {}",
                        t("within", "à moins de"),
                        distance_text(f64::from(rules::MINING_RANGE))
                    ),
                ),
            ];
            open.words = t(
                "Its ore is the first a newcomer brings back to the hangar.",
                "Son minerai est le premier qu'un nouveau venu rapporte au hangar.",
            );
            open.go = if here.frame == Frame::Station {
                here.fly(at, rules::ASTEROID_RADIUS + 110.0, &open.title)
            } else {
                Ok(Go::Beacon(0, None))
            };
        }
        Thing::Ship(entity, at) => {
            if let Ok((_, ship, ..)) = here.ships.get(entity) {
                a_ship(&mut open, entity, ship, at, here);
            }
        }
        Thing::Someone(entity, at) => {
            if let Ok((_, other, _)) = here.others.get(entity) {
                open.kind = t("Explorer", "Explorateur");
                open.title = other.name.clone();
                open.distance = from_eye(at);
                let owned = here
                    .ships
                    .iter()
                    .filter(|(_, s, ..)| s.owner == other.name && s.base.is_none())
                    .count();
                let bases = here
                    .ships
                    .iter()
                    .filter(|(_, s, ..)| s.owner == other.name && s.base.is_some())
                    .count();
                open.lines = vec![
                    (
                        t("Plays", "Joue"),
                        if other.bot {
                            t("by itself (bot)", "tout seul (bot)").into()
                        } else {
                            t("now", "en ce moment").into()
                        },
                    ),
                    (t("Ships", "Vaisseaux"), owned.to_string()),
                ];
                if bases > 0 {
                    open.lines.push((t("Bases", "Bases"), bases.to_string()));
                }
                open.go = here.walk(at, 1.6);
            }
        }
        Thing::Person(role, at) => {
            let (name, words) = role_of(role);
            open.kind = t("Aboard the station", "À bord de la station");
            open.title = name.to_string();
            open.distance = from_eye(at);
            open.words = words;
            open.go = here.walk(at, 1.5);
        }
        Thing::Creature(beast, at) => {
            let (plan, words) = plan_of(beast.plan);
            open.kind = t("Wild life", "Vie sauvage");
            open.title = beast.name;
            open.distance = from_eye(at);
            let size = |v: f32| format!("{} m", number(v.into(), if v < 10.0 { 1 } else { 0 }));
            open.lines = vec![
                (t("Build", "Constitution"), plan.to_string()),
                (t("Length", "Longueur"), size(beast.long)),
                (t("Height", "Hauteur"), size(beast.tall)),
                (
                    t("Age", "Âge"),
                    if beast.grown {
                        t("grown", "adulte")
                    } else {
                        t("young", "jeune")
                    }
                    .to_string(),
                ),
            ];
            open.words = words;
            open.go = here.walk(at, 2.0 + beast.long * 0.6);
        }
        Thing::Aboard(at, paint) => {
            open.distance = from_eye(at);
            let room = here.deck.room_at(at.x, at.z);
            let here_is = room_here(here.deck, at).map(|(name, _)| name);
            let prop = here.deck.props.iter().find(|p| {
                let (min, max) = deck::footprint(p);
                let on = |v: f32, lo: f32, hi: f32| v > lo - 0.15 && v < hi + 0.15;
                at.y > 0.12 && at.y < 8.0 && on(at.x, min[0], max[0]) && on(at.z, min[1], max[1])
            });
            let room_name = here_is.unwrap_or(station_name);
            match prop {
                Some(prop) => {
                    open.kind = t("Aboard the station", "À bord de la station");
                    open.title = furniture(prop).to_string();
                    open.lines.push((t("Room", "Salle"), room_name.to_string()));
                }
                None => {
                    open.kind = t("Room", "Salle");
                    open.title = room_name.to_string();
                    if let Some(room) = room.filter(|_| here_is.is_some()) {
                        let (min, max) = room.bounds();
                        let area = (max[0] - min[0]) * (max[1] - min[1]);
                        open.lines
                            .push((t("Floor", "Surface"), format!("{area:.0} m²")));
                        open.lines
                            .push((t("Ceiling", "Plafond"), format!("{:.0} m", room.ceiling)));
                    }
                }
            }
            if let Some((finish, _)) = paint {
                open.lines
                    .push((t("Made of", "Matière"), matter(finish).to_string()));
            }
            open.go = here.walk(at, if prop.is_some() { 1.2 } else { 0.4 });
        }
        Thing::Ground(at) => {
            open.kind = t("Ground", "Sol");
            open.distance = from_eye(at);
            if let Frame::Ground { body, .. } = here.frame
                && let Some(beacon) = here.cosmos.nav.beacon(body)
            {
                open.title = beacon.name(french()).to_string();
                about_body(&mut open, body, beacon.anchor, here);
            }
            if let Some(site) = &here.underfoot.0 {
                let up = site.height(at.x, at.z) - site.height(here.feet.x, here.feet.z);
                open.lines.insert(
                    0,
                    (
                        t("Higher than you by", "Plus haut que vous de"),
                        format!("{up:.1} m"),
                    ),
                );
            }
            open.go = here.walk(at, 0.8);
        }
    }
    open
}

/// What a sight is, in a word or two.
pub fn sight_kind(sight: usize) -> &'static str {
    use mmo_protocol::sights::{CONTACTS, WONDERS};
    if sight < WONDERS {
        t("Wonder", "Merveille")
    } else if sight < CONTACTS {
        t("Seat of a power", "Siège d'une puissance")
    } else {
        t("Unknown presence", "Présence inconnue")
    }
}

/// Who holds a system, and how.
fn power_lines(power: &mmo_protocol::powers::Power) -> Vec<(&'static str, String)> {
    vec![
        (
            t("Held by", "Territoire"),
            power.name(french()).to_string(),
        ),
        (
            t("Ruled by", "Régime"),
            t(power.regime.0, power.regime.1).to_string(),
        ),
        (
            t("Motto", "Devise"),
            t(power.motto.0, power.motto.1).to_string(),
        ),
    ]
}

fn station(open: &mut Open, here: &Here) {
    let rooms = deck::rooms().len() - 1;
    open.lines = vec![
        (
            t("Where", "Où"),
            t("Sun–Earth L2 point", "Point L2 Soleil-Terre").to_string(),
        ),
        (t("Rooms", "Salles"), rooms.to_string()),
        (
            t("People aboard", "Habitants"),
            here.deck.npcs.len().to_string(),
        ),
    ];
    open.words = t(
        "Humanity's first giant station, where every explorer leaves from.",
        "La première station géante de l'humanité, d'où partent tous les explorateurs.",
    );
}

/// What is known of a world, a moon or a star.
fn about_body(open: &mut Open, id: u32, anchor: Anchor, here: &Here) {
    let nav = &here.cosmos.nav;
    let Some(beacon) = nav.beacon(id) else {
        return;
    };
    let system = nav.system(beacon.system);
    let radius = t("Radius", "Rayon");
    match anchor {
        Anchor::Star => {
            if let Some(power) = mmo_protocol::powers::power_of(beacon.system) {
                open.lines = power_lines(power);
            }
            about_star(open, &system.star, here.universe);
            if !system.planets.is_empty() {
                open.lines
                    .push((t("Planets", "Planètes"), system.planets.len().to_string()));
            }
            if !system.companions.is_empty() {
                open.lines
                    .push((t("Goes with", "Va avec"), system.companions[0].name.clone()));
            }
        }
        Anchor::Companion(i) => {
            let companion = &system.companions[i];
            about_star(open, &companion.star, here.universe);
            let mu = system.star.mu() + companion.star.mu();
            let round = std::f64::consts::TAU * (companion.orbit.a.powi(3) / mu).sqrt();
            open.lines
                .push((t("Goes round in", "Fait le tour en"), days(round)));
        }
        Anchor::Planet(i) => {
            let planet = &system.planets[i];
            let a = planet.orbit.a;
            let year = std::f64::consts::TAU * (a.powi(3) / system.star.mu()).sqrt();
            open.lines = vec![
                (radius, distance_text(planet.radius)),
                (t("Gravity", "Gravité"), gravity(planet.mass, planet.radius)),
                (t("Day", "Jour"), days(planet.day)),
                (t("Year", "Année"), days(year)),
                (t("From its star", "De son étoile"), distance_text(a)),
            ];
            let moons = nav.moons(beacon.system);
            let moons = moons.iter().filter(|m| m.planet == i).count();
            if moons > 0 {
                let said = if beacon.system == nav::SOL {
                    t("Known moons", "Lunes connues")
                } else {
                    t("Moons", "Lunes")
                };
                open.lines.push((said, moons.to_string()));
            }
            if let Some((en, fr)) = mmo_protocol::powers::beer_of(beacon.system, i) {
                open.lines
                    .push((t("Its beer", "Sa bière"), t(en, fr).to_string()));
            }
        }
        Anchor::Moon(i) => {
            let moon = &nav.moons(beacon.system)[i];
            let of = nav
                .beacons_of(beacon.system)
                .into_iter()
                .find(|(_, b)| b.anchor == Anchor::Planet(moon.planet))
                .map_or("", |(_, b)| b.name(french()));
            open.lines = vec![
                (t("Turns around", "Tourne autour de"), of.to_string()),
                (
                    if moon.measured {
                        radius
                    } else {
                        t("Radius, estimated", "Rayon, estimé")
                    },
                    distance_text(moon.radius),
                ),
                (t("In", "En"), days(moon.period * 86_400.0)),
                (t("At", "À"), distance_text(moon.distance)),
            ];
        }
        _ => return,
    }
    if let Some(source) = source(nav, beacon) {
        // (The ground of a real world is made up too: nobody has seen it.)
        let made = anchor.body().is_some() && beacon.system != nav::SOL && nav.landable(id);
        open.lines.push((
            t("Source", "Source"),
            if made && system.source == Source::Real {
                t(
                    "real data, ground procedural",
                    "données réelles, sol procédural",
                )
                .to_string()
            } else {
                source.to_string()
            },
        ));
    }
    if anchor.body().is_some() {
        let land = if nav.landable(id) {
            t("yes, and build there", "oui, et y construire")
        } else {
            t("no ground to stand on", "pas de sol où se poser")
        };
        open.lines
            .push((t("Landing", "Se poser"), land.to_string()));
        let bases = here
            .ships
            .iter()
            .filter(|(_, s, ..)| matches!(s.base, Some(Frame::Ground { body, .. }) if body == id))
            .count();
        if bases > 0 {
            open.lines
                .push((t("Bases built", "Bases construites"), bases.to_string()));
        }
    }
}

fn beacon(open: &mut Open, id: u32, here: &Here) {
    let nav = &here.cosmos.nav;
    let Some(beacon) = nav.beacon(id) else {
        return;
    };
    open.title = beacon.name(french()).to_string();
    let middle = match beacon.anchor {
        Anchor::Star => [0.0; 3],
        Anchor::Companion(i) => {
            nav.system(beacon.system)
                .companion_state(i, here.universe)
                .position
        }
        Anchor::Planet(i) => {
            nav.system(beacon.system)
                .planet_state(i, here.universe)
                .position
        }
        Anchor::Moon(i) => nav.moon_position(beacon.system, i, here.universe),
        Anchor::Portal(i) => nav.portal_position(i, here.universe),
        Anchor::Station => {
            mmo_protocol::sol::station_state(nav.system(beacon.system), here.universe).position
        }
        Anchor::Belt(_) | Anchor::Platform(_) | Anchor::Sight(_) | Anchor::Town => {
            nav.beacon_world(id, here.universe)
        }
    };
    open.distance = (DVec3::from_array(middle) - here.view).length();
    open.go = Ok(Go::Beacon(id, None));
    open.kind = match beacon.anchor {
        Anchor::Star => star_kind(nav.system(beacon.system).star.kind),
        Anchor::Companion(i) => star_kind(nav.system(beacon.system).companions[i].star.kind),
        Anchor::Planet(i) => kind_of(nav.system(beacon.system).planets[i].kind),
        Anchor::Moon(_) => t("Moon", "Lune"),
        Anchor::Portal(_) => t("Portal", "Portail"),
        Anchor::Station => t("Station", "Station"),
        Anchor::Belt(_) => t("Asteroid belt", "Ceinture d'astéroïdes"),
        Anchor::Platform(_) => t("Logic experiments", "Expériences logiques"),
        Anchor::Sight(i) => sight_kind(i),
        Anchor::Town => t("Party city", "Ville-fête"),
    };
    match beacon.anchor {
        Anchor::Station => station(open, here),
        Anchor::Sight(i) => {
            let sight = &mmo_protocol::sights::SIGHTS[i];
            open.words = t(sight.story.0, sight.story.1);
            if let Some(power) = mmo_protocol::powers::power_of(beacon.system)
                && i >= mmo_protocol::sights::WONDERS
            {
                open.lines = power_lines(power);
                open.lines.push((
                    t("History", "Histoire"),
                    t(power.story.0, power.story.1).to_string(),
                ));
            }
            if sight.ore.is_some() {
                open.lines
                    .push((t("Ore", "Minerai"), t("yes", "oui").to_string()));
            }
        }
        Anchor::Town => {
            open.words = t(
                "Merrynight never sees the day, and has never gone to bed. Ships land round it; \
                 the great wheel, the tavern and the palace of chance are open.",
                "Nuit-Blanche ne voit jamais le jour, et ne s'est jamais couchée. On se pose tout \
                 autour ; la grande roue, la taverne et le palais du hasard sont ouverts.",
            );
            if let Some(power) = mmo_protocol::powers::power_of(beacon.system) {
                open.lines = power_lines(power);
            }
        }
        Anchor::Portal(i) => {
            let twin = &nav::PORTALS[nav::PORTALS[i].twin];
            let leads = nav
                .beacons
                .iter()
                .find(|b| b.system == twin.system && b.anchor == Anchor::Star)
                .map_or("", |b| b.name(french()));
            open.lines = vec![
                (t("Leads to", "Mène à"), leads.to_string()),
                (
                    t("Diameter", "Diamètre"),
                    distance_text(f64::from(nav::PORTAL_RADIUS) * 2.0),
                ),
            ];
            open.words = t(
                "Ships come out of ultra-boost before the ring, then fly into it.",
                "On sort d'ultra-boost devant l'anneau, puis on vole dedans.",
            );
            if here.frame == Frame::Beacon(id) && here.flying.is_some() {
                open.go = here.fly(Vec3::ZERO, nav::PORTAL_RADIUS * 1.4, &open.title);
            }
        }
        anchor => about_body(open, id, anchor, here),
    }
}

fn a_ship(open: &mut Open, entity: Entity, ship: &Ship, at: Vec3, here: &Here) {
    open.distance = f64::from(at.distance(here.eye));
    open.title = if ship.name.is_empty() {
        t("Ship", "Vaisseau").to_string()
    } else {
        ship.name.clone()
    };
    open.lines = vec![
        (t("Owner", "Propriétaire"), ship.owner.clone()),
        (t("Blocks", "Blocs"), ship.count.to_string()),
        (
            t("Size", "Taille"),
            distance_text(f64::from(ship.extent) * 2.0),
        ),
    ];
    if let Some(Frame::Ground { body, .. }) = ship.base {
        open.kind = t("Base", "Base");
        open.title = format!("{} {}", t("Base of", "Base de"), ship.owner);
        open.go = if ship.frame == here.frame && here.flying.is_none() {
            here.walk(at, ship.extent + 1.5)
        } else if ship.frame == here.frame {
            Err(t("You are there", "Vous y êtes"))
        } else {
            Ok(Go::Beacon(body, Some(ship.id)))
        };
        return;
    }
    let own = ship.owner == here.session.name;
    open.kind = if own {
        t("Your ship", "Votre vaisseau")
    } else {
        t("Ship", "Vaisseau")
    };
    open.lines.push((
        t("At the controls", "Aux commandes"),
        ship.pilot
            .clone()
            .unwrap_or_else(|| t("nobody", "personne").into()),
    ));
    open.lines.push((
        t("Hold", "Soute"),
        format!("{} / {}", ship.hold, rules::HOLD),
    ));
    open.go = if here.flying.is_some_and(|(flown, _)| flown == entity) {
        Err(t("You are flying it", "Vous le pilotez"))
    } else if ship.warp.is_some() {
        Err(t("It is in ultra-boost", "Il est en ultra-boost"))
    } else if ship.frame != here.frame {
        // Where it is: the beacon it is by, or the world it stands on.
        match ship.frame {
            Frame::Beacon(id) | Frame::Ground { body: id, .. } => Ok(Go::Beacon(id, None)),
            _ => Err(t("Out of reach for now", "Hors d'atteinte pour l'instant")),
        }
    } else if here.flying.is_none() && at.y < rules::HANGAR_HEIGHT {
        here.walk(at, (ship.extent + 1.0).min(rules::BOARD_REACH - 1.5))
    } else {
        here.fly(at, ship.extent + 15.0, &open.title)
    };
}

#[derive(Component)]
struct Root;
#[derive(Component, Clone, Copy, PartialEq)]
enum Choice {
    Go,
    Infos,
}

const WIDTH: f32 = 284.0;
const REST: Color = Color::srgba(0.72, 0.88, 1.0, 0.07);
const LIT: Color = Color::srgba(0.07, 0.5, 0.66, 0.85);

/// What was picked in the menu is done.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn choose(
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    deck: Res<Deck>,
    helm: Option<Res<Helm>>,
    pressed: Query<(&Interaction, &Choice), Changed<Interaction>>,
    ships: Query<(&Ship, &Transform), With<Helmed>>,
    players: Query<(&Footing, &Transform), With<Player>>,
    mut context: ResMut<Context>,
    mut stroll: ResMut<Stroll>,
    mut autopilot: ResMut<Autopilot>,
) {
    let picked = pressed
        .iter()
        .find(|(i, _)| **i == Interaction::Pressed)
        .map(|(_, c)| *c);
    let Some(open) = &mut context.open else {
        return;
    };
    match picked {
        None => return,
        Some(Choice::Infos) => {
            open.infos = !open.infos;
            open.drawn = false;
            return;
        }
        Some(Choice::Go) => {}
    }
    let Ok(go) = open.go.clone() else {
        return;
    };
    context.open = None;
    let now = time.elapsed_secs_f64();
    let Ok((footing, feet)) = players.single() else {
        return;
    };
    let aboard = helm.is_some_and(|h| h.ship.is_some());
    match go {
        Go::Beacon(to, base) => {
            stroll.moving = false;
            autopilot.beside(base);
            let flown = ships.single().ok();
            set_off(
                &mut autopilot,
                &cosmos,
                &passage,
                to,
                aboard.then_some(flown).flatten(),
                footing.frame,
                now,
            );
        }
        Go::Land(to, spot) => {
            stroll.moving = false;
            autopilot.beside(None);
            autopilot.spot = Some(spot);
            let flown = ships.single().ok();
            set_off(
                &mut autopilot,
                &cosmos,
                &passage,
                to,
                aboard.then_some(flown).flatten(),
                footing.frame,
                now,
            );
        }
        Go::Fly(goal) => {
            stroll.moving = false;
            match ships.single() {
                Ok((ship, at)) if aboard => {
                    if ship.warp.is_none() && !passage.holds(now) {
                        autopilot.fly_to(goal, at.translation, now);
                    }
                }
                _ => autopilot.fly_to_on_foot(goal, now),
            }
        }
        Go::Walk(to, stop) => {
            autopilot.cancel();
            let way = if footing.frame == Frame::Station {
                way_on_deck(&deck, feet.translation, to)
            } else {
                vec![to.xz()]
            };
            if way.is_empty() {
                let none = t("No way there on foot", "Aucun chemin à pied jusque-là");
                autopilot.notice = Some((none.into(), now + 3.0));
                return;
            }
            *stroll = Stroll {
                way,
                stop,
                nearest: f32::INFINITY,
                since: now,
                moving: true,
            };
        }
    }
}

/// The way over the deck to the nearest place one can stand by a point.
fn way_on_deck(deck: &Deck, from: Vec3, to: Vec3) -> Vec<Vec2> {
    let toward = (from.xz() - to.xz()).normalize_or(Vec2::Y);
    let turn = toward.y.atan2(toward.x);
    (0..28)
        .flat_map(|ring| {
            let r = ring as f32 * 0.25;
            // From the near side first.
            (0..if ring == 0 { 1 } else { 12 }).map(move |k| {
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                let a = turn + side * ((k + 1) / 2) as f32 * std::f32::consts::FRAC_PI_6;
                to.xz() + Vec2::new(a.cos(), a.sin()) * r
            })
        })
        .filter(|p| deck.walkable(p.x, p.y, 0.4))
        .take(4)
        .map(|p| deck.walk([from.x, from.z], p.to_array()))
        .find(|way| !way.is_empty())
        .map(|way| way.into_iter().map(Vec2::from).collect())
        .unwrap_or_default()
}

/// The walk: along its way, a hop when something holds one back; any step of one's own stops it.
#[allow(clippy::too_many_arguments)]
fn stroll(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    compas: Option<Res<Compas>>,
    helm: Option<Res<Helm>>,
    mut stroll: ResMut<Stroll>,
    mut autopilot: ResMut<Autopilot>,
    runner: Option<ResMut<player::Autopilot>>,
    players: Query<&Transform, With<Player>>,
    mut ran: Local<bool>,
) {
    let (Some(mut runner), Ok(body)) = (runner, players.single()) else {
        return;
    };
    if !stroll.moving {
        if std::mem::take(&mut *ran) && !autopilot.on_foot() {
            *runner = player::Autopilot::default();
        }
        return;
    }
    *ran = true;
    let now = time.elapsed_secs_f64();
    if autopilot.engaged()
        || keys.just_pressed(KeyCode::KeyX)
        || keys_direction(&keys) != Vec2::ZERO
        || compas.is_some_and(|c| c.active)
        || helm.is_some_and(|h| h.ship.is_some())
    {
        stroll.moving = false;
        return;
    }
    let flat = body.translation.xz();
    while stroll.way.len() > 1 && stroll.way[0].distance(flat) < 0.6 {
        stroll.way.remove(0);
        stroll.nearest = f32::INFINITY;
    }
    let left = stroll.way[0].distance(flat);
    if stroll.way.len() == 1 && left < stroll.stop.max(0.4) {
        stroll.moving = false;
        return;
    }
    if left < stroll.nearest - 0.3 {
        stroll.nearest = left;
        stroll.since = now;
    }
    let stuck = now - stroll.since;
    if stuck > 6.0 {
        stroll.moving = false;
        // (As near as it gets: against what was headed for.)
        if stroll.way.len() > 1 || left > stroll.stop + 4.0 {
            let blocked = t("The way is blocked", "Le chemin est bloqué");
            autopilot.notice = Some((blocked.into(), now + 3.0));
        }
        return;
    }
    runner.0 = Some(Vec3::new(stroll.way[0].x, 0.0, stroll.way[0].y));
    runner.1 = stuck > 0.6 && (stuck * 1.2).fract() < 0.1;
}

/// The menu drawn by the mouse, again when what it says changes.
fn draw(
    mut commands: Commands,
    icons: Res<Icons>,
    scale: Res<UiScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
    roots: Query<Entity, With<Root>>,
    mut context: ResMut<Context>,
) {
    let Some(open) = context.bypass_change_detection().open.as_mut() else {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    };
    if open.drawn {
        return;
    }
    open.drawn = true;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Ok(window) = windows.single() else {
        return;
    };
    // Beside the mouse, and all of it on the screen.
    let size = Vec2::new(window.width(), window.height()) / scale.0;
    let lines = open.lines.len() as f32 * 21.0 + if open.words.is_empty() { 0.0 } else { 60.0 };
    let tall = 152.0 + if open.infos { lines + 12.0 } else { 0.0 };
    let corner = (open.at / scale.0 + Vec2::new(10.0, 4.0))
        .min(size - Vec2::new(WIDTH + 10.0, tall + 10.0))
        .max(Vec2::splat(8.0));
    commands
        .spawn((
            InGame,
            Root,
            Interaction::default(),
            GlobalZIndex(30),
            ui::glass(ACCENT),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(corner.x),
                top: Val::Px(corner.y),
                width: Val::Px(WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..ui::panel(UiRect::all(Val::Px(13.0)))
            },
        ))
        .with_children(|menu| {
            menu.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|head| {
                head.spawn(ui::kicker(open.kind.to_uppercase(), SOFT));
                head.spawn(ui::label(distance_text(open.distance), 12.0, 500, SOFT));
            });
            menu.spawn(ui::label(open.title.clone(), 18.0, 700, BRIGHT));
            let (words, can) = match &open.go {
                Ok(Go::Land(..)) => (t("Land here", "Se poser ici"), true),
                Ok(_) => (t("Head there", "Se diriger vers"), true),
                Err("") => (t("Head there", "Se diriger vers"), false),
                Err(why) => (*why, false),
            };
            for (choice, icon, words, can) in [
                (Choice::Go, Icon::Compass, words, can),
                (Choice::Infos, Icon::Info, t("Infos", "Infos"), true),
            ] {
                let mut row = menu.spawn((
                    BackgroundColor(if can { REST } else { Color::NONE }),
                    BorderColor::all(ACCENT.with_alpha(if can { 0.35 } else { 0.12 })),
                    Node {
                        height: Val::Px(34.0),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        padding: UiRect::horizontal(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: ui::corners(9.0),
                        ..default()
                    },
                ));
                let color = if can { ACCENT } else { SOFT.with_alpha(0.5) };
                row.with_children(|row| {
                    row.spawn(ui::icon(&icons, icon, 20.0, color));
                    let text = if can { BRIGHT } else { SOFT.with_alpha(0.75) };
                    row.spawn(ui::label(words, 15.0, 600, text));
                });
                if can {
                    row.insert((choice, Button, Lights(REST, LIT)));
                }
            }
            if !open.infos {
                return;
            }
            for (name, value) in &open.lines {
                menu.spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|line| {
                    line.spawn((ui::label(*name, 13.0, 400, SOFT), TextLayout::no_wrap()));
                    line.spawn(ui::label(value.clone(), 13.0, 600, BRIGHT));
                });
            }
            if !open.words.is_empty() {
                menu.spawn(ui::label(open.words, 13.0, 400, SOFT));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_walks_up_to_what_one_points_at() {
        let deck = Deck::default();
        let from = Vec3::from_array(rules::ENTRANCE);
        // To people, furniture and the middle of every room.
        let mut asked: Vec<Vec3> = Vec::new();
        asked.extend(
            deck.npcs
                .iter()
                .step_by(9)
                .map(|n| Vec3::new(n.at[0], 0.0, n.at[1])),
        );
        asked.extend(deck.props.iter().step_by(37).map(|p| {
            let (min, max) = deck::footprint(p);
            Vec3::new((min[0] + max[0]) * 0.5, 1.0, (min[1] + max[1]) * 0.5)
        }));
        assert!(asked.len() > 10);
        let found = asked
            .iter()
            .filter(|to| {
                let way = way_on_deck(&deck, from, **to);
                way.last().is_some_and(|end| end.distance(to.xz()) < 7.0)
            })
            .count();
        assert!(found * 10 >= asked.len() * 9, "{found} of {}", asked.len());
    }

    #[test]
    fn someone_is_met_where_they_stand() {
        let from = Vec3::new(0.0, 1.6, 0.0);
        let feet = Vec3::new(0.0, 0.0, -10.0);
        assert!(meets_body(from, Vec3::NEG_Z, feet, Vec3::Y).is_some());
        assert!(meets_body(from, Vec3::Z, feet, Vec3::Y).is_none());
        let aside = Vec3::new(0.1, 0.0, -1.0).normalize();
        assert!(meets_body(from, aside, feet, Vec3::Y).is_none());
    }
}
