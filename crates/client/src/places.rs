//! The navigation's panel (Tab): every place one can go, now that there are hundreds of them.
//!
//! Three tabs: the system one is in (its star, its planets with their moons beneath them, its
//! belts and portals), the bookmarks, and the stars (every system one can go to, nearest first; a
//! click on one looks into it). A search goes over them all, whatever the tab. At the bottom, the
//! place picked: what it is, how far, the way there (ultra-boost, portal, leap between the stars,
//! landing), its bookmark and the autopilot. A right click on a place goes there at once.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::nav::{self, Anchor, Frame, LIGHT_YEAR, Leg, PORTALS, SOL};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, Origin, distance_text};
use crate::travel::{Autopilot, Passage, set_off};
use crate::typing::{Field, field, matches};
use crate::ui::{self, ACCENT, BRIGHT, GO, Icon, Icons, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub struct PlacesPlugin;

impl Plugin for PlacesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NavPanel>()
            .add_systems(OnEnter(Screen::Playing), spawn_panel)
            .add_systems(
                Update,
                (show_panel, fill, bookmark, pick, refresh, scroll)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The panel's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Here,
    Kept,
    Stars,
}

/// Whether the navigation is open, what it shows, and the place picked in it.
#[derive(Resource, Default)]
pub struct NavPanel {
    pub open: bool,
    pub picked: Option<u32>,
    /// The places the player keeps, in the order they were added.
    pub bookmarks: Vec<u32>,
    pub view: View,
    /// The system looked into from the list of the stars.
    browsed: Option<usize>,
    /// What the rows were made for.
    made: Option<Made>,
    since_refresh: f32,
}

#[derive(Clone, PartialEq)]
struct Made {
    view: View,
    browsed: Option<usize>,
    search: String,
    here: usize,
    kept: Vec<u32>,
}

/// How many places are kept at most.
const BOOKMARKS: usize = 40;
/// How many of each are found by a search at most.
const FOUND: usize = 60;

#[derive(Component)]
struct PanelRoot;
/// Where the rows are.
#[derive(Component)]
struct List;
#[derive(Component)]
struct Row(u32);
#[derive(Component)]
struct RowText(u32);
/// The star beside a place's name: kept or not.
#[derive(Component)]
struct Star(u32);
/// How far a place is, beside its name.
#[derive(Component)]
struct RowFar(u32);
/// A system of the list of the stars.
#[derive(Component)]
struct SystemRow(usize);
/// Back from a system looked into to all the stars.
#[derive(Component)]
struct Back;
#[derive(Component)]
struct TabButton(View);
#[derive(Component)]
struct Search;
#[derive(Component)]
struct Engage;
#[derive(Component)]
struct Cancel;
/// The bookmark of the place picked.
#[derive(Component)]
struct Keep;
#[derive(Component)]
struct KeepStar;
/// The texts that change: the tabs' names and the place picked.
#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    Tab(View),
    Name,
    What,
    Far,
    Way,
    Engage,
    Keep,
}

fn spawn_panel(
    mut commands: Commands,
    mut panel: ResMut<NavPanel>,
    session: Res<Session>,
    icons: Res<Icons>,
) {
    panel.bookmarks.clone_from(&session.welcome.bookmarks);
    panel.made = None;
    panel.browsed = None;
    let root = commands
        .spawn((
            InGame,
            PanelRoot,
            Visibility::Hidden,
            // (So that a click on it is not one in the game.)
            Interaction::default(),
            GlobalZIndex(4),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                top: Val::Px(if crate::touch::on() { 8.0 } else { 70.0 }),
                bottom: Val::Px(crate::hud::over_buttons()),
                width: Val::Px(560.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(9.0),
                ..ui::panel(UiRect::all(Val::Px(14.0)))
            },
            ui::paper(ACCENT),
        ))
        .id();
    commands.entity(root).with_children(|panel| {
        panel
            .spawn(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|top| {
                top.spawn(ui::icon(&icons, Icon::Compass, 24.0, ACCENT));
                top.spawn(ui::label("Navigation", 21.0, 700, BRIGHT));
                top.spawn((
                    Node {
                        margin: UiRect::left(Val::Auto),
                        ..default()
                    },
                    children![(
                        Search,
                        field(t("Search a place…", "Rechercher un lieu…"), Val::Px(220.0))
                    )],
                ));
                if crate::touch::on() {
                    top.spawn(crate::hud::shut(crate::hud::Opens::Navigation));
                }
            });
        panel
            .spawn(Node {
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|tabs| {
                for view in [View::Here, View::Kept, View::Stars] {
                    tabs.spawn((
                        TabButton(view),
                        Button,
                        Node {
                            padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                            border: UiRect::bottom(Val::Px(2.0)),
                            border_radius: BorderRadius::top(Val::Px(6.0)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(Color::NONE),
                        children![(
                            Says::Tab(view),
                            Pickable::IGNORE,
                            ui::label("", 14.0, 700, BRIGHT)
                        )],
                    ));
                }
            });
        panel.spawn((
            List,
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(1.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
        ));
        // The place picked.
        panel
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(11.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: ui::corners(10.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(ui::WELL),
                BorderColor::all(ACCENT.with_alpha(0.2)),
            ))
            .with_children(|card| {
                card.spawn(Node {
                    align_items: AlignItems::Baseline,
                    column_gap: Val::Px(10.0),
                    ..default()
                })
                .with_children(|line| {
                    line.spawn((Says::Name, ui::label("", 18.0, 700, BRIGHT)));
                    line.spawn((
                        Says::Far,
                        ui::label("", 15.0, 700, ACCENT),
                        Node {
                            margin: UiRect::left(Val::Auto),
                            ..default()
                        },
                    ));
                });
                card.spawn((Says::What, ui::label("", 13.0, 500, SOFT)));
                card.spawn((Says::Way, ui::label("", 13.0, 500, BRIGHT)));
                card.spawn(Node {
                    margin: UiRect::top(Val::Px(5.0)),
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|buttons| {
                    let shape = Node {
                        height: Val::Px(38.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        column_gap: Val::Px(9.0),
                        padding: UiRect::horizontal(Val::Px(13.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: ui::corners(10.0),
                        ..default()
                    };
                    buttons.spawn((
                        Keep,
                        Button,
                        shape.clone(),
                        ui::Lights(Color::NONE, ui::FAINT),
                        BackgroundColor(Color::NONE),
                        BorderColor::all(WARM.with_alpha(0.5)),
                        children![
                            (
                                KeepStar,
                                Pickable::IGNORE,
                                ui::icon(&icons, Icon::Star, 16.0, WARM)
                            ),
                            (
                                Says::Keep,
                                Pickable::IGNORE,
                                ui::label("", 14.0, 600, BRIGHT)
                            ),
                        ],
                    ));
                    let go = ui::ON;
                    buttons.spawn((
                        Engage,
                        Button,
                        Node {
                            flex_grow: 1.0,
                            ..shape.clone()
                        },
                        ui::Lights(go, ui::LIT),
                        BackgroundColor(go),
                        BorderColor::all(ACCENT),
                        children![
                            (
                                Says::Engage,
                                Pickable::IGNORE,
                                ui::label("", 15.0, 700, BRIGHT)
                            ),
                            ui::key(t("Enter", "Entrée")),
                        ],
                    ));
                    buttons.spawn((
                        Cancel,
                        Button,
                        shape,
                        ui::Lights(Color::NONE, ui::FAINT),
                        BackgroundColor(Color::NONE),
                        BorderColor::all(SOFT.with_alpha(0.5)),
                        children![
                            ui::label(t("Stop", "Arrêter"), 15.0, 600, BRIGHT),
                            ui::key("X"),
                        ],
                    ));
                });
            });
        if crate::touch::on() {
            return;
        }
        panel.spawn(ui::label(
            t(
                "Click: pick  ·  right click: go there at once  ·  the star of a place: keep it",
                "Clic : choisir  ·  clic droit : y aller tout de suite  ·  l'étoile d'un lieu : le garder",
            ),
            12.0,
            500,
            SOFT,
        ));
    });
}

/// The panel, shown while it is open (its button and its key are with the others, in `hud.rs`).
fn show_panel(panel: Res<NavPanel>, mut roots: Query<&mut Visibility, With<PanelRoot>>) {
    for mut seen in &mut roots {
        seen.set_if_neq(ui::shown(panel.open));
    }
}

/// A system's name, as the list gives it.
fn system_name(nav: &nav::Nav, system: usize) -> String {
    if system == SOL {
        return t("Solar system", "Système solaire").to_string();
    }
    star_of(nav, system)
        .and_then(|id| nav.beacon(id))
        .map_or_else(
            || nav.system(system).name.clone(),
            |b| b.name(french()).to_string(),
        )
}

/// The beacon of a system's star.
fn star_of(nav: &nav::Nav, system: usize) -> Option<u32> {
    nav.star_beacon(system)
}

/// Where a system's star is, light years from the Sun, in the game's frame.
fn place_of(system: usize) -> DVec3 {
    match system {
        SOL => DVec3::ZERO,
        nav::PROXIMA => DVec3::from_array(nav::sky_direction(217.4290, -62.6795)) * 4.2465,
        _ => DVec3::from_array(nav::catalog_position(system)),
    }
}

/// Light years between two systems.
fn light_years(_nav: &nav::Nav, a: usize, b: usize) -> f64 {
    (place_of(a) - place_of(b)).length()
}

fn far_between(nav: &nav::Nav, a: usize, b: usize) -> String {
    distance_text(light_years(nav, a, b) * LIGHT_YEAR)
}

/// What a place is.
fn what(nav: &nav::Nav, id: u32) -> String {
    let Some(beacon) = nav.beacon(id) else {
        return String::new();
    };
    let kind = match beacon.anchor {
        Anchor::Station => t("Station", "Station").to_string(),
        Anchor::Star => crate::context::star_kind(nav.system(beacon.system).star.kind).to_string(),
        Anchor::Companion(i) => {
            let star = &nav.system(beacon.system).companions[i].star;
            crate::context::star_kind(star.kind).to_string()
        }
        Anchor::Planet(i) => {
            crate::context::kind_of(nav.system(beacon.system).planets[i].kind).to_string()
        }
        Anchor::Moon(m) => {
            let planet = nav
                .beacons_of(beacon.system)
                .into_iter()
                .find(|(_, b)| b.anchor == Anchor::Planet(nav.moons(beacon.system)[m].planet))
                .map_or("", |(_, b)| b.name(french()));
            format!("{} {planet}", t("Moon of", "Lune de"))
        }
        Anchor::Belt(_) => t("Asteroid belt", "Ceinture d'astéroïdes").to_string(),
        Anchor::Portal(_) => t("Portal", "Portail").to_string(),
        Anchor::Platform(_) => t("Logic experiments", "Expériences logiques").to_string(),
        Anchor::Sight(i) if i < mmo_protocol::sights::WONDERS => {
            t("Wonder, near the station", "Merveille, près de la station").to_string()
        }
        Anchor::Sight(i) => crate::context::sight_kind(i).to_string(),
        Anchor::Town => t("Party city", "Ville-fête").to_string(),
    };
    let kind = if nav.landable(id) {
        format!("{kind} · {}", t("can be landed on", "on peut s'y poser"))
    } else {
        kind
    };
    match crate::context::source(nav, beacon) {
        Some(source) => format!("{kind} · {source}"),
        None => kind,
    }
}

/// A system's places in the order of the list: the station, the star, each planet followed by its
/// moons from the nearest out (the crumbs left out, hundreds round Saturn: they are found by their
/// name), the belts, the portals; with how far in each one stands.
fn in_order(nav: &nav::Nav, system: usize) -> Vec<(u32, u8)> {
    let mut all: Vec<((u8, usize, usize), u32, u8)> = nav
        .beacons_of(system)
        .into_iter()
        .filter(|(_, b)| match b.anchor {
            Anchor::Moon(m) => {
                let moon = &nav.moons(system)[m];
                moon.radius > 60_000.0 || matches!(moon.en, "Phobos" | "Deimos")
            }
            _ => true,
        })
        .map(|(id, b)| {
            let (key, depth) = match b.anchor {
                Anchor::Station => ((0, 0, 0), 0),
                Anchor::Star => ((1, 0, 0), 0),
                Anchor::Companion(i) => ((1, 1 + i, 0), 0),
                Anchor::Planet(i) => ((2, i, 0), 0),
                Anchor::Platform(i) => ((2, i, 1), 1),
                Anchor::Sight(i) => {
                    let near = system == SOL && i < mmo_protocol::sights::WONDERS;
                    ((0, 1 + i, 0), u8::from(near))
                }
                Anchor::Town => ((0, 0, 0), 0),
                Anchor::Moon(m) => {
                    let moon = &nav.moons(system)[m];
                    ((2, moon.planet, 2 + (moon.distance / 1.0e6) as usize), 1)
                }
                Anchor::Belt(_) => ((3, id as usize, 0), 0),
                Anchor::Portal(_) => ((4, id as usize, 0), 0),
            };
            (key, id, depth)
        })
        .collect();
    all.sort_by_key(|(key, id, _)| (*key, *id));
    all.into_iter().map(|(_, id, depth)| (id, depth)).collect()
}

/// Who holds a system, in a line.
fn held(system: usize) -> String {
    match mmo_protocol::powers::power_of(system) {
        Some(p) => format!("{} · {}", p.name(french()), t(p.regime.0, p.regime.1)),
        None => t("Nobody's space", "Espace libre").to_string(),
    }
}

fn icon_of(anchor: Anchor) -> Icon {
    match anchor {
        Anchor::Station | Anchor::Platform(_) => Icon::Ship,
        Anchor::Star | Anchor::Companion(_) => Icon::Sun,
        Anchor::Planet(_) | Anchor::Moon(_) => Icon::Target,
        Anchor::Belt(_) => Icon::Rock,
        Anchor::Portal(_) => Icon::Compass,
        Anchor::Sight(_) | Anchor::Town => Icon::Star,
    }
}

/// A place of the list: its star, its name, what it is, and how far.
fn place_row(
    nav: &nav::Nav,
    id: u32,
    depth: u8,
    also: Option<String>,
    icons: &Icons,
) -> impl Bundle {
    let beacon = nav.beacon(id).unwrap_or(&nav.beacons[0]);
    let mut sub = what(nav, id);
    if let Some(also) = also {
        sub = format!("{sub} · {also}");
    }
    (
        Row(id),
        Button,
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(7.0),
            padding: UiRect::new(
                Val::Px(4.0 + 20.0 * depth as f32),
                Val::Px(9.0),
                Val::Px(3.0),
                Val::Px(3.0),
            ),
            border: UiRect::left(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (
                Star(id),
                Button,
                Node {
                    width: Val::Px(16.0),
                    height: Val::Px(16.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(icons.get(Icon::Star)).with_color(SOFT.with_alpha(0.3)),
            ),
            (
                Pickable::IGNORE,
                ui::icon(icons, icon_of(beacon.anchor), 14.0, SOFT.with_alpha(0.8))
            ),
            (
                RowText(id),
                Pickable::IGNORE,
                ui::label(beacon.name(french()), 14.0, 600, BRIGHT)
            ),
            (
                Pickable::IGNORE,
                ui::label(sub, 11.5, 500, SOFT.with_alpha(0.75))
            ),
            (
                RowFar(id),
                Pickable::IGNORE,
                ui::label("", 13.0, 500, SOFT),
                Node {
                    margin: UiRect::left(Val::Auto),
                    flex_shrink: 0.0,
                    ..default()
                },
            ),
        ],
    )
}

/// A system of the list of the stars: its star's colour, its name, its planets, how far, and the
/// way there.
fn system_row(nav: &nav::Nav, system: usize, here: usize) -> impl Bundle {
    let [r, g, b] = nav.system(system).star.color;
    let most = r.max(g).max(b).max(1e-3);
    let planets = nav.system(system).planets.len();
    let gate = PORTALS
        .iter()
        .any(|p| p.system == here && PORTALS[p.twin].system == system);
    let kind = nav.system(system).star.kind;
    let sub = match planets {
        _ if kind != mmo_protocol::StarKind::Shining => crate::context::star_kind(kind).to_string(),
        0 => t("no planet", "aucune planète").to_string(),
        1 => t("1 planet", "1 planète").to_string(),
        n => format!("{n} {}", t("planets", "planètes")),
    };
    let way = if system == here {
        t("here", "ici")
    } else if gate {
        t("by the portal", "par le portail")
    } else {
        t("leap", "saut")
    };
    let far = if system == here {
        String::new()
    } else {
        far_between(nav, here, system)
    };
    (
        SystemRow(system),
        Button,
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(9.0),
            padding: UiRect::new(Val::Px(8.0), Val::Px(9.0), Val::Px(4.0), Val::Px(4.0)),
            border: UiRect::left(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: Val::Px(11.0),
                    height: Val::Px(11.0),
                    border_radius: BorderRadius::MAX,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::linear_rgb(r / most, g / most, b / most)),
                BoxShadow::new(
                    Color::linear_rgba(r / most, g / most, b / most, 0.7),
                    Val::ZERO,
                    Val::ZERO,
                    Val::Px(1.0),
                    Val::Px(5.0),
                ),
            ),
            (
                Pickable::IGNORE,
                ui::label(system_name(nav, system), 14.0, 600, BRIGHT)
            ),
            (
                Pickable::IGNORE,
                ui::label(format!("{sub} · {way}"), 11.5, 500, SOFT.with_alpha(0.75))
            ),
            (
                Pickable::IGNORE,
                ui::label(far, 13.0, 500, SOFT),
                Node {
                    margin: UiRect::left(Val::Auto),
                    flex_shrink: 0.0,
                    ..default()
                },
            ),
            (Pickable::IGNORE, ui::label("›", 16.0, 700, ACCENT)),
        ],
    )
}

fn heading(text: impl Into<String>) -> impl Bundle {
    (
        ui::kicker(text, ACCENT),
        Node {
            margin: UiRect::new(Val::Px(4.0), Val::ZERO, Val::Px(6.0), Val::Px(3.0)),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

fn note(text: impl Into<String>) -> impl Bundle {
    (
        ui::label(text, 13.0, 500, SOFT),
        Node {
            margin: UiRect::all(Val::Px(6.0)),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// The rows, made again when the tab, the system looked into, the search, the system one is in or
/// the bookmarks change.
#[allow(clippy::too_many_arguments)]
fn fill(
    mut commands: Commands,
    cosmos: Res<Cosmos>,
    icons: Res<Icons>,
    mut panel: ResMut<NavPanel>,
    search: Query<&Field, With<Search>>,
    mut lists: Query<(Entity, &mut ScrollPosition), With<List>>,
) {
    if !panel.open {
        return;
    }
    let Ok((list, mut scrolled)) = lists.single_mut() else {
        return;
    };
    let nav = &cosmos.nav;
    let here = cosmos.shown;
    let searched = search
        .single()
        .map(|f| f.text.trim().to_string())
        .unwrap_or_default();
    let wanted = Made {
        view: panel.view,
        browsed: panel.browsed,
        search: searched.clone(),
        here,
        kept: if panel.view == View::Kept {
            panel.bookmarks.clone()
        } else {
            Vec::new()
        },
    };
    if panel.made.as_ref() == Some(&wanted) {
        return;
    }
    // (A bookmark taken out keeps the list where it was.)
    let same_place = panel.made.as_ref().is_some_and(|m| {
        m.view == wanted.view && m.browsed == wanted.browsed && m.search == wanted.search
    });
    if !same_place {
        *scrolled = ScrollPosition::default();
    }
    panel.made = Some(wanted);
    commands.entity(list).despawn_related::<Children>();
    let view = panel.view;
    let browsed = panel.browsed;
    let kept = panel.bookmarks.clone();
    commands.entity(list).with_children(|rows| {
        if !searched.is_empty() {
            let mut systems: Vec<usize> = (0..nav.systems.len())
                .filter(|s| matches(&system_name(nav, *s), &searched))
                .collect();
            // Any other star of the sky that has a name.
            systems.extend(
                mmo_protocol::reach::names()
                    .iter()
                    .filter(|(_, name)| matches(name, &searched))
                    .filter_map(|(id, _)| mmo_protocol::reach::system_of_star(*id))
                    .filter(|s| *s >= mmo_protocol::reach::FAR),
            );
            systems
                .sort_by(|a, b| light_years(nav, here, *a).total_cmp(&light_years(nav, here, *b)));
            let places: Vec<u32> = (0u32..)
                .zip(nav.beacons.iter())
                .filter(|(_, b)| matches(b.name(french()), &searched))
                .map(|(id, _)| id)
                .take(FOUND)
                .collect();
            if systems.is_empty() && places.is_empty() {
                rows.spawn(note(t("Nothing by that name", "Rien de ce nom")));
            }
            if !systems.is_empty() {
                rows.spawn(heading(t("STARS", "ÉTOILES")));
                for system in systems.into_iter().take(FOUND) {
                    rows.spawn(system_row(nav, system, here));
                }
            }
            if !places.is_empty() {
                rows.spawn(heading(t("PLACES", "LIEUX")));
                for id in places {
                    let system = nav.beacon(id).map_or(here, |b| b.system);
                    let also = (system != here).then(|| system_name(nav, system));
                    rows.spawn(place_row(nav, id, 0, also, &icons));
                }
            }
            return;
        }
        match (view, browsed) {
            (View::Here, _) => {
                rows.spawn(heading(system_name(nav, here).to_uppercase()));
                rows.spawn(note(held(here)));
                for (id, depth) in in_order(nav, here) {
                    rows.spawn(place_row(nav, id, depth, None, &icons));
                }
            }
            (View::Kept, _) => {
                if kept.is_empty() {
                    rows.spawn(note(t(
                        "None yet: the star beside a place keeps it here",
                        "Aucun pour l'instant : l'étoile à côté d'un lieu le garde ici",
                    )));
                }
                for id in kept {
                    let system = nav.beacon(id).map_or(here, |b| b.system);
                    let also = (system != here).then(|| system_name(nav, system));
                    rows.spawn(place_row(nav, id, 0, also, &icons));
                }
            }
            (View::Stars, Some(system)) => {
                rows.spawn((
                    Back,
                    Button,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                        flex_shrink: 0.0,
                        align_self: AlignSelf::Start,
                        border_radius: BorderRadius::all(Val::Px(5.0)),
                        ..default()
                    },
                    ui::Lights(Color::NONE, ui::FAINT),
                    BackgroundColor(Color::NONE),
                    children![(
                        Pickable::IGNORE,
                        ui::label(
                            t("‹ All the stars", "‹ Toutes les étoiles"),
                            13.0,
                            600,
                            ACCENT
                        )
                    )],
                ));
                let far = if system == here {
                    t("here", "ici").to_string()
                } else {
                    far_between(nav, here, system)
                };
                rows.spawn(heading(format!(
                    "{} · {far}",
                    system_name(nav, system).to_uppercase()
                )));
                rows.spawn(note(held(system)));
                for (id, depth) in in_order(nav, system) {
                    rows.spawn(place_row(nav, id, depth, None, &icons));
                }
            }
            (View::Stars, None) => {
                let mut systems: Vec<usize> = (0..nav.systems.len()).collect();
                systems.sort_by(|a, b| {
                    light_years(nav, here, *a).total_cmp(&light_years(nav, here, *b))
                });
                // The rare things first: they are far, and few.
                let (rare, systems): (Vec<usize>, Vec<usize>) =
                    systems.into_iter().partition(|s| *s >= nav::first_exotic());
                rows.spawn(heading(t(
                    "PULSARS, BLACK HOLES AND OTHER RARE THINGS",
                    "PULSARS, TROUS NOIRS ET AUTRES ASTRES RARES",
                )));
                for system in rare {
                    rows.spawn(system_row(nav, system, here));
                }
                rows.spawn(note(if crate::touch::on() {
                    t(
                        "Any other star: tap it in the sky, or search for its name",
                        "Toute autre étoile : touchez-la dans le ciel, ou cherchez son nom",
                    )
                } else {
                    t(
                        "Any other star: right click on it in the sky, or search for its name",
                        "Toute autre étoile : clic droit dessus dans le ciel, ou cherchez son nom",
                    )
                }));
                rows.spawn(heading(format!(
                    "{} {}",
                    systems.len(),
                    t(
                        "NEAR STARS, NEAREST FIRST",
                        "ÉTOILES VOISINES, LES PLUS PROCHES D'ABORD"
                    )
                )));
                for system in systems {
                    rows.spawn(system_row(nav, system, here));
                }
            }
        }
    });
}

/// A click on a place's star keeps it among the bookmarks, another takes it out; so does the
/// card's button for the place picked.
fn bookmark(
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    mut panel: ResMut<NavPanel>,
    mut autopilot: ResMut<Autopilot>,
    stars: Query<(&Interaction, &Star), Changed<Interaction>>,
    keep: Query<&Interaction, (Changed<Interaction>, With<Keep>)>,
) {
    let mut asked: Vec<u32> = stars
        .iter()
        .filter(|(i, _)| **i == Interaction::Pressed)
        .map(|(_, s)| s.0)
        .collect();
    if keep.iter().any(|i| *i == Interaction::Pressed)
        && let Some(picked) = panel.picked
    {
        asked.push(picked);
    }
    for id in asked {
        let kept = !panel.bookmarks.contains(&id);
        if !kept {
            panel.bookmarks.retain(|b| *b != id);
        } else if panel.bookmarks.len() < BOOKMARKS {
            panel.bookmarks.push(id);
        } else {
            let full = t("Forty bookmarks at most", "Quarante favoris au plus");
            autopilot.notice = Some((full.into(), time.elapsed_secs_f64() + 3.0));
            continue;
        }
        if let Some(connection) = &connection {
            connection.send(ClientMessage::Bookmark { beacon: id, kept });
        }
    }
}

/// The tabs; a row picks its place, a system looks into it, a right click goes there; the buttons
/// (or Enter, or X) start the autopilot and stop it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn pick(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    helm: Option<ResMut<Helm>>,
    passage: Res<Passage>,
    mut panel: ResMut<NavPanel>,
    mut autopilot: ResMut<Autopilot>,
    (tabs, back): (
        Query<(&Interaction, &TabButton), Changed<Interaction>>,
        Query<&Interaction, (Changed<Interaction>, With<Back>)>,
    ),
    rows: Query<(Ref<Interaction>, &Row)>,
    systems: Query<(Ref<Interaction>, &SystemRow)>,
    engage: Query<&Interaction, (Changed<Interaction>, With<Engage>)>,
    cancel: Query<&Interaction, (Changed<Interaction>, With<Cancel>)>,
    ships: Query<(&Ship, &Transform), With<Helmed>>,
    players: Query<&Footing, With<Player>>,
) {
    if !panel.open {
        return;
    }
    let now = time.elapsed_secs_f64();
    for (interaction, tab) in &tabs {
        if *interaction == Interaction::Pressed {
            panel.view = tab.0;
            panel.browsed = None;
        }
    }
    if back.iter().any(|i| *i == Interaction::Pressed) {
        panel.browsed = None;
    }
    let right = buttons.just_pressed(MouseButton::Right);
    let mut go =
        engage.iter().any(|i| *i == Interaction::Pressed) || keys.just_pressed(KeyCode::Enter);
    for (interaction, row) in &rows {
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            panel.picked = Some(row.0);
        }
        if right && *interaction != Interaction::None {
            panel.picked = Some(row.0);
            autopilot.base = None;
            autopilot.spot = None;
            go = true;
        }
    }
    for (interaction, system) in &systems {
        let star = star_of(&cosmos.nav, system.0);
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            panel.picked = star;
            panel.view = View::Stars;
            panel.browsed = Some(system.0);
        }
        if right && *interaction != Interaction::None && star.is_some() {
            panel.picked = star;
            autopilot.base = None;
            autopilot.spot = None;
            go = true;
        }
    }
    let Some(mut helm) = helm else {
        return;
    };
    if cancel.iter().any(|i| *i == Interaction::Pressed) {
        helm.stop = true;
    }
    if !go {
        return;
    }
    let Some(to) = panel.picked else {
        let pick = t(
            "Pick a place in the list",
            "Choisissez un lieu dans la liste",
        );
        autopilot.notice = Some((pick.into(), now + 3.0));
        return;
    };
    let flown = ships.single().ok().filter(|_| helm.ship.is_some());
    if helm.ship.is_some() && flown.is_none() {
        return;
    }
    let from = players.single().map_or(Frame::Station, |f| f.frame);
    if set_off(&mut autopilot, &cosmos, &passage, to, flown, from, now) {
        // Off: the view is the player's again.
        panel.open = false;
    }
}

/// The way to a place, in words.
fn way(nav: &nav::Nav, legs: &[Leg], aboard: bool, from: usize) -> String {
    let name = |id: u32| nav.beacon(id).map_or("", |b| b.name(french()));
    let mut words: Vec<String> = Vec::new();
    if !aboard {
        words.push(t("to your ship", "jusqu'à votre vaisseau").to_string());
    }
    for leg in legs {
        words.push(match *leg {
            Leg::Warp(id) => format!("{} {}", t("ultra-boost to", "ultra-boost vers"), name(id)),
            Leg::Jump(_) => t("through the portal", "passage du portail").to_string(),
            Leg::Leap(id) => {
                let to = nav.beacon(id).map_or(from, |b| b.system);
                format!(
                    "{} {} ({})",
                    t("leap to", "saut vers"),
                    name(id),
                    far_between(nav, from, to)
                )
            }
            Leg::Land(_) => t("landing", "atterrissage").to_string(),
            Leg::Climb(_) => t("take off", "décollage").to_string(),
        });
    }
    if words.is_empty() {
        return t("You are there", "Vous y êtes").to_string();
    }
    let mut text = words.join("  ›  ");
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// The rows lit (the place picked, the one the ship is at), how far each is, and the card of the
/// place picked.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn refresh(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    helm: Option<Res<Helm>>,
    mut panel: ResMut<NavPanel>,
    ships: Query<&Ship, With<Helmed>>,
    players: Query<&Footing, With<Player>>,
    mut stars: Query<(&Star, &Interaction, &mut ImageNode), Without<KeepStar>>,
    mut keep_star: Query<&mut ImageNode, With<KeepStar>>,
    mut rows: Query<
        (&Row, &Interaction, &mut BackgroundColor, &mut BorderColor),
        (Without<SystemRow>, Without<TabButton>),
    >,
    mut systems: Query<
        (&Interaction, &mut BackgroundColor),
        (With<SystemRow>, Without<Row>, Without<TabButton>),
    >,
    mut tabs: Query<
        (
            &TabButton,
            &Interaction,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        (Without<Row>, Without<SystemRow>),
    >,
    mut names: Query<(&RowText, &mut TextColor)>,
    mut fars: Query<(&RowFar, &mut Text), Without<Says>>,
    mut says: Query<(&Says, &mut Text), Without<RowFar>>,
) {
    if !panel.open {
        panel.since_refresh = 1.0;
        return;
    }
    let nav = &cosmos.nav;
    let here_system = cosmos.shown;
    for (row, interaction, mut background, mut border) in &mut rows {
        let picked = panel.picked == Some(row.0);
        background.set_if_neq(BackgroundColor(if picked {
            ACCENT.with_alpha(0.24)
        } else if *interaction == Interaction::Hovered {
            ui::FAINT
        } else {
            Color::NONE
        }));
        border.set_if_neq(BorderColor::all(if picked { ACCENT } else { Color::NONE }));
    }
    for (interaction, mut background) in &mut systems {
        background.set_if_neq(BackgroundColor(if *interaction == Interaction::None {
            Color::NONE
        } else {
            ui::FAINT
        }));
    }
    for (tab, interaction, mut background, mut border) in &mut tabs {
        let on = tab.0 == panel.view;
        background.set_if_neq(BackgroundColor(if on {
            ACCENT.with_alpha(0.18)
        } else if *interaction != Interaction::None {
            ui::FAINT
        } else {
            Color::NONE
        }));
        border.set_if_neq(BorderColor::all(if on { ACCENT } else { Color::NONE }));
    }
    for (star, interaction, mut face) in &mut stars {
        let color = match (panel.bookmarks.contains(&star.0), *interaction) {
            (true, _) => WARM,
            (false, Interaction::None) => SOFT.with_alpha(0.28),
            (false, _) => WARM.with_alpha(0.6),
        };
        if face.color != color {
            face.color = color;
        }
    }
    let picked_kept = panel.picked.is_some_and(|p| panel.bookmarks.contains(&p));
    for mut face in &mut keep_star {
        let color = if picked_kept {
            WARM
        } else {
            SOFT.with_alpha(0.4)
        };
        if face.color != color {
            face.color = color;
        }
    }
    panel.since_refresh += time.delta_secs();
    if panel.since_refresh < 0.1 {
        return;
    }
    panel.since_refresh = 0.0;
    let ship = ships.single().ok();
    let universe = session.universe_time(&time);
    let afoot = players.single().map_or(Frame::Station, |f| f.frame);
    let flying = ship.map_or(afoot, |s| s.frame);
    // (On a world's ground, one is at its beacon's place.)
    let frame = match flying {
        Frame::Ground { body, .. } => Frame::Beacon(body),
        frame => frame,
    };
    let warping = ship.is_some_and(|s| s.warp.is_some());
    let at_it = |id: u32| !warping && nav.beacon(id).is_some_and(|b| b.frame(id) == frame);
    for (row, mut color) in &mut names {
        color.set_if_neq(TextColor(if at_it(row.0) { GO } else { BRIGHT }));
    }
    // Where the view is (in ultra-boost too).
    let here = origin.0;
    let far = |id: u32| {
        let Some(beacon) = nav.beacon(id) else {
            return String::new();
        };
        if at_it(id) {
            t("here", "ici").to_string()
        } else if beacon.system == here_system {
            let there = DVec3::from_array(nav.beacon_world(id, universe));
            distance_text((there - here).length())
        } else {
            far_between(nav, here_system, beacon.system)
        }
    };
    for (row, mut text) in &mut fars {
        ui::set_text(&mut text, far(row.0));
    }
    let aboard = helm.as_ref().is_some_and(|h| h.ship.is_some());
    let picked = panel.picked.filter(|p| nav.beacon(*p).is_some());
    for (said, mut text) in &mut says {
        let words = match (*said, picked) {
            (Says::Tab(View::Here), _) => system_name(nav, here_system),
            (Says::Tab(View::Kept), _) => {
                format!("{} ({})", t("Bookmarks", "Favoris"), panel.bookmarks.len())
            }
            (Says::Tab(View::Stars), _) => {
                format!("{} ({})", t("Stars", "Étoiles"), nav.systems.len())
            }
            (Says::Name, None) => t("No place picked", "Aucun lieu choisi").to_string(),
            (Says::What, None) | (Says::Far, None) => String::new(),
            (Says::Way, None) if crate::touch::on() => {
                t("Pick one in the list", "Choisissez-en un dans la liste").to_string()
            }
            (Says::Way, None) => t(
                "Pick one in the list, or right click on it to go there at once",
                "Choisissez-en un dans la liste, ou clic droit dessus pour y aller tout de suite",
            )
            .to_string(),
            (Says::Name, Some(id)) => nav
                .beacon(id)
                .map_or(String::new(), |b| b.name(french()).to_string()),
            (Says::What, Some(id)) => {
                let system = nav.beacon(id).map_or(here_system, |b| b.system);
                if system == here_system {
                    what(nav, id)
                } else {
                    format!("{} · {}", what(nav, id), system_name(nav, system))
                }
            }
            (Says::Far, Some(id)) => far(id),
            (Says::Way, Some(id)) => {
                let legs = nav.route_down(flying, id);
                way(nav, &legs, aboard, here_system)
            }
            (Says::Engage, None) => t("Pick a place", "Choisissez un lieu").to_string(),
            (Says::Engage, Some(_)) => t("Autopilot", "Pilote automatique").to_string(),
            (Says::Keep, _) => {
                if picked_kept {
                    t("Kept", "Gardé").to_string()
                } else {
                    t("Keep", "Garder").to_string()
                }
            }
        };
        ui::set_text(&mut text, words);
    }
}

/// The wheel goes through the rows that do not fit.
fn scroll(
    panel: Res<NavPanel>,
    wheel: Res<AccumulatedMouseScroll>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode), With<List>>,
) {
    if !panel.open || wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut lists {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 38.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_lists_each_planet_with_its_moons_beneath_it() {
        let nav = nav::Nav::new();
        let order = in_order(&nav, SOL);
        let name = |id: u32| nav.beacons[id as usize].en;
        assert_eq!(name(order[0].0), "Everlasting Encounter");
        let earth = order
            .iter()
            .position(|(id, _)| name(*id) == "Earth")
            .unwrap();
        assert_eq!(name(order[earth + 1].0), "Moon");
        assert_eq!(order[earth + 1].1, 1);
        // Every place of the system once, but the crumbs.
        assert!((60..120).contains(&order.len()), "{}", order.len());
        assert!(order.iter().any(|(id, _)| name(*id) == "Charon"));
    }

    #[test]
    fn the_way_to_a_far_star_is_told_leg_by_leg() {
        let nav = nav::Nav::new();
        let far = (0u32..)
            .zip(nav.beacons.iter())
            .find(|(_, b)| b.system > nav::PROXIMA && matches!(b.anchor, Anchor::Planet(_)))
            .map(|(id, _)| id)
            .unwrap();
        let legs = nav.route_down(Frame::Station, far);
        let words = way(&nav, &legs, true, SOL);
        assert!(words.contains('›'), "{words}");
        assert!(legs.iter().any(|l| matches!(l, Leg::Leap(_))));
        assert!(light_years(&nav, SOL, nav.beacons[far as usize].system) > 4.0);
    }
}
