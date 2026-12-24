//! What is drawn over the view, on foot as in flight: who and where the player is, what they
//! follow and its marker, the messages that pass, the two great buttons (the journal, the
//! navigation), the journal's panel and the card of the keys. (What a pilot reads is in
//! `cockpit.rs`, the list of places in `travel.rs`.)

use std::collections::VecDeque;

use bevy::prelude::*;
use mmo_protocol::nav::{Frame, Way};
use mmo_protocol::rules;

use crate::graphics::{Graphics, Param};
use crate::journal::{CONTACT, FIRST_ORE, Journal, NIGHT, OWN_SHIP, Quest, REACH_SHIP, WONDERS};
use crate::lang::{french, t};
use crate::player::Footing;
use crate::player::Player;
use crate::settings::Settings;
use crate::ship::{Helm, Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, distance_text};
use crate::station::{Deck, Station};
use crate::trail::Trail;
use crate::travel::{Autopilot, NavPanel};
use crate::ui::{
    self, ACCENT, BRIGHT, GO, Gauge, Icon, Icons, Lights, SOFT, WARM, floating, icon, key, kicker,
    label, panel, paper, set_text, shown,
};
use crate::{InGame, Screen, Session};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toasts>()
            .init_resource::<Help>()
            .add_systems(
                OnEnter(Screen::Playing),
                (
                    spawn_plate,
                    spawn_toast,
                    spawn_buttons,
                    spawn_journal,
                    spawn_marker,
                ),
            )
            .add_systems(
                Update,
                (
                    frame_rate,
                    plate,
                    news.run_if(crate::loading::loaded),
                    toast,
                    room_title.run_if(crate::loading::loaded),
                    open_panels,
                    name_on_hover,
                    fill_journal,
                    click_cards,
                    scroll_cards,
                    cards,
                    follow_card,
                    help_card,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                marker
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// A place of the screen, off the flow of everything else.
fn at(left: Val, right: Val, top: Val, bottom: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left,
        right,
        top,
        bottom,
        ..default()
    }
}

fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(gap),
        ..default()
    }
}

fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        ..default()
    }
}

// ---- Who and where ----

#[derive(Component)]
struct PlateIcon;
#[derive(Component)]
struct PlatePlace;
/// The frame rate, shown and hidden with F3.
#[derive(Component)]
struct FrameRate;

fn spawn_plate(mut commands: Commands, session: Res<Session>, icons: Res<Icons>) {
    commands
        .spawn((
            InGame,
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                padding: UiRect::new(Val::Px(7.0), Val::Px(14.0), Val::Px(5.0), Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: ui::corners(10.0),
                ..at(Val::Px(12.0), Val::Auto, Val::Px(12.0), Val::Auto)
            },
            ui::veil(ACCENT),
        ))
        .with_children(|plate| {
            plate.spawn((PlateIcon, icon(&icons, Icon::Person, 20.0, ACCENT)));
            plate.spawn((
                column(0.0),
                children![
                    label(session.name.clone(), 14.0, 700, BRIGHT),
                    (PlatePlace, label("", 11.0, 500, SOFT)),
                ],
            ));
        });
    commands.spawn((
        InGame,
        FrameRate,
        Visibility::Hidden,
        at(Val::Px(18.0), Val::Auto, Val::Px(84.0), Val::Auto),
        floating("", 13.0, 500, SOFT),
    ));
}

/// Frames counted over half a second, and the slowest of them.
fn frame_rate(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut graphics: ResMut<Graphics>,
    mut rates: Query<(&mut Visibility, &mut Text), With<FrameRate>>,
    mut window: Local<(f32, u32, f32)>,
) {
    let Ok((mut seen, mut text)) = rates.single_mut() else {
        return;
    };
    if keys.just_pressed(KeyCode::F3) {
        let on = graphics.get(Param::Rate);
        graphics.set(Param::Rate, 1 - on);
    }
    seen.set_if_neq(shown(graphics.get(Param::Rate) == 1));
    let (elapsed, frames, slowest) = &mut *window;
    let dt = time.delta_secs();
    *elapsed += dt;
    *frames += 1;
    *slowest = slowest.max(dt);
    if *elapsed >= 0.5 {
        text.0 = format!(
            "{:.0} {}  ·  {} {:.0} ms",
            *frames as f32 / *elapsed,
            t("frames/s", "images/s"),
            t("slowest", "la plus lente"),
            *slowest * 1000.0
        );
        *window = (0.0, 0, 0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn plate(
    deck: Res<Deck>,
    cosmos: Res<Cosmos>,
    icons: Res<Icons>,
    players: Query<(&Transform, &Footing), With<Player>>,
    flown: Query<&Ship, With<Helmed>>,
    mut places: Query<&mut Text, With<PlatePlace>>,
    mut faces: Query<&mut ImageNode, With<PlateIcon>>,
    mut piloting: Local<Option<bool>>,
) {
    let (Ok(mut place), Ok(mut face)) = (places.single_mut(), faces.single_mut()) else {
        return;
    };
    let station = t("Eternal Encounter", "Éternelle Rencontre");
    let ship = flown.single().ok();
    match ship {
        Some(ship) if ship.warp.is_some() => {
            let way = ship.warp.map(|w| w.way).unwrap_or_default();
            let doing = match way {
                Way::Boost => "Ultra-boost",
                Way::Land { .. } => t("Landing", "Atterrissage"),
                Way::Climb { .. } => t("Take-off", "Décollage"),
            };
            set_text(&mut place, doing);
        }
        Some(ship) => set_text(
            &mut place,
            match ship.frame {
                Frame::Station => station,
                Frame::Beacon(id) | Frame::Ground { body: id, .. } => {
                    cosmos.nav.beacon(id).map_or("", |b| b.name(french()))
                }
                Frame::Open { .. } => t("Deep space", "Espace profond"),
            },
        ),
        None => {
            if let Ok((_, footing)) = players.single()
                && let Frame::Ground { body, .. } | Frame::Beacon(body) = footing.frame
            {
                let name = cosmos.nav.beacon(body).map_or("", |b| b.name(french()));
                set_text(&mut place, name);
            } else if let Ok((player, _)) = players.single()
                && let Some((room, _)) = crate::station::room_here(&deck, player.translation)
            {
                set_text(&mut place, room);
            }
        }
    }
    if *piloting != Some(ship.is_some()) || face.is_added() {
        *piloting = Some(ship.is_some());
        face.image = icons.get(if ship.is_some() {
            Icon::Ship
        } else {
            Icon::Person
        });
    }
}

// ---- Messages that pass ----

/// Something said to the player for a moment, at the top of the screen.
pub struct Toast {
    pub icon: Icon,
    pub kicker: &'static str,
    pub title: String,
    pub color: Color,
}

#[derive(Resource, Default)]
pub struct Toasts {
    waiting: VecDeque<Toast>,
    since: Option<f64>,
}

impl Toasts {
    pub fn say(&mut self, toast: Toast) {
        self.waiting.push_back(toast);
    }
}

const TOAST_IN: f64 = 0.25;
const TOAST_HOLD: f64 = 2.9;
const TOAST_OUT: f64 = 0.7;

#[derive(Component)]
struct ToastRoot;
#[derive(Component)]
struct ToastPanel;
#[derive(Component)]
struct ToastIcon;
#[derive(Component)]
struct ToastKicker;
#[derive(Component)]
struct ToastTitle;
#[derive(Component)]
struct RoomTitle;
#[derive(Component)]
struct RoomLine;

/// All the width, its contents in the middle.
fn across(top: Val, bottom: Val) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        ..at(Val::Px(0.0), Val::Px(0.0), top, bottom)
    }
}

fn spawn_toast(mut commands: Commands, mut toasts: ResMut<Toasts>, icons: Res<Icons>) {
    *toasts = Toasts::default();
    commands.spawn((
        InGame,
        ToastRoot,
        Pickable::IGNORE,
        across(
            Val::Percent(if crate::touch::on() { 28.0 } else { 19.0 }),
            Val::Auto,
        ),
        children![(
            ToastPanel,
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(14.0),
                ..panel(UiRect::axes(Val::Px(22.0), Val::Px(11.0)))
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
            children![
                (ToastIcon, icon(&icons, Icon::Target, 30.0, Color::NONE)),
                (
                    column(1.0),
                    children![
                        (ToastKicker, kicker("", Color::NONE)),
                        (ToastTitle, label("", 21.0, 600, Color::NONE)),
                    ],
                ),
            ],
        )],
    ));
    commands.spawn((
        InGame,
        Pickable::IGNORE,
        across(Val::Percent(11.0), Val::Auto),
        children![
            (
                RoomTitle,
                floating("", 25.0, 500, Color::NONE),
                bevy::text::LetterSpacing::Px(3.0),
            ),
            (
                RoomLine,
                Node {
                    width: Val::Px(0.0),
                    height: Val::Px(2.0),
                    margin: UiRect::top(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ),
        ],
    ));
}

/// What happens that deserves a message.
fn news(
    journal: Option<Res<Journal>>,
    mut autopilot: ResMut<Autopilot>,
    mut toasts: ResMut<Toasts>,
    mut told: Local<(Option<f64>, Option<f64>)>,
) {
    if let Some(journal) = journal {
        let done = journal.done_at.map(|(at, _)| at);
        if done != told.1
            && let Some((_, title)) = journal.done_at
        {
            toasts.say(Toast {
                icon: Icon::Check,
                kicker: t("QUEST DONE", "QUÊTE ACCOMPLIE"),
                title: title.to_string(),
                color: GO,
            });
        }
        if journal.added_at != told.0
            && journal.added_at.is_some()
            && let Some(quest) = journal.active()
        {
            toasts.say(Toast {
                icon: face_of(quest.id),
                kicker: t("NEW QUEST", "NOUVELLE QUÊTE"),
                title: quest.title.to_string(),
                color: ACCENT,
            });
        }
        *told = (journal.added_at, done);
    }
    if autopilot.notice.is_some()
        && let Some((said, _)) = autopilot.notice.take()
    {
        toasts.say(Toast {
            icon: Icon::Compass,
            kicker: "NAVIGATION",
            title: said,
            color: ACCENT,
        });
    }
}

#[allow(clippy::type_complexity)]
fn toast(
    time: Res<Time>,
    icons: Res<Icons>,
    mut toasts: ResMut<Toasts>,
    mut panels: Query<(&mut BackgroundColor, &mut BorderColor, &mut UiTransform), With<ToastPanel>>,
    mut faces: Query<&mut ImageNode, With<ToastIcon>>,
    mut texts: Query<(&mut Text, &mut TextColor, Has<ToastTitle>), ToastWords>,
) {
    let now = time.elapsed_secs_f64();
    let length = TOAST_IN + TOAST_HOLD + TOAST_OUT;
    if toasts.since.is_some_and(|s| now - s > length) {
        toasts.waiting.pop_front();
        toasts.since = None;
    }
    if toasts.since.is_none() && !toasts.waiting.is_empty() {
        toasts.since = Some(now);
    }
    let (Ok((mut background, mut border, mut place)), Ok(mut face)) =
        (panels.single_mut(), faces.single_mut())
    else {
        return;
    };
    let since = toasts.since.map_or(length, |s| now - s);
    let come = (since / TOAST_IN).min(1.0) as f32;
    let gone = ((since - TOAST_IN - TOAST_HOLD) / TOAST_OUT).clamp(0.0, 1.0) as f32;
    let alpha = come * (1.0 - gone);
    background.set_if_neq(BackgroundColor(Color::srgba(
        0.01,
        0.035,
        0.06,
        0.86 * alpha,
    )));
    place.translation = Val2::px(0.0, (1.0 - come) * -18.0);
    let Some(toast) = toasts.waiting.front() else {
        border.set_if_neq(BorderColor::all(Color::NONE));
        face.color = Color::NONE;
        for (_, mut color, _) in &mut texts {
            color.set_if_neq(TextColor(Color::NONE));
        }
        return;
    };
    border.set_if_neq(BorderColor::all(toast.color.with_alpha(0.6 * alpha)));
    face.image = icons.get(toast.icon);
    face.color = toast.color.with_alpha(alpha);
    for (mut text, mut color, title) in &mut texts {
        if title {
            set_text(&mut text, &toast.title);
            color.0 = BRIGHT.with_alpha(alpha);
        } else {
            set_text(&mut text, toast.kicker);
            color.0 = toast.color.with_alpha(alpha);
        }
    }
}

type ToastWords = Or<(With<ToastTitle>, With<ToastKicker>)>;

/// The name of a room as one comes into it, for a moment.
#[allow(clippy::too_many_arguments)]
fn room_title(
    time: Res<Time>,
    deck: Res<Deck>,
    toasts: Res<Toasts>,
    autopilot: Res<Autopilot>,
    players: Query<(&Transform, &Footing), With<Player>>,
    flown: Query<(), With<Helmed>>,
    mut titles: Query<(&mut Text, &mut TextColor, &mut TextShadow), With<RoomTitle>>,
    mut lines: Query<(&mut Node, &mut BackgroundColor), With<RoomLine>>,
    mut last: Local<(&'static str, f64)>,
) {
    let (Ok((player, footing)), Ok((mut text, mut color, mut shadow)), Ok((mut line, mut lit))) =
        (players.single(), titles.single_mut(), lines.single_mut())
    else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if flown.is_empty()
        && footing.frame == Frame::Station
        && let Some((room, titled)) = crate::station::room_here(&deck, player.translation)
        && room != last.0
    {
        // (A corridor is only a way from one room to another.)
        *last = (room, if titled { now } else { f64::NEG_INFINITY });
        if titled {
            set_text(&mut text, room);
        }
    }
    let since = now - last.1;
    // (Nor over the panel of the trip.)
    let alpha = if flown.is_empty() && toasts.since.is_none() && !autopilot.on_foot() {
        ((since / 0.4).min(1.0) * (1.0 - (since - 2.2) / 0.9).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    };
    color.set_if_neq(TextColor(BRIGHT.with_alpha(alpha)));
    shadow.color = Color::srgba(0.0, 0.0, 0.0, 0.8 * alpha);
    let width = Val::Px(180.0 * (since / 0.5).clamp(0.0, 1.0) as f32);
    if line.width != width {
        line.width = width;
    }
    lit.set_if_neq(BackgroundColor(ACCENT.with_alpha(0.9 * alpha)));
}

// ---- The buttons ----

#[derive(Component, Clone, Copy, PartialEq)]
pub enum Opens {
    Journal,
    Navigation,
    Help,
    Settings,
    Menu,
}

/// How high the panels stand over the buttons.
pub fn over_buttons() -> f32 {
    if crate::touch::on() { 12.0 } else { 104.0 }
}

const BUTTON: Color = crate::ui::QUIET;
const BUTTON_LIT: Color = crate::ui::LIT;

fn spawn_buttons(mut commands: Commands, icons: Res<Icons>) {
    if crate::touch::on() {
        // Out of the thumbs' way: all at the top, the rest behind the last.
        commands
            .spawn((
                InGame,
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    ..at(Val::Auto, Val::Px(12.0), Val::Px(10.0), Val::Auto)
                },
            ))
            .with_children(|side| {
                for (opens, face, name) in [
                    (Opens::Navigation, Icon::Compass, "Navigation"),
                    (Opens::Journal, Icon::Journal, "Journal"),
                    (Opens::Menu, Icon::Power, "Menu"),
                ] {
                    side.spawn(great_button(&icons, opens, face, name, "", 46.0));
                }
            });
        spawn_help(&mut commands, &icons);
        return;
    }
    let mut buttons = commands.spawn((
        InGame,
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: Val::Px(6.0),
            ..at(Val::Auto, Val::Px(12.0), Val::Auto, Val::Px(12.0))
        },
    ));
    buttons.with_children(|side| {
        for (opens, face, name, cap) in [
            (Opens::Navigation, Icon::Compass, "Navigation", "Tab"),
            (Opens::Journal, Icon::Journal, "Journal", "J"),
        ] {
            side.spawn(great_button(&icons, opens, face, name, cap, 38.0));
        }
    });
    let mut help = commands.spawn((
        InGame,
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: Val::Px(6.0),
            ..at(Val::Px(12.0), Val::Auto, Val::Auto, Val::Px(12.0))
        },
    ));
    help.with_children(|side| {
        side.spawn(great_button(
            &icons,
            Opens::Settings,
            Icon::Sliders,
            t("Settings", "Paramètres"),
            "O",
            32.0,
        ));
        side.spawn(great_button(
            &icons,
            Opens::Help,
            Icon::Keys,
            t("Controls", "Commandes"),
            "H",
            32.0,
        ));
        side.spawn(great_button(
            &icons,
            Opens::Menu,
            Icon::Power,
            "Menu",
            t("Esc", "Échap"),
            32.0,
        ));
    });
    spawn_help(&mut commands, &icons);
}

fn spawn_help(commands: &mut Commands, _icons: &Icons) {
    commands.spawn((
        InGame,
        HelpPanel,
        Interaction::default(),
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(16.0),
            // (Over the thumbs' place, on a phone.)
            bottom: if crate::touch::on() {
                Val::Auto
            } else {
                Val::Px(132.0)
            },
            top: if crate::touch::on() {
                Val::Px(60.0)
            } else {
                Val::Auto
            },
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(7.0),
            ..panel(UiRect::all(Val::Px(15.0)))
        },
        paper(ACCENT),
    ));
}

fn great_button(
    icons: &Icons,
    opens: Opens,
    face: Icon,
    name: &str,
    cap: &str,
    height: f32,
) -> impl Bundle {
    (
        opens,
        Button,
        Lights(BUTTON, BUTTON_LIT),
        Node {
            height: Val::Px(height),
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(
                Val::Px(if height > 40.0 { 12.0 } else { 8.0 }),
                Val::Px(0.0),
            ),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(9.0),
            ..default()
        },
        BackgroundColor(BUTTON),
        BorderColor::all(ACCENT.with_alpha(EDGE)),
        children![
            icon(icons, face, height * 0.55, ACCENT),
            // Its name shows only while the mouse is over it.
            (
                ButtonName,
                label(name, 13.0, 600, BRIGHT),
                Node {
                    display: Display::None,
                    ..default()
                },
            ),
            ui::small_key(cap),
        ],
    )
}

#[derive(Component)]
struct ButtonName;

/// The buttons' edges, faint unless open.
const EDGE: f32 = 0.22;

/// A button's name, while the mouse is over it.
#[allow(clippy::type_complexity)]
fn name_on_hover(
    buttons: Query<(&Interaction, &Children), (With<Opens>, Changed<Interaction>)>,
    mut names: Query<&mut Node, With<ButtonName>>,
) {
    for (interaction, children) in &buttons {
        for child in children.iter() {
            if let Ok(mut node) = names.get_mut(child) {
                node.display = if *interaction == Interaction::None {
                    Display::None
                } else {
                    Display::Flex
                };
            }
        }
    }
}

/// The buttons and their keys; the journal and the navigation take each other's place.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn open_panels(
    keys: Res<ButtonInput<KeyCode>>,
    journal: Option<ResMut<Journal>>,
    mut places: ResMut<NavPanel>,
    mut help: ResMut<Help>,
    mut settings: ResMut<Settings>,
    pressed: Query<(&Interaction, &Opens), Changed<Interaction>>,
    mut buttons: Query<(&Opens, &mut Lights, &mut BorderColor)>,
    mut pause: ResMut<crate::pause::Pause>,
    compas: Option<Res<crate::compas::Compas>>,
) {
    let Some(mut journal) = journal else {
        return;
    };
    let asked = |opens: Opens, key: KeyCode| {
        keys.just_pressed(key)
            || pressed
                .iter()
                .any(|(i, o)| *o == opens && *i == Interaction::Pressed)
    };
    if asked(Opens::Journal, KeyCode::KeyJ) {
        journal.open = !journal.open;
        places.open = false;
    }
    // (In build mode Tab opens the materials: `inventory.rs`.)
    let building = compas.is_some_and(|c| c.active);
    let tab = keys.just_pressed(KeyCode::Tab) && !building;
    if tab
        || pressed
            .iter()
            .any(|(i, o)| *o == Opens::Navigation && *i == Interaction::Pressed)
    {
        places.open = !places.open;
        if places.open {
            journal.open = false;
        }
    }
    if asked(Opens::Help, KeyCode::KeyH) {
        help.open = !help.open;
        help.until = None;
    }
    if pressed
        .iter()
        .any(|(i, o)| *o == Opens::Menu && *i == Interaction::Pressed)
    {
        pause.open = true;
    }
    // (Its key is its own: it is open over the menu too.)
    if pressed
        .iter()
        .any(|(i, o)| *o == Opens::Settings && *i == Interaction::Pressed)
    {
        settings.open = !settings.open;
    }
    for (opens, mut lights, mut border) in &mut buttons {
        let open = match opens {
            Opens::Journal => journal.open,
            Opens::Navigation => places.open,
            Opens::Help => help.open,
            Opens::Settings => settings.open,
            Opens::Menu => pause.open,
        };
        lights.set_if_neq(if open {
            Lights(BUTTON_LIT, BUTTON_LIT)
        } else {
            Lights(BUTTON, BUTTON_LIT)
        });
        border.set_if_neq(BorderColor::all(ACCENT.with_alpha(if open {
            0.9
        } else {
            EDGE
        })));
    }
}

// ---- The journal ----

#[derive(Component)]
struct JournalPanel;
#[derive(Component)]
struct JournalList;
/// What a click on it follows.
#[derive(Component)]
struct Card(&'static str);
#[derive(Component)]
struct CardChip(&'static str);
#[derive(Component)]
struct CardIcon(&'static str);
#[derive(Component)]
struct CardGauge(&'static str);
#[derive(Component)]
struct FollowPanel;
#[derive(Component)]
struct FollowIcon;
#[derive(Component)]
struct FollowTitle;
#[derive(Component)]
struct FollowLine;
#[derive(Component)]
struct FollowDistance;
#[derive(Component)]
struct FollowGauge;

fn face_of(id: &str) -> Icon {
    match id {
        FIRST_ORE => Icon::Rock,
        WONDERS | NIGHT | CONTACT => Icon::Star,
        _ => Icon::Ship,
    }
}

fn spawn_journal(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        InGame,
        JournalPanel,
        // (So that a click on it is not one in the game.)
        Interaction::default(),
        Visibility::Hidden,
        GlobalZIndex(4),
        Node {
            width: Val::Px(440.0),
            max_width: Val::Vw(94.0),
            max_height: Val::Vh(if crate::touch::on() { 95.0 } else { 83.0 }),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(10.0),
            position_type: PositionType::Absolute,
            right: Val::Px(16.0),
            bottom: Val::Px(over_buttons()),
            ..panel(UiRect::all(Val::Px(16.0)))
        },
        paper(ACCENT),
        children![
            (
                row(10.0),
                children![
                    icon(&icons, Icon::Journal, 24.0, ACCENT),
                    label("Journal", 21.0, 700, BRIGHT),
                    (
                        Node {
                            margin: UiRect::left(Val::Auto),
                            display: if crate::touch::on() {
                                Display::Flex
                            } else {
                                Display::None
                            },
                            ..default()
                        },
                        children![shut(Opens::Journal)],
                    ),
                ],
            ),
            label(
                t(
                    "Pick a quest to follow it, again to stop.",
                    "Choisissez une quête pour la suivre, encore une fois pour arrêter.",
                ),
                13.0,
                400,
                SOFT
            ),
            (
                JournalList,
                ScrollPosition::default(),
                Node {
                    min_height: Val::Px(0.0),
                    overflow: Overflow::scroll_y(),
                    ..column(9.0)
                },
            ),
        ],
    ));
    // What is followed, at the top right.
    commands
        .spawn((
            InGame,
            FollowPanel,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                top: Val::Px(if crate::touch::on() { 64.0 } else { 12.0 }),
                width: Val::Px(if crate::touch::on() { 250.0 } else { 300.0 }),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..panel(UiRect::axes(Val::Px(10.0), Val::Px(7.0)))
            },
            ui::veil(GO),
        ))
        .with_children(|card| {
            card.spawn((
                row(12.0),
                children![
                    (FollowIcon, icon(&icons, Icon::Ship, 22.0, GO)),
                    (
                        Node {
                            width: Val::Px(if crate::touch::on() { 140.0 } else { 185.0 }),
                            ..column(2.0)
                        },
                        children![
                            (FollowTitle, label("", 13.0, 700, BRIGHT)),
                            (FollowLine, label("", 11.0, 400, SOFT)),
                        ],
                    ),
                    (
                        FollowDistance,
                        label("", 15.0, 700, GO),
                        TextLayout::no_wrap(),
                        Node {
                            margin: UiRect::left(Val::Auto),
                            ..default()
                        },
                    ),
                ],
            ));
            ui::gauge(card, FollowGauge, WARM, 24);
        });
}

/// The journal's cards: the way back to one's ship, then the quests.
fn fill_journal(
    mut commands: Commands,
    journal: Option<Res<Journal>>,
    icons: Res<Icons>,
    lists: Query<Entity, (With<JournalList>, Without<Children>)>,
) {
    let (Some(journal), Ok(list)) = (journal, lists.single()) else {
        return;
    };
    commands.entity(list).with_children(|list| {
        list.spawn(kicker(t("QUESTS", "QUÊTES"), ACCENT));
        for Quest {
            id,
            title,
            description,
            ..
        } in &journal.quests
        {
            card(list, &icons, id, title, description);
        }
        list.spawn((
            kicker(t("LANDMARK", "REPÈRE"), ACCENT),
            Node {
                margin: UiRect::top(Val::Px(4.0)),
                ..default()
            },
        ));
        card(
            list,
            &icons,
            OWN_SHIP,
            t("Back to my ship", "Retour à mon vaisseau"),
            t(
                "The quickest way on foot, drawn on the ground from anywhere in the station.",
                "Le chemin à pied le plus court, tracé au sol depuis n'importe où dans la station.",
            ),
        );
    });
}

fn card(
    list: &mut ChildSpawnerCommands,
    icons: &Icons,
    id: &'static str,
    title: &str,
    description: &str,
) {
    list.spawn((
        Card(id),
        Button,
        Lights(BUTTON, BUTTON_LIT),
        Node {
            column_gap: Val::Px(13.0),
            flex_shrink: 0.0,
            ..panel(UiRect::all(Val::Px(12.0)))
        },
        BackgroundColor(BUTTON),
        BorderColor::all(SOFT.with_alpha(0.25)),
    ))
    .with_children(|card| {
        card.spawn((CardIcon(id), icon(icons, face_of(id), 32.0, SOFT)));
        card.spawn(Node {
            width: Val::Px(332.0),
            flex_shrink: 1.0,
            ..column(5.0)
        })
        .with_children(|body| {
            body.spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    ..row(8.0)
                },
                children![
                    label(title, 16.0, 700, BRIGHT),
                    (CardChip(id), kicker("", SOFT)),
                ],
            ));
            body.spawn(label(description, 13.0, 400, SOFT));
            if id == FIRST_ORE {
                ui::gauge(body, CardGauge(id), WARM, 30);
            }
        });
    });
}

/// The wheel, or a finger, goes through the cards that do not fit.
fn scroll_cards(
    journal: Option<Res<Journal>>,
    wheel: Res<bevy::input::mouse::AccumulatedMouseScroll>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode), With<JournalList>>,
) {
    if wheel.delta.y == 0.0 || !journal.is_some_and(|j| j.open) {
        return;
    }
    let lines = match wheel.unit {
        bevy::input::mouse::MouseScrollUnit::Line => wheel.delta.y * 38.0,
        bevy::input::mouse::MouseScrollUnit::Pixel => wheel.delta.y,
    };
    for (mut at, node) in &mut lists {
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
    }
}

/// The cross that closes a panel, for a thumb.
pub fn shut(opens: Opens) -> impl Bundle {
    (
        opens,
        Button,
        Lights(BUTTON, BUTTON_LIT),
        Node {
            width: Val::Px(46.0),
            height: Val::Px(38.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: ui::corners(9.0),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![(Pickable::IGNORE, label("×", 24.0, 700, BRIGHT))],
    )
}

fn click_cards(
    journal: Option<ResMut<Journal>>,
    clicked: Query<(&Interaction, &Card), Changed<Interaction>>,
) {
    let Some(mut journal) = journal else {
        return;
    };
    for (interaction, card) in &clicked {
        if *interaction == Interaction::Pressed {
            journal.toggle(card.0);
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn cards(
    session: Res<Session>,
    journal: Option<Res<Journal>>,
    icons: Res<Icons>,
    ships: Query<&Ship>,
    mut panels: Query<&mut Visibility, With<JournalPanel>>,
    mut frames: Query<(&Card, &mut BorderColor, &mut Lights)>,
    mut chips: Query<(&CardChip, &mut Text, &mut TextColor)>,
    mut faces: Query<(&CardIcon, &mut ImageNode)>,
    mut gauges: Query<(&CardGauge, &mut Gauge)>,
) {
    let (Some(journal), Ok(mut seen)) = (journal, panels.single_mut()) else {
        return;
    };
    seen.set_if_neq(shown(journal.open));
    if !journal.open {
        return;
    }
    let done = |id: &str| journal.quests.iter().any(|q| q.id == id && q.done);
    let followed = |id: &str| journal.followed == Some(id);
    for (card, mut border, mut lights) in &mut frames {
        let edge = match () {
            _ if followed(card.0) => GO,
            _ => SOFT.with_alpha(0.25),
        };
        border.set_if_neq(BorderColor::all(edge));
        lights.set_if_neq(match () {
            _ if followed(card.0) => Lights(
                Color::srgba(0.03, 0.2, 0.12, 0.9),
                Color::srgba(0.05, 0.3, 0.18, 0.95),
            ),
            _ if done(card.0) => Lights(BUTTON, BUTTON),
            _ => Lights(BUTTON, BUTTON_LIT),
        });
    }
    for (chip, mut text, mut color) in &mut chips {
        let (word, tint) = if done(chip.0) {
            (t("DONE", "ACCOMPLIE"), GO.with_alpha(0.7))
        } else if followed(chip.0) {
            (t("FOLLOWED", "SUIVI ACTIF"), GO)
        } else {
            (t("FOLLOW", "SUIVRE"), ACCENT)
        };
        set_text(&mut text, word);
        color.set_if_neq(TextColor(tint));
    }
    for (card, mut face) in &mut faces {
        let (which, tint) = if done(card.0) {
            (Icon::Check, GO.with_alpha(0.7))
        } else if followed(card.0) {
            (face_of(card.0), GO)
        } else {
            (face_of(card.0), ACCENT)
        };
        if face.color != tint {
            face.color = tint;
            face.image = icons.get(which);
        }
    }
    let hold = own_hold(&ships, &session.name);
    for (card, mut gauge) in &mut gauges {
        let share = if done(card.0) { 1.0 } else { hold };
        let tint = if done(card.0) { GO } else { WARM };
        Gauge::show(&mut gauge, share, tint);
    }
}

/// How full the player's own ship's hold is, from 0 to 1.
fn own_hold(ships: &Query<&Ship>, name: &str) -> f32 {
    ships
        .iter()
        .find(|s| s.starter && s.owner == name)
        .map_or(0.0, |s| s.hold as f32 / rules::HOLD as f32)
}

/// What is followed: what to do next for it, how far, and the hold filling.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn follow_card(
    session: Res<Session>,
    icons: Res<Icons>,
    trail: Res<Trail>,
    places: Res<NavPanel>,
    journal: Option<Res<Journal>>,
    helm: Option<Res<Helm>>,
    ships: Query<&Ship>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    mut panels: Query<&mut Visibility, With<FollowPanel>>,
    mut faces: Query<&mut ImageNode, With<FollowIcon>>,
    mut gauges: Query<(&mut Gauge, &mut Node), With<FollowGauge>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<FollowTitle>>,
        Query<&mut Text, With<FollowLine>>,
        Query<&mut Text, With<FollowDistance>>,
    )>,
) {
    let Ok(mut seen) = panels.single_mut() else {
        return;
    };
    let followed = journal.as_ref().and_then(|j| j.followed);
    let (Some(journal), Some(id)) = (journal.as_ref(), followed) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    let on_foot = helm.is_none_or(|h| h.ship.is_none());
    // At the controls, one's ship is reached.
    let far_off = matches!(id, WONDERS | NIGHT | CONTACT);
    let nothing = !on_foot && !far_off && id != FIRST_ORE;
    seen.set_if_neq(shown(!journal.open && !places.open && !nothing));
    if nothing {
        return;
    }
    let hold = own_hold(&ships, &session.name);
    let title = journal
        .quests
        .iter()
        .find(|q| q.id == id)
        .map_or(t("Back to my ship", "Retour à mon vaisseau"), |q| q.title);
    let line = match (id, on_foot) {
        (NIGHT | CONTACT, _) => t(
            "Where: in the list of places",
            "Où : dans la liste des lieux",
        ),
        (FIRST_ORE | WONDERS, true) => t(
            "Take your ship's controls",
            "Prenez les commandes du vaisseau",
        ),
        (WONDERS, false) if crate::touch::on() => {
            t("Wonder: to the next one", "Merveille : vers la prochaine")
        }
        (WONDERS, false) => t("G: to the next one", "G : vers la prochaine"),
        (FIRST_ORE, false) if hold >= 1.0 => t(
            "Hold full: back to the hangar",
            "Soute pleine : retour au hangar",
        ),
        (FIRST_ORE, false) => t("Fill your hold", "Remplissez la soute"),
        _ if trail.left.is_none() => t("Follow its marker", "Suivez son repère"),
        (REACH_SHIP, _) | (OWN_SHIP, _) => t(
            "Follow the green lane on the ground",
            "Suivez la voie verte au sol",
        ),
        _ => "",
    };
    let distance = if on_foot {
        trail.left
    } else if far_off {
        None
    } else {
        flown
            .single()
            .ok()
            .and_then(|(ship, at)| flight_target(ship).map(|to| to.0.distance(at.translation)))
    };
    set_text_in(&mut texts.p0(), title);
    set_text_in(&mut texts.p1(), line);
    let far = distance.map_or(String::new(), |d| distance_text(f64::from(d)));
    set_text_in(&mut texts.p2(), &far);
    if let Ok(mut face) = faces.single_mut() {
        let image = icons.get(face_of(id));
        if face.image != image {
            face.image = image;
        }
    }
    if let Ok((mut gauge, mut node)) = gauges.single_mut() {
        Gauge::show(&mut gauge, hold, WARM);
        let display = if id == FIRST_ORE && !on_foot {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn set_text_in<F: bevy::ecs::query::QueryFilter>(query: &mut Query<&mut Text, F>, wanted: &str) {
    if let Ok(mut text) = query.single_mut() {
        set_text(&mut text, wanted);
    }
}

/// Where the mining quest leads a ship by the station: the asteroid, then back home with the hold
/// full. In the station's frame, with its name.
fn flight_target(ship: &Ship) -> Option<(Vec3, &'static str)> {
    if ship.frame != Frame::Station || ship.warp.is_some() {
        return None;
    }
    Some(if ship.hold >= rules::HOLD {
        (
            Vec3::new(
                0.0,
                rules::HANGAR_FLIGHT_HEIGHT,
                rules::PAD_ROWS[rules::PAD_ROWS.len() - 1],
            ),
            t("Hangar", "Hangar"),
        )
    } else {
        (
            Vec3::from_array(rules::ASTEROID_CENTER),
            t("Great asteroid", "Gros astéroïde"),
        )
    })
}

// ---- The keys ----

/// The card of the keys: open or not, until when if it opened by itself.
#[derive(Resource, Default)]
pub struct Help {
    open: bool,
    until: Option<f64>,
    mode: Option<Mode>,
    /// The ways to play already shown once this session.
    met: Vec<Mode>,
}

impl Help {
    /// Opened, until it is closed.
    pub fn show(&mut self) {
        self.open = true;
        self.until = None;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Foot,
    Flight,
    Build,
}

#[derive(Component)]
struct HelpPanel;

/// How long the card stays when it comes by itself.
const HELP_SECONDS: f64 = 14.0;

/// The same with one's fingers.
fn thumbs_of(mode: Mode) -> Vec<(Vec<&'static str>, &'static str)> {
    let left = t("Left thumb", "Pouce gauche");
    let right = t("Right thumb", "Pouce droit");
    let tap = t("Tap", "Toucher");
    match mode {
        Mode::Foot => vec![
            (
                vec![left],
                t("Walk; to the rim, run", "Marcher ; jusqu'au bord, courir"),
            ),
            (vec![right], t("Look around", "Regarder")),
            (
                vec![tap],
                t("Anything: head there, infos", "Une chose : y aller, infos"),
            ),
        ],
        Mode::Flight => vec![
            (
                vec![left],
                t(
                    "Thrust; to the rim, boost",
                    "Poussée ; jusqu'au bord, boost",
                ),
            ),
            (
                vec![right],
                t(
                    "Hold aside: the ship turns",
                    "Tenir de côté : le vaisseau tourne",
                ),
            ),
            (
                vec![tap],
                t("A world: head there, infos", "Un monde : y aller, infos"),
            ),
        ],
        Mode::Build => vec![
            (vec![left], t("Fly", "Voler")),
            (
                vec![right],
                t("Aim: the middle of the view", "Viser : le milieu de la vue"),
            ),
            (
                vec![t("The belt", "La barre")],
                t("Tap the block in hand", "Toucher le bloc à prendre"),
            ),
        ],
    }
}

fn keys_of(mode: Mode) -> Vec<(Vec<&'static str>, &'static str)> {
    if crate::touch::on() {
        return thumbs_of(mode);
    }
    // The keys by where they sit: what is written on them depends on the keyboard.
    let moves = if french() {
        vec!["Z", "Q", "S", "D"]
    } else {
        vec!["W", "A", "S", "D"]
    };
    let shift = t("Shift", "Maj");
    let space = t("Space", "Espace");
    match mode {
        Mode::Foot => vec![
            (moves, t("Walk", "Marcher")),
            (vec![shift], t("Run", "Courir")),
            (vec![space], t("Jump", "Sauter")),
            (
                vec!["E"],
                t(
                    "Use, interact, turn an activator",
                    "Utiliser, interagir, actionner un activateur",
                ),
            ),
            (
                vec![t("Click", "Clic")],
                t("Look around with the mouse", "Regarder à la souris"),
            ),
            (
                vec!["Alt"],
                t("Hold: free the mouse", "Maintenir : libérer la souris"),
            ),
            (
                vec![t("Right click", "Clic droit")],
                t(
                    "Mouse free: head there, infos",
                    "Souris libre : y aller, infos",
                ),
            ),
            (
                vec!["V", t("Wheel", "Molette")],
                t("First or third person", "Première ou troisième personne"),
            ),
            (vec!["B"], t("Build", "Construire")),
            (vec!["X"], t("Stop the autopilot", "Arrêter le pilote auto")),
            (vec!["M"], t("Music, sound", "Musique, son")),
            (vec!["O"], t("Settings", "Paramètres")),
            (vec![t("Esc", "Échap")], "Menu"),
        ],
        Mode::Flight => vec![
            (moves, t("Thrust", "Poussée")),
            (vec![space, "C"], t("Up, down", "Monter, descendre")),
            (
                if french() {
                    vec!["A", "E"]
                } else {
                    vec!["Q", "E"]
                },
                t("Roll", "Roulis"),
            ),
            (vec![shift], "Boost"),
            (
                vec![t("Click", "Clic")],
                t("Mining laser", "Laser de minage"),
            ),
            (vec!["X"], t("Stop", "Arrêt")),
            (
                vec!["Alt"],
                t("Hold: free the mouse", "Maintenir : libérer la souris"),
            ),
            (
                vec![t("Right click", "Clic droit")],
                t(
                    "Mouse free: head there, infos",
                    "Souris libre : y aller, infos",
                ),
            ),
            (vec!["F"], t("Leave the controls", "Quitter les commandes")),
            (vec!["M"], t("Music, sound", "Musique, son")),
            (vec!["O"], t("Settings", "Paramètres")),
            (vec![t("Esc", "Échap")], "Menu"),
        ],
        Mode::Build => vec![
            (moves, t("Fly", "Voler")),
            (vec![space, "C"], t("Up, down", "Monter, descendre")),
            (
                vec![t("Left click", "Clic gauche")],
                t("Take off", "Retirer"),
            ),
            (vec![t("Right click", "Clic droit")], t("Place", "Poser")),
            (
                vec!["1–9", t("Wheel", "Molette")],
                t(
                    "Material in hand, on the belt",
                    "Matière en main, sur la barre",
                ),
            ),
            (vec!["I"], t("All the materials", "Toutes les matières")),
            (
                vec![t("Middle click", "Clic milieu")],
                t("Take the material aimed at", "Prendre la matière visée"),
            ),
            (vec![t("Backspace", "Retour")], t("Undo", "Annuler")),
            (
                vec!["V"],
                t(
                    "Link a logic gate to a voxel",
                    "Relier une porte logique à un voxel",
                ),
            ),
            (
                vec!["N"],
                t("New ship (station)", "Nouveau vaisseau (station)"),
            ),
            (
                vec![t("Shift", "Maj"), "N"],
                t("Mining drone (station)", "Drone mineur (station)"),
            ),
            (vec!["B"], t("Put the Compass away", "Ranger le Compas")),
        ],
    }
}

/// The card shows the keys of what the player is doing; it comes by itself the first time.
#[allow(clippy::too_many_arguments)]
fn help_card(
    mut commands: Commands,
    time: Res<Time>,
    arrived: Option<Res<crate::loading::Arrived>>,
    session: Res<Session>,
    helm: Option<Res<Helm>>,
    compas: Option<Res<crate::compas::Compas>>,
    mut help: ResMut<Help>,
    travel: Res<crate::travel::Autopilot>,
    mut panels: Query<(Entity, &mut Visibility, Has<Children>), With<HelpPanel>>,
) {
    let Ok((entity, mut seen, filled)) = panels.single_mut() else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let mode = if helm.is_some_and(|h| h.ship.is_some()) {
        Mode::Flight
    } else if compas.is_some_and(|c| c.active) {
        Mode::Build
    } else {
        Mode::Foot
    };
    if !filled {
        // A new session: those who know the game are not told again.
        help.met.clear();
        if session.welcome.quests_done.iter().any(|q| q == REACH_SHIP) {
            help.met.push(Mode::Foot);
        }
        if session.welcome.ore > 0 {
            help.met.push(Mode::Flight);
        }
    }
    if arrived.is_some() && !help.met.contains(&mode) {
        help.met.push(mode);
        help.open = true;
        help.until = Some(now + HELP_SECONDS);
    }
    if help.until.is_some_and(|until| now > until) {
        help.open = false;
        help.until = None;
    }
    // On a small screen, the trip's panel has its place.
    let room = !crate::touch::on() || travel.phase == crate::travel::Phase::Idle;
    seen.set_if_neq(shown(help.open && room));
    if filled && help.mode == Some(mode) {
        return;
    }
    help.mode = Some(mode);
    commands
        .entity(entity)
        .despawn_related::<Children>()
        .with_children(|card| {
            card.spawn((
                kicker(
                    match mode {
                        Mode::Foot => t("ON FOOT", "À PIED"),
                        Mode::Flight => t("AT THE CONTROLS", "AUX COMMANDES"),
                        Mode::Build => t("BUILDING", "CONSTRUCTION"),
                    },
                    ACCENT,
                ),
                Node {
                    margin: UiRect::bottom(Val::Px(3.0)),
                    ..default()
                },
            ));
            for (caps, does) in keys_of(mode) {
                card.spawn(row(12.0)).with_children(|line| {
                    line.spawn(Node {
                        width: Val::Px(118.0),
                        ..row(4.0)
                    })
                    .with_children(|side| {
                        for cap in caps {
                            if crate::touch::on() {
                                side.spawn(kicker(cap, WARM));
                            } else {
                                side.spawn(key(cap));
                            }
                        }
                    });
                    line.spawn((label(does, 14.0, 400, BRIGHT), TextLayout::no_wrap()));
                });
            }
        });
}

// ---- The marker ----

#[derive(Component)]
struct Marker;
#[derive(Component)]
struct MarkerIcon;
#[derive(Component)]
struct MarkerName;
#[derive(Component)]
struct MarkerFar;

fn spawn_marker(mut commands: Commands, icons: Res<Icons>) {
    commands.spawn((
        InGame,
        Marker,
        Pickable::IGNORE,
        Visibility::Hidden,
        Node {
            width: Val::Px(240.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..at(Val::Px(0.0), Val::Auto, Val::Px(0.0), Val::Auto)
        },
        children![
            (
                MarkerIcon,
                icon(&icons, Icon::Target, 30.0, GO),
                UiTransform::default(),
            ),
            (MarkerFar, floating("", 17.0, 700, GO)),
            (MarkerName, floating("", 12.0, 600, BRIGHT)),
        ],
    ));
}

/// The marker of what is followed: the player's ship while they are on foot, then where the
/// mining quest leads. At the screen's edge, an arrow toward it, when it is out of the view.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn marker(
    journal: Option<Res<Journal>>,
    session: Res<Session>,
    icons: Res<Icons>,
    toasts: Res<Toasts>,
    trail: Res<Trail>,
    helm: Option<Res<Helm>>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    stations: Query<&GlobalTransform, With<Station>>,
    ships: Query<(&Ship, &GlobalTransform), Without<Player>>,
    flown: Query<&Ship, With<Helmed>>,
    mut markers: Query<(&mut Node, &mut Visibility), With<Marker>>,
    mut faces: Query<(&mut ImageNode, &mut UiTransform), With<MarkerIcon>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<MarkerName>>,
        Query<&mut Text, With<MarkerFar>>,
    )>,
) {
    let (Ok((mut node, mut seen)), Ok((mut face, mut turn))) =
        (markers.single_mut(), faces.single_mut())
    else {
        return;
    };
    let followed = journal.and_then(|j| j.followed);
    let on_foot = helm.is_none_or(|h| h.ship.is_none());
    let target = match followed {
        Some(_) if on_foot => ships
            .iter()
            .find(|(ship, _)| ship.waits_for(&session.name))
            .map(|(_, at)| (at.translation(), t("My ship", "Mon vaisseau"))),
        Some(FIRST_ORE) => flown
            .single()
            .ok()
            .and_then(flight_target)
            .zip(stations.single().ok())
            .map(|((at, name), station)| (station.transform_point(at), name)),
        _ => None,
    };
    // Not over the message of the moment.
    let (Some((target, name)), None, Ok((camera, eye)), Ok(window)) = (
        target,
        toasts.since.filter(|_| on_foot),
        camera.single(),
        windows.single(),
    ) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    // (Over it: the view's up is not always the scene's.)
    let world = target + eye.up() * 1.5;
    let size = window.size();
    let local = eye.affine().inverse().transform_point3(world);
    let inside = (Vec2::new(90.0, 110.0), size - Vec2::new(90.0, 190.0));
    let on_screen = (local.z < -0.1)
        .then(|| camera.world_to_viewport(eye, world).ok())
        .flatten()
        .filter(|p| p.cmpge(inside.0).all() && p.cmple(inside.1).all());
    let (at, image, angle) = match on_screen {
        Some(at) => (at, Icon::Target, 0.0),
        None => {
            // Which way to turn: along the screen from its middle, to the edge of the frame.
            let way = Vec2::new(local.x, -local.y).normalize_or(Vec2::Y);
            let middle = (inside.0 + inside.1) / 2.0;
            let half = (inside.1 - inside.0) / 2.0;
            let k = (half.x / way.x.abs().max(1e-4)).min(half.y / way.y.abs().max(1e-4));
            (middle + way * k, Icon::Arrow, way.x.atan2(-way.y))
        }
    };
    node.left = Val::Px(at.x - 120.0);
    node.top = Val::Px(at.y - 15.0);
    let image = icons.get(image);
    if face.image != image {
        face.image = image;
    }
    turn.rotation = Rot2::radians(angle);
    let straight = eye.translation().distance(world);
    let far = trail.left.filter(|_| on_foot).unwrap_or(straight);
    set_text_in(&mut texts.p0(), name);
    set_text_in(&mut texts.p1(), &distance_text(f64::from(far)));
}
