//! The first screen: the player's name (the one they last used, or one at random), and a button to come aboard.

use crate::lang::t;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::text::EditableText;
use mmo_protocol::procgen::Rng;
use mmo_protocol::{MAX_NAME_CHARS, ServerMessage, is_valid_name};

use crate::net::{Connection, NetEvent};
use crate::{Screen, ServerAddress, Session};

pub use crate::ui::{ACCENT, BRIGHT as TEXT, SOFT as FAINT};
const ERROR: Color = crate::ui::WARM;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuStatus>()
            .add_systems(OnEnter(Screen::Menu), spawn_menu)
            .add_systems(OnExit(Screen::Menu), despawn_menu)
            .add_systems(
                Update,
                (buttons, enter_key, show_status).run_if(in_state(Screen::Menu)),
            )
            // Server messages are read on every screen: the welcome arrives on the menu, a lost
            // connection while playing sends the player back to it.
            .add_systems(Update, receive);
    }
}

/// What the menu says under the button: nothing, connecting, or why it failed.
#[derive(Resource, Default)]
pub struct MenuStatus {
    pub text: String,
    pub error: bool,
    pub connecting: bool,
}

#[derive(Component)]
struct MenuRoot;
#[derive(Component)]
pub struct NameField;
#[derive(Component)]
struct ConnectButton;
#[derive(Component)]
struct DiceButton;
#[derive(Component)]
struct StatusText;
#[derive(Component)]
struct QuitButton;

/// Leaving the game: the program ends; in the browser, where a tab is closed by the browser, the
/// player goes back to the menu.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Quit<'w, 's> {
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
    next: ResMut<'w, NextState<Screen>>,
}

impl Quit<'_, '_> {
    /// Off the station, back to the first screen.
    pub fn back_to_menu(&mut self) {
        self.commands.remove_resource::<Connection>();
        self.next.set(Screen::Menu);
    }

    pub fn now(&mut self) {
        if cfg!(target_arch = "wasm32") {
            self.back_to_menu();
        } else {
            self.exit.write(AppExit::Success);
        }
    }
}

const CALLSIGNS: &[&str] = &[
    "Kestrel",
    "Vesper",
    "Halcyon",
    "Seraph",
    "Lumen",
    "Corvid",
    "Aster",
    "Nadir",
    "Zenith",
    "Tessera",
    "Orpheus",
    "Icarus",
    "Pioneer",
    "Mariner",
    "Wayfarer",
    "Ember",
    "Solace",
    "Cygnus",
    "Lyra",
    "Odyssey",
    "Perihelion",
    "Quasar",
    "Sentinel",
    "Tycho",
];

fn random_name() -> String {
    // The clock as a seed: the browser has no `SystemTime`, but has its own.
    #[cfg(not(target_arch = "wasm32"))]
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    #[cfg(target_arch = "wasm32")]
    let seed = (js_sys::Date::now() * 1000.0) as u64 ^ (js_sys::Math::random() * 1e9) as u64;
    let mut rng = Rng::new(seed);
    format!("{}-{}", rng.pick(CALLSIGNS), 10 + rng.next_u64() % 990)
}

fn label(text: &str, size: f32, color: Color) -> impl Bundle {
    let weight = if size > 30.0 { 800 } else { 500 };
    crate::ui::label(text, size, weight, color)
}

fn button(marker: impl Component, text: &str, primary: bool) -> impl Bundle {
    let rest = if primary { ACCENT } else { crate::ui::REST };
    (
        marker,
        Button,
        Node {
            min_height: Val::Px(if primary { 52.0 } else { 44.0 }),
            padding: UiRect::axes(Val::Px(20.0), Val::Px(8.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: crate::ui::corners(if primary { 17.0 } else { 12.0 }),
            ..default()
        },
        crate::ui::Lights(
            rest,
            if primary {
                crate::ui::WARM
            } else {
                crate::ui::LIT
            },
        ),
        BackgroundColor(rest),
        children![crate::ui::label(
            text,
            if primary { 21.0 } else { 16.0 },
            if primary { 700 } else { 500 },
            if primary { crate::ui::INK } else { TEXT },
        )],
    )
}

/// The title, as a poster: a sun, a hill, a leaf, cut in paper, and the name over them.
pub fn poster(line: &str) -> impl Bundle {
    let cut = |left: f32, top: f32, wide: f32, high: f32, round: BorderRadius, color: Color| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                top: Val::Px(top),
                width: Val::Px(wide),
                height: Val::Px(high),
                border_radius: round,
                ..default()
            },
            BackgroundColor(color),
        )
    };
    let hill = BorderRadius::top(Val::Px(150.0));
    (
        Node {
            width: Val::Px(330.0),
            height: Val::Px(250.0),
            flex_shrink: 0.0,
            ..default()
        },
        children![
            cut(150.0, 0.0, 150.0, 150.0, BorderRadius::MAX, crate::ui::WARM),
            cut(178.0, -12.0, 34.0, 34.0, BorderRadius::MAX, crate::ui::GO),
            cut(0.0, 70.0, 230.0, 115.0, hill, crate::ui::LIT),
            cut(96.0, 112.0, 234.0, 73.0, hill, Color::srgb(0.3, 0.16, 0.3)),
            (
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(6.0),
                    top: Val::Px(98.0),
                    ..default()
                },
                crate::ui::label("MMO", 92.0, 800, TEXT),
            ),
            (
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(8.0),
                    top: Val::Px(206.0),
                    width: Val::Px(320.0),
                    ..default()
                },
                crate::ui::label(line, 15.0, 500, TEXT),
            ),
        ],
    )
}

fn spawn_menu(
    mut commands: Commands,
    mut focus: ResMut<InputFocus>,
    previous: Option<Res<LastName>>,
    server: Res<ServerAddress>,
    status: Res<MenuStatus>,
) {
    let name = previous
        .map(|n| n.0.clone())
        .or_else(crate::memory::name)
        .unwrap_or_else(random_name);
    let mut field = Entity::PLACEHOLDER;
    commands
        .spawn((
            MenuRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                // The poster, and beside it (under it, on a phone held upright) what to do.
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                align_content: AlignContent::Center,
                column_gap: Val::Px(if crate::touch::on() { 26.0 } else { 56.0 }),
                row_gap: Val::Px(24.0),
                padding: UiRect::horizontal(Val::Px(16.0)),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn(poster(t(
                "2144. The Eternal Encounter, a million and a half kilometres from Earth.",
                "2144. L'Éternelle Rencontre, à un million et demi de kilomètres de la Terre.",
            )));
            root.spawn((
                crate::ui::paper(ACCENT),
                Node {
                    width: Val::Px(360.0),
                    max_width: Val::Vw(92.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    ..crate::ui::panel(UiRect::axes(Val::Px(24.0), Val::Px(22.0)))
                },
            ))
            .with_children(|root| {
                root.spawn(crate::ui::kicker(t("Your name", "Votre nom"), FAINT));
                root.spawn(Node {
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|row| {
                    field = row
                        .spawn((
                            NameField,
                            Interaction::default(),
                            EditableText {
                                max_characters: Some(MAX_NAME_CHARS),
                                allow_newlines: false,
                                visible_lines: Some(1.0),
                                ..EditableText::new(&name)
                            },
                            TextLayout::no_wrap(),
                            TextFont::from_font_size(24.0).with_font_weight(FontWeight(600)),
                            TextColor(TEXT),
                            Node {
                                flex_grow: 1.0,
                                min_width: Val::Px(0.0),
                                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                                ..default()
                            },
                            BackgroundColor(crate::ui::WELL),
                            // What is selected must show: a deep coral behind white letters.
                            bevy::text::TextCursorStyle {
                                color: ACCENT,
                                selection_color: crate::ui::LIT,
                                unfocused_selection_color: crate::ui::LIT.with_alpha(0.5),
                                selected_text_color: Some(Color::WHITE),
                            },
                        ))
                        .id();
                    row.spawn(button(DiceButton, t("Random", "Au hasard"), false));
                });
                root.spawn(button(ConnectButton, t("Board", "Embarquer"), true));
                root.spawn(Node {
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(button(
                        crate::settings::OpensSettings,
                        t("Settings", "Paramètres"),
                        false,
                    ));
                    // A browser tab is closed by the browser, an app by the phone.
                    if !cfg!(any(target_arch = "wasm32", target_os = "android")) {
                        row.spawn(button(QuitButton, t("Quit", "Quitter"), false));
                    }
                });
                root.spawn((
                    StatusText,
                    label(
                        &status.text,
                        16.0,
                        if status.error { ERROR } else { ACCENT },
                    ),
                ));
                root.spawn((label(
                    &format!("{} {}", t("server:", "serveur :"), server.0),
                    13.0,
                    FAINT,
                ),));
            });
        });
    focus.set(field, FocusCause::Navigated);
}

fn despawn_menu(
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    mut status: ResMut<MenuStatus>,
) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    status.connecting = false;
}

/// The name last used (or given with `--name`), offered again after a disconnection.
#[derive(Resource)]
pub struct LastName(pub String);

fn connect(commands: &mut Commands, status: &mut MenuStatus, server: &ServerAddress, name: &str) {
    if status.connecting {
        return;
    }
    let name = name.trim().to_string();
    if !is_valid_name(&name) {
        status.text = t(
            "A name of 3 to 24 letters, digits, - or _",
            "Un nom fait de 3 à 24 lettres, chiffres, - ou _",
        )
        .into();
        status.error = true;
        return;
    }
    status.text = format!("{} {name}...", t("Boarding", "Embarquement de"));
    status.error = false;
    status.connecting = true;
    crate::memory::keep_name(&name);
    commands.insert_resource(LastName(name.clone()));
    commands.insert_resource(Connection::open(server.0.clone(), name));
}

#[allow(clippy::type_complexity)]
fn buttons(
    mut commands: Commands,
    mut status: ResMut<MenuStatus>,
    server: Res<ServerAddress>,
    pressed: Query<
        (
            &Interaction,
            Has<ConnectButton>,
            Has<DiceButton>,
            Has<QuitButton>,
        ),
        Changed<Interaction>,
    >,
    mut fields: Query<&mut EditableText, With<NameField>>,
    mut exit: MessageWriter<AppExit>,
) {
    for (interaction, connect_button, dice, quit) in &pressed {
        if *interaction != Interaction::Pressed {
            continue;
        }
        if quit {
            exit.write(AppExit::Success);
            return;
        }
        let Ok(mut field) = fields.single_mut() else {
            return;
        };
        if dice {
            // Edited in place, as typing would: a new `EditableText` put over the old one showed
            // empty, and `clear()` left the cursor where the old name ended, which panicked in the
            // editor at the next touch.
            field.queue_edit(bevy::text::TextEdit::SelectAll);
            field.queue_edit(bevy::text::TextEdit::Insert(random_name().into()));
        } else if connect_button {
            let name = field.value().to_string();
            connect(&mut commands, &mut status, &server, &name);
        }
    }
}

/// `--connect`: the menu connects with the name it shows as soon as it is up, once.
#[derive(Resource)]
pub struct AutoConnect(pub bool);

fn enter_key(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut auto: ResMut<AutoConnect>,
    mut status: ResMut<MenuStatus>,
    server: Res<ServerAddress>,
    fields: Query<&EditableText, With<NameField>>,
) {
    let auto = std::mem::replace(&mut auto.0, false);
    if (auto || keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter))
        && let Ok(field) = fields.single()
    {
        let name = field.value().to_string();
        connect(&mut commands, &mut status, &server, &name);
    }
}

fn show_status(
    status: Res<MenuStatus>,
    mut texts: Query<(&mut Text, &mut TextColor), With<StatusText>>,
) {
    if !status.is_changed() {
        return;
    }
    for (mut text, mut color) in &mut texts {
        text.0.clone_from(&status.text);
        color.0 = if status.error { ERROR } else { ACCENT };
    }
}

fn receive(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    mut status: ResMut<MenuStatus>,
    mut next: ResMut<NextState<Screen>>,
    screen: Res<State<Screen>>,
    time: Res<Time>,
    last_name: Option<Res<LastName>>,
) {
    let Some(connection) = connection else {
        return;
    };
    for event in connection.drain() {
        match event {
            NetEvent::Message(ServerMessage::Welcome(welcome)) => {
                status.text.clear();
                commands.insert_resource(Session {
                    name: last_name.as_ref().map(|n| n.0.clone()).unwrap_or_default(),
                    welcome: *welcome,
                    started: time.elapsed_secs_f64(),
                });
                next.set(Screen::Loading);
            }
            NetEvent::Message(ServerMessage::Rejected { reason }) => {
                // A galaxy on another version: say so plainly.
                status.text = if reason.contains("protocol") {
                    crate::lang::t(
                        "This galaxy runs another version of the game: update the game (or this server).",
                        "Cette galaxie tourne sur une autre version du jeu : mettez le jeu (ou ce serveur) à jour.",
                    )
                    .to_string()
                } else {
                    reason
                };
                status.error = true;
                status.connecting = false;
                commands.remove_resource::<Connection>();
                // The connection's close comes next: it must not hide the reason.
                return;
            }
            NetEvent::Message(ServerMessage::Edited { edit }) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::compas::RemoteEdits>()
                        .0
                        .push(edit);
                });
            }
            NetEvent::Message(
                message @ (ServerMessage::Joined { .. }
                | ServerMessage::Walked { .. }
                | ServerMessage::Left { .. }),
            ) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::others::OthersNews>()
                        .0
                        .push(message);
                });
            }
            NetEvent::Message(message @ ServerMessage::Lifted { .. }) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::station::lift::Lift>()
                        .said(message);
                });
            }
            NetEvent::Message(message @ ServerMessage::Gathered { .. }) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::caves::CaveNews>()
                        .0
                        .push(message);
                });
            }
            NetEvent::Message(
                message @ (ServerMessage::Linked { .. } | ServerMessage::Signals { .. }),
            ) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::logic::LogicNews>()
                        .0
                        .push(message);
                });
            }
            NetEvent::Message(
                message @ (ServerMessage::ShipAdded { .. }
                | ServerMessage::ShipRemoved { .. }
                | ServerMessage::Redrawn { .. }
                | ServerMessage::ShipMoved { .. }
                | ServerMessage::Piloted { .. }
                | ServerMessage::Hold { .. }
                | ServerMessage::Account { .. }
                | ServerMessage::Delivered { .. }
                | ServerMessage::ShipWarped { .. }
                | ServerMessage::ShipPlaced { .. }),
            ) => {
                if matches!(
                    message,
                    ServerMessage::ShipAdded { .. }
                        | ServerMessage::ShipRemoved { .. }
                        | ServerMessage::Redrawn { .. }
                ) {
                    let copy = message.clone();
                    commands.queue(move |world: &mut World| {
                        world.resource_mut::<crate::logic::LogicNews>().0.push(copy);
                    });
                }
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::ship::ShipNews>()
                        .0
                        .push(message);
                });
            }
            NetEvent::Message(ServerMessage::Transfer { galaxy_id, .. }) => {
                // Linking galaxies comes later: for now a transfer is only reported.
                warn!("the server asked for a transfer to galaxy {galaxy_id}, not supported yet");
            }
            NetEvent::Lost(reason) => {
                status.text = reason;
                status.error = true;
                status.connecting = false;
                commands.remove_resource::<Connection>();
                if *screen.get() != Screen::Menu {
                    next.set(Screen::Menu);
                }
            }
        }
    }
}
