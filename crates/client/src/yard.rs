//! One's own ship, drawn at random ([`mmo_protocol::shipyard`]): on foot beside it before its
//! first flight, a card offers another, or only another model or other colours; taking off keeps
//! it. Lost far from it, another can be made where one stands, to be drawn the same way.

use bevy::prelude::*;
use mmo_protocol::nav::Frame;
use mmo_protocol::procgen::Rng;
use mmo_protocol::shipyard::{self, Design, LIVERIES, MODELS};
use mmo_protocol::{ClientMessage, ShipPlace, rules};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Ship};
use crate::ui::{self, BRIGHT, Lights, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub struct YardPlugin;

impl Plugin for YardPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn_card)
            .add_systems(
                Update,
                (flown, look, ask, show)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How near one's ship the card is there, metres.
const NEAR: f32 = 24.0;
/// How long the first press waits for the second, when a ship is to be made anew, seconds.
const SURE: f64 = 6.0;

/// What the card offers now.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Offer {
    #[default]
    Nothing,
    /// Their ship drawn otherwise: what it is.
    Draw(Design),
    /// A ship made here, theirs being far.
    Make,
}

#[derive(Resource, Default)]
struct Yard {
    offer: Offer,
    /// The designs left behind, to go back to.
    before: Vec<Design>,
    /// Until when a second press makes the ship.
    sure: f64,
    /// Not before then is anything asked again.
    after: f64,
}

#[derive(Component)]
struct Card;

#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Kicker,
    Title,
    Words,
}

/// What a button (or its key) does.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Does {
    Any,
    Model,
    Colours,
    Back,
}

impl Does {
    const ALL: [(Does, KeyCode, &'static str); 4] = [
        (Does::Any, KeyCode::KeyR, "R"),
        (Does::Model, KeyCode::KeyT, "T"),
        (Does::Colours, KeyCode::KeyG, "G"),
        (Does::Back, KeyCode::KeyY, "Y"),
    ];
}

#[derive(Component)]
struct Words(Does);

fn spawn_card(mut commands: Commands) {
    commands.insert_resource(Yard::default());
    commands
        .spawn((
            InGame,
            Card,
            Visibility::Hidden,
            // (So that a click on it is not one in the game.)
            Interaction::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                top: Val::Px(if crate::touch::on() { 60.0 } else { 150.0 }),
                width: Val::Px(if crate::touch::on() { 344.0 } else { 320.0 }),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                ..ui::panel(UiRect::all(Val::Px(14.0)))
            },
            ui::paper(WARM),
        ))
        .with_children(|card| {
            card.spawn((Line::Kicker, ui::kicker("", WARM)));
            card.spawn((Line::Title, ui::label("", 20.0, 700, BRIGHT)));
            card.spawn((Line::Words, ui::label("", 13.0, 400, SOFT)));
            // Two by two on a small screen, over the thumb's circle.
            let small = crate::touch::on();
            let mut rows = card.spawn(Node {
                flex_direction: if small {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                flex_wrap: if small {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                },
                row_gap: Val::Px(7.0),
                column_gap: Val::Px(7.0),
                ..default()
            });
            for (does, _, key) in Does::ALL {
                let rest = ui::REST;
                rows.with_child((
                    does,
                    Button,
                    Lights(rest, ui::LIT),
                    BackgroundColor(rest),
                    BorderColor::all(Color::NONE),
                    Node {
                        height: Val::Px(if small { 44.0 } else { 36.0 }),
                        min_width: if small { Val::Px(152.0) } else { Val::Auto },
                        flex_grow: if small { 1.0 } else { 0.0 },
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        padding: UiRect::horizontal(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: ui::corners(9.0),
                        ..default()
                    },
                    children![
                        ui::small_key(key),
                        (
                            Words(does),
                            ui::label("", if small { 13.0 } else { 14.0 }, 600, BRIGHT),
                        ),
                    ],
                ));
            }
        });
}

/// Out of the hangar, or off a world's ground, a ship is as it is.
fn flown(mut ships: Query<(&mut Ship, &Transform)>) {
    for (mut ship, at) in &mut ships {
        if !ship.fresh {
            continue;
        }
        let home = match ship.frame {
            Frame::Station => rules::in_hangar(at.translation.to_array()),
            Frame::Ground { .. } => true,
            _ => ship.pilot.is_none(),
        };
        if ship.warp.is_some() || (ship.pilot.is_some() && !home) {
            ship.fresh = false;
        }
    }
}

/// What is to be offered to the player where they are.
#[allow(clippy::too_many_arguments)]
fn look(
    session: Res<Session>,
    helm: Option<Res<Helm>>,
    compas: Option<Res<crate::compas::Compas>>,
    pause: Res<crate::pause::Pause>,
    places: Res<crate::travel::NavPanel>,
    journal: Option<Res<crate::journal::Journal>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    ships: Query<(&Ship, &Transform)>,
    mut yard: ResMut<Yard>,
) {
    let busy = helm.is_none_or(|h| h.ship.is_some())
        || compas.is_some_and(|c| c.active)
        || pause.open
        || places.open
        || journal.is_some_and(|j| j.open);
    let own = ships
        .iter()
        .find(|(s, _)| s.starter && s.owner == session.name);
    let offer = match (players.single(), own) {
        (Ok((at, footing)), Some((ship, there))) if !busy && ship.pilot.is_none() => {
            let place = ShipPlace {
                position: there.translation.to_array(),
                rotation: there.rotation.to_array(),
                frame: ship.frame,
            };
            let near = footing.frame == ship.frame
                && at.translation.distance(there.translation) < NEAR.max(ship.extent + 10.0);
            if shipyard::lost(footing.frame, at.translation.to_array(), &place) {
                Offer::Make
            } else if let Some(design) = ship.design.filter(|_| near && ship.fresh) {
                Offer::Draw(design)
            } else {
                Offer::Nothing
            }
        }
        _ => Offer::Nothing,
    };
    if yard.offer != offer {
        yard.offer = offer;
    }
}

/// Another design, as asked.
fn other(does: Does, now: Design, dice: u64) -> Design {
    let any = Design::random(dice);
    match does {
        // (Never the same model twice running.)
        Does::Any if any.model == now.model => Design {
            model: (any.model + 1 + (dice % (MODELS.len() as u64 - 1)) as u8) % MODELS.len() as u8,
            ..any
        },
        Does::Any | Does::Back => any,
        Does::Model => Design {
            model: (now.model + 1) % MODELS.len() as u8,
            livery: now.livery,
            seed: any.seed,
        },
        Does::Colours => Design {
            livery: (now.livery + 1) % LIVERIES,
            ..now
        },
    }
}

fn ask(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    session: Res<Session>,
    mut yard: ResMut<Yard>,
    mut dice: Local<Option<Rng>>,
) {
    if yard.offer == Offer::Nothing {
        return;
    }
    let clicked = pressed
        .iter()
        .find(|(i, _)| **i == Interaction::Pressed)
        .map(|(_, does)| *does);
    let typed = Does::ALL
        .iter()
        .find(|(_, key, _)| keys.just_pressed(*key))
        .map(|(does, ..)| *does);
    let now = time.elapsed_secs_f64();
    let (Some(does), Some(connection)) = (clicked.or(typed), &connection) else {
        return;
    };
    if now < yard.after {
        return;
    }
    let dice = dice
        .get_or_insert_with(|| Rng::new(session.universe_time(&time).to_bits()))
        .next_u64();
    match yard.offer {
        Offer::Nothing => {}
        Offer::Draw(design) => {
            let wanted = if does == Does::Back {
                let Some(before) = yard.before.pop() else {
                    return;
                };
                before
            } else {
                yard.before.push(design);
                other(does, design, dice)
            };
            yard.after = now + 0.35;
            connection.send(ClientMessage::Redraw { design: wanted });
        }
        Offer::Make if does == Does::Any => {
            if now < yard.sure {
                yard.sure = 0.0;
                yard.after = now + 2.0;
                yard.before.clear();
                connection.send(ClientMessage::Rebuild {
                    design: Design::random(dice),
                });
            } else {
                yard.sure = now + SURE;
            }
        }
        Offer::Make => {}
    }
}

#[allow(clippy::type_complexity)]
fn show(
    time: Res<Time>,
    yard: Res<Yard>,
    mut cards: Query<&mut Visibility, With<Card>>,
    mut lines: Query<(&Line, &mut Text), Without<Words>>,
    mut words: Query<(&Words, &mut Text), Without<Line>>,
    mut buttons: Query<(&Does, &mut Node)>,
) {
    let Ok(mut seen) = cards.single_mut() else {
        return;
    };
    seen.set_if_neq(ui::shown(yard.offer != Offer::Nothing));
    let sure = time.elapsed_secs_f64() < yard.sure;
    let (kicker, title, about) = match yard.offer {
        Offer::Nothing => return,
        Offer::Draw(design) => (
            t("YOUR SHIP", "VOTRE VAISSEAU"),
            format!(
                "{}  ·  {}",
                design.model_name(french()),
                design.livery_name(french())
            ),
            t(
                "Drawn at random, just for you. Change it as much as you like now: once you \
                 take off, you keep it.",
                "Tiré au hasard, rien que pour vous. Changez-en autant que vous voulez \
                 maintenant : au premier décollage, vous le gardez.",
            ),
        ),
        Offer::Make => (
            t("FAR FROM YOUR SHIP", "LOIN DE VOTRE VAISSEAU"),
            t("Have a ship made here", "Faire construire un vaisseau ici").to_string(),
            if sure {
                t(
                    "Sure? Your other ship will be recycled, and the ore in its hold lost.",
                    "Certain ? Votre autre vaisseau sera recyclé, et le minerai de sa soute perdu.",
                )
            } else {
                t(
                    "It replaces the one left behind. You then choose its model and colours.",
                    "Il remplace celui laissé au loin. Vous choisissez ensuite son modèle et ses \
                     couleurs.",
                )
            },
        ),
    };
    for (line, mut text) in &mut lines {
        let said = match line {
            Line::Kicker => kicker,
            Line::Title => &title,
            Line::Words => about,
        };
        ui::set_text(&mut text, said);
    }
    let making = yard.offer == Offer::Make;
    for (Words(does), mut text) in &mut words {
        let said = match does {
            Does::Any if making && sure => t("Yes, make it", "Oui, construire"),
            Does::Any if making => t("Make a ship", "Construire un vaisseau"),
            Does::Any => t("Another at random", "Un autre au hasard"),
            Does::Model => t("Next model", "Modèle suivant"),
            Does::Colours => t("Other colours", "Autres couleurs"),
            Does::Back => t("Back to the one before", "Revenir au précédent"),
        };
        ui::set_text(&mut text, said);
    }
    for (does, mut node) in &mut buttons {
        let there = match does {
            Does::Any => true,
            Does::Back => !making && !yard.before.is_empty(),
            _ => !making,
        };
        let display = if there { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_changes_and_nothing_else() {
        let now = Design {
            model: 13,
            livery: LIVERIES - 1,
            seed: 4,
        };
        for dice in 0..200 {
            let any = other(Does::Any, now, dice);
            assert!(any.is_sane() && any.model != now.model);
        }
        let model = other(Does::Model, now, 3);
        assert_eq!((model.model, model.livery), (0, now.livery));
        let colours = other(Does::Colours, now, 3);
        assert_eq!((colours.model, colours.livery, colours.seed), (13, 0, 4));
    }
}
