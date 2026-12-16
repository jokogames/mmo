//! The panel of the graphics settings, over the game (O, or its button) and over the menu: pages,
//! the presets, and a row for each setting, changed at once. What they do is in `graphics.rs`.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::Screen;
use crate::graphics::{Graphics, PRESETS, Param, SPECS, TABS, Tab};
use crate::lang::t;
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, Lights, SOFT};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Settings>()
            .add_systems(OnExit(Screen::Menu), close)
            .add_systems(OnExit(Screen::Playing), close)
            .add_systems(
                Update,
                (open_or_close, click, build, fill, show, scroll).chain(),
            );
    }
}

/// Whether the panel is open, and on which page.
#[derive(Resource)]
pub struct Settings {
    pub open: bool,
    pub tab: Tab,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            open: false,
            tab: Tab::Screen,
        }
    }
}

fn close(mut settings: ResMut<Settings>) {
    settings.open = false;
}

/// A button that opens the panel (the menu's; the game's is with the others, in `hud.rs`).
#[derive(Component)]
pub struct OpensSettings;

#[derive(Component)]
struct Root;
#[derive(Component)]
struct Rows;
/// What a button of the panel does.
#[derive(Component, Clone, Copy, PartialEq)]
enum Does {
    Close,
    Page(Tab),
    Preset(usize),
    Step(Param, i8),
    Reset,
}
/// The row of a setting, or a button of it: the hint is about the one under the mouse.
#[derive(Component)]
struct About(Param);
#[derive(Component)]
struct Value(Param);
#[derive(Component)]
struct Dot(Param, usize);
#[derive(Component)]
struct Hint;

const REST: Color = Color::srgba(0.72, 0.88, 1.0, 0.07);
const LIT: Color = Color::srgba(0.07, 0.5, 0.66, 0.85);
const ON: Color = Color::srgba(0.05, 0.36, 0.48, 0.9);

fn open_or_close(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    asked: Query<&Interaction, (Changed<Interaction>, With<OpensSettings>)>,
    mut settings: ResMut<Settings>,
) {
    let key = *screen.get() == Screen::Playing && keys.just_pressed(KeyCode::KeyO);
    if key || asked.iter().any(|i| *i == Interaction::Pressed) {
        settings.open = !settings.open;
    }
    if settings.open && keys.just_pressed(KeyCode::Escape) {
        settings.open = false;
    }
}

fn click(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    mut settings: ResMut<Settings>,
    mut graphics: ResMut<Graphics>,
) {
    for (interaction, does) in &pressed {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *does {
            Does::Close => settings.open = false,
            Does::Page(tab) => settings.tab = tab,
            Does::Preset(preset) => graphics.give(preset),
            Does::Step(param, by) => {
                let most = SPECS[param as usize].choices.len() as i32;
                let next = (graphics.get(param) as i32 + i32::from(by)).rem_euclid(most);
                graphics.set(param, next as usize);
            }
            Does::Reset => *graphics = Graphics::default(),
        }
    }
}

fn small_button(does: Does, words: &str, width: Val) -> impl Bundle {
    (
        does,
        Button,
        Lights(REST, LIT),
        BackgroundColor(REST),
        BorderColor::all(ACCENT.with_alpha(0.35)),
        Node {
            width,
            height: Val::Px(30.0),
            padding: UiRect::axes(Val::Px(13.0), Val::Px(0.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: ui::corners(8.0),
            flex_shrink: 0.0,
            ..default()
        },
        children![(ui::label(words, 14.0, 600, BRIGHT), TextLayout::no_wrap())],
    )
}

fn build(
    mut commands: Commands,
    settings: Res<Settings>,
    icons: Res<Icons>,
    roots: Query<Entity, With<Root>>,
) {
    if settings.open != roots.is_empty() {
        return;
    }
    if !settings.open {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    let line = || Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        flex_shrink: 0.0,
        ..default()
    };
    commands
        .spawn((
            Root,
            GlobalZIndex(40),
            BackgroundColor(Color::srgba(0.0, 0.01, 0.02, 0.5)),
            // (So that a click beside the panel does nothing to the game.)
            Interaction::default(),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Interaction::default(),
                ui::glass(ACCENT),
                Node {
                    width: Val::Px(760.0),
                    max_width: Val::Percent(96.0),
                    max_height: Val::Percent(96.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(10.0),
                    ..ui::panel(UiRect::all(Val::Px(18.0)))
                },
            ))
            .with_children(|panel| {
                panel.spawn(line()).with_children(|head| {
                    head.spawn(ui::icon(&icons, Icon::Sliders, 26.0, ACCENT));
                    head.spawn((
                        ui::label(
                            t("Graphics settings", "Paramètres graphiques"),
                            21.0,
                            700,
                            BRIGHT,
                        ),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    head.spawn(small_button(Does::Close, t("Close", "Fermer"), Val::Auto));
                });
                panel.spawn(line()).with_children(|presets| {
                    presets.spawn((
                        ui::kicker(t("PRESETS", "PRÉRÉGLAGES"), SOFT),
                        Node {
                            margin: UiRect::right(Val::Px(6.0)),
                            ..default()
                        },
                    ));
                    for (k, (en, fr)) in PRESETS.into_iter().enumerate() {
                        presets.spawn(small_button(Does::Preset(k), t(en, fr), Val::Auto));
                    }
                    presets.spawn(Node {
                        flex_grow: 1.0,
                        ..default()
                    });
                    presets.spawn(small_button(
                        Does::Reset,
                        t("Reset everything", "Tout réinitialiser"),
                        Val::Auto,
                    ));
                });
                panel.spawn(line()).with_children(|pages| {
                    for (tab, en, fr) in TABS {
                        pages
                            .spawn(small_button(Does::Page(tab), t(en, fr), Val::Auto))
                            .entry::<Node>()
                            .and_modify(|mut node| node.flex_grow = 1.0);
                    }
                });
                panel.spawn((
                    Rows,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        min_height: Val::Px(0.0),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ));
                panel.spawn((
                    Hint,
                    ui::label("", 13.0, 400, SOFT),
                    Node {
                        min_height: Val::Px(18.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
            });
        });
}

/// The rows of the page shown.
fn fill(
    mut commands: Commands,
    settings: Res<Settings>,
    mut rows: Query<(Entity, &mut ScrollPosition), With<Rows>>,
    mut filled: Local<Option<(Entity, Tab)>>,
) {
    let Ok((list, mut scrolled)) = rows.single_mut() else {
        *filled = None;
        return;
    };
    if *filled == Some((list, settings.tab)) {
        return;
    }
    *filled = Some((list, settings.tab));
    *scrolled = ScrollPosition::default();
    commands
        .entity(list)
        .despawn_related::<Children>()
        .with_children(|list| {
            for spec in SPECS
                .iter()
                .filter(|s| s.tab == settings.tab && s.offered())
            {
                list.spawn((
                    About(spec.param),
                    Interaction::default(),
                    Lights(Color::NONE, REST),
                    BackgroundColor(Color::NONE),
                    Node {
                        height: Val::Px(34.0),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        padding: UiRect::horizontal(Val::Px(10.0)),
                        border_radius: ui::corners(8.0),
                        ..default()
                    },
                ))
                .with_children(|row| {
                    row.spawn((
                        ui::label(t(spec.name.0, spec.name.1), 15.0, 500, BRIGHT),
                        Node {
                            flex_grow: 1.0,
                            ..default()
                        },
                    ));
                    row.spawn(small_button(Does::Step(spec.param, -1), "‹", Val::Px(34.0)))
                        .insert(About(spec.param));
                    row.spawn(Node {
                        width: Val::Px(196.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(3.0),
                        ..default()
                    })
                    .with_children(|middle| {
                        middle.spawn((
                            Value(spec.param),
                            ui::label("", 14.0, 600, ACCENT),
                            TextLayout::no_wrap(),
                        ));
                        middle
                            .spawn(Node {
                                width: Val::Px(150.0),
                                height: Val::Px(3.0),
                                column_gap: Val::Px(2.0),
                                ..default()
                            })
                            .with_children(|dots| {
                                for k in 0..spec.choices.len() {
                                    dots.spawn((
                                        Dot(spec.param, k),
                                        BackgroundColor(ACCENT.with_alpha(0.15)),
                                        Node {
                                            flex_grow: 1.0,
                                            height: Val::Percent(100.0),
                                            ..default()
                                        },
                                    ));
                                }
                            });
                    });
                    row.spawn(small_button(Does::Step(spec.param, 1), "›", Val::Px(34.0)))
                        .insert(About(spec.param));
                });
            }
        });
}

#[allow(clippy::type_complexity)]
fn show(
    settings: Res<Settings>,
    graphics: Res<Graphics>,
    mut values: Query<(&Value, &mut Text), Without<Hint>>,
    mut dots: Query<(&Dot, &mut BackgroundColor)>,
    mut buttons: Query<(&Does, &mut Lights)>,
    about: Query<(&Interaction, &About)>,
    mut hints: Query<&mut Text, With<Hint>>,
) {
    if !settings.open {
        return;
    }
    for (value, mut text) in &mut values {
        let (en, fr) = SPECS[value.0 as usize].choices[graphics.get(value.0)];
        ui::set_text(&mut text, t(en, fr));
    }
    for (dot, mut color) in &mut dots {
        let here = graphics.get(dot.0) == dot.1;
        color.set_if_neq(BackgroundColor(ACCENT.with_alpha(if here {
            1.0
        } else {
            0.16
        })));
    }
    let preset = graphics.preset();
    for (does, mut lights) in &mut buttons {
        let on = match does {
            Does::Page(tab) => *tab == settings.tab,
            Does::Preset(k) => preset == Some(*k),
            _ => continue,
        };
        lights.set_if_neq(if on {
            Lights(ON, ON)
        } else {
            Lights(REST, LIT)
        });
    }
    let under = about.iter().find(|(i, _)| **i != Interaction::None);
    if let Ok(mut hint) = hints.single_mut() {
        let words = match under {
            Some((_, about)) => {
                let (en, fr) = SPECS[about.0 as usize].hint;
                t(en, fr)
            }
            None => t(
                "Everything is applied at once, and kept.",
                "Tout s'applique aussitôt, et se garde.",
            ),
        };
        ui::set_text(&mut hint, words);
    }
}

/// The wheel goes through the rows that do not fit.
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut rows: Query<(&mut ScrollPosition, &ComputedNode), With<Rows>>,
) {
    if wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut rows {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 36.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
    }
}
