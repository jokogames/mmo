//! The lifts of the giant station: E beside one opens its panel, where one picks a building, a
//! storey, a terrace or a skyway, or the deck. The server takes the player there.

use bevy::prelude::*;
use mmo_protocol::city::{self, Stop, buildings, deck_lifts, terraces};
use mmo_protocol::nav::Frame;
use mmo_protocol::{ClientMessage, ServerMessage};

use super::halls::Halls;
use crate::InGame;
use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player};
use crate::ship::Helm;
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, Lights, SOFT, WARM};

/// Within this of a lift, one can call it (the server allows a little more).
const CALL: f32 = 3.2;
/// Rows of a page of the list.
const PAGE: usize = 11;

#[derive(Resource, Default)]
pub struct Lift {
    pub open: bool,
    /// The lift beside the player, on foot.
    pub near: Option<Stop>,
    page: usize,
    /// The building picked, and the storey.
    building: usize,
    storey: u16,
    drawn: Option<(usize, usize, u16)>,
    news: Vec<mmo_protocol::Place>,
    /// Until when the way there is hidden (elapsed seconds).
    veil: f64,
}

impl Lift {
    pub fn said(&mut self, message: ServerMessage) {
        if let ServerMessage::Lifted { place } = message {
            self.news.push(place);
        }
    }
}

#[derive(Component)]
pub struct Root;

#[derive(Component)]
pub struct Veil;

#[derive(Component, Clone, Copy)]
pub enum Does {
    Building(usize),
    Page(i32),
    Storey(i32),
    Go(Stop),
}

/// What the list has: the deck, then every building, then what is outside.
fn rows() -> usize {
    deck_lifts().len() + buildings().len() + terraces().len()
}

fn row(i: usize) -> (String, Does) {
    let (decks, inside) = (deck_lifts().len(), buildings().len());
    if i < decks {
        let name = if i == 0 {
            t("Deck: the spaceport", "Pont : le spatioport")
        } else {
            t("Deck: the inner station", "Pont : le cœur de la station")
        };
        return (name.into(), Does::Go(Stop::Deck(i as u8)));
    }
    if i < decks + inside {
        let b = &buildings()[i - decks];
        let name = if french() { &b.fr } else { &b.en };
        return (
            format!("{name}  ·  {} {}", b.storeys, t("floors", "étages")),
            Does::Building(i - decks),
        );
    }
    let terrace = &terraces()[i - decks - inside];
    let name = if french() { &terrace.fr } else { &terrace.en };
    (
        name.clone(),
        Does::Go(Stop::Terrace((i - decks - inside) as u16)),
    )
}

/// E beside a lift opens its panel; walking away closes it.
#[allow(clippy::too_many_arguments)]
pub fn call(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::typing::Typing>,
    helm: Option<Res<Helm>>,
    compas: Option<Res<crate::compas::Compas>>,
    mut lift: ResMut<Lift>,
    players: Query<(&Transform, &Footing), With<Player>>,
) {
    let free = helm.is_none_or(|h| h.ship.is_none()) && !compas.is_some_and(|c| c.active);
    let near = players
        .single()
        .ok()
        .filter(|(_, footing)| free && footing.frame == Frame::Station)
        .and_then(|(at, _)| {
            let at = at.translation;
            let (stop, lift) = city::lift_near(at.to_array())?;
            ((lift[0] - at.x).hypot(lift[2] - at.z) < CALL).then_some(stop)
        });
    if lift.near != near {
        if let Some(Stop::Storey { building, storey }) = near {
            lift.building = building as usize;
            lift.storey = storey;
            lift.page = (deck_lifts().len() + building as usize) / PAGE;
        }
        lift.near = near;
    }
    if lift.near.is_none() {
        if lift.open {
            lift.open = false;
        }
    } else if keys.just_pressed(KeyCode::KeyE) && typing.0.is_none() {
        lift.open = !lift.open;
    } else if lift.open && keys.just_pressed(KeyCode::Escape) {
        lift.open = false;
    }
}

pub fn click(
    pressed: Query<(&Interaction, &Does), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    mut lift: ResMut<Lift>,
) {
    let Some((_, does)) = pressed.iter().find(|(i, _)| **i == Interaction::Pressed) else {
        return;
    };
    match *does {
        Does::Building(i) => {
            lift.building = i;
            // By the middle, from where one goes either way.
            lift.storey = buildings()[i].storeys / 2;
        }
        Does::Page(step) => {
            let pages = rows().div_ceil(PAGE) as i32;
            lift.page = (lift.page as i32 + step).rem_euclid(pages) as usize;
        }
        Does::Storey(step) => {
            let top = i32::from(buildings()[lift.building].storeys) - 1;
            lift.storey = (i32::from(lift.storey) + step).clamp(0, top) as u16;
        }
        Does::Go(to) => {
            lift.open = false;
            if let Some(connection) = &connection {
                connection.send(ClientMessage::Lift { to });
            }
        }
    }
}

/// The server took the player there: they stand before the lift's door.
pub fn arrive(
    time: Res<Time>,
    mut lift: ResMut<Lift>,
    rig: Option<ResMut<CameraRig>>,
    mut players: Query<(&mut Player, &mut Transform)>,
    outside: Query<(&crate::voxel::Solid, &ChildOf)>,
    all: Query<(), With<super::outside::Outside>>,
) {
    if lift.news.is_empty() {
        return;
    }
    let place = lift.news.pop();
    lift.news.clear();
    let (Some(place), Some(mut rig), Ok((mut player, mut at))) = (place, rig, players.single_mut())
    else {
        return;
    };
    let mut to = Vec3::from(place.position);
    if !super::halls::within(to) {
        // On the ground of a terrace.
        let low = outside
            .iter()
            .filter(|(_, of)| all.contains(of.parent()))
            .filter_map(|(solid, _)| {
                solid
                    .grid
                    .floor_under(to.xz() - 0.3, to.xz() + 0.3, to.y + 0.5, to.y - 14.0)
            })
            .reduce(f32::max);
        to.y = low.unwrap_or(to.y);
    }
    at.translation = to;
    player.velocity = Vec3::ZERO;
    player.heading = place.heading;
    rig.yaw = place.heading;
    rig.pitch = 0.0;
    lift.veil = time.elapsed_secs_f64() + 0.35;
}

/// A dark veil while the place one comes to is made.
pub fn veil(
    mut commands: Commands,
    time: Res<Time>,
    halls: Res<Halls>,
    mut lift: ResMut<Lift>,
    players: Query<(&Transform, &Footing), With<Player>>,
    mut veils: Query<(Entity, &mut BackgroundColor), With<Veil>>,
) {
    let now = time.elapsed_secs_f64();
    if players
        .single()
        .is_ok_and(|(at, footing)| footing.frame == Frame::Station && halls.awaited(at.translation))
    {
        lift.veil = now + 0.35;
    }
    let left = ((lift.veil - now) / 0.3).clamp(0.0, 1.0) as f32;
    let dark = Color::srgba(0.0, 0.004, 0.01, left);
    match veils.single_mut() {
        Ok((entity, _)) if left <= 0.0 => commands.entity(entity).despawn(),
        Ok((_, mut color)) => color.0 = dark,
        Err(_) if left > 0.0 => {
            commands.spawn((
                InGame,
                Veil,
                GlobalZIndex(5),
                BackgroundColor(dark),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
        }
        Err(_) => {}
    }
}

fn button(does: Does, picked: bool) -> impl Bundle {
    let rest = Color::srgba(0.72, 0.88, 1.0, if picked { 0.2 } else { 0.06 });
    (
        does,
        Button,
        Lights(rest, Color::srgba(0.07, 0.5, 0.66, 0.85)),
        BackgroundColor(rest),
    )
}

fn row_node() -> Node {
    Node {
        height: Val::Px(31.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        padding: UiRect::horizontal(Val::Px(11.0)),
        border_radius: ui::corners(8.0),
        ..default()
    }
}

pub fn build(
    mut commands: Commands,
    icons: Res<Icons>,
    mut lift: ResMut<Lift>,
    roots: Query<Entity, With<Root>>,
) {
    let wanted = lift.open.then_some((lift.page, lift.building, lift.storey));
    if lift.drawn == wanted && roots.is_empty() == wanted.is_none() {
        return;
    }
    lift.drawn = wanted;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some((page, building, storey)) = wanted else {
        return;
    };
    commands
        .spawn((
            Root,
            InGame,
            GlobalZIndex(20),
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
                ui::paper(ACCENT),
                Node {
                    width: Val::Px(440.0),
                    max_width: Val::Percent(96.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    ..ui::panel(UiRect::all(Val::Px(18.0)))
                },
            ))
            .with_children(|panel| panel_of(panel, &icons, page, building, storey));
        });
}

fn panel_of(
    panel: &mut ChildSpawnerCommands,
    icons: &Icons,
    page: usize,
    building: usize,
    storey: u16,
) {
    let pages = rows().div_ceil(PAGE);
    panel.spawn(ui::label(t("Lift", "Ascenseur"), 21.0, 700, BRIGHT));
    panel.spawn(ui::label(
        t(
            "Everything in the station can be visited.",
            "Toute la station se visite.",
        ),
        13.0,
        400,
        SOFT,
    ));
    for i in (page * PAGE..rows()).take(PAGE) {
        let (name, does) = row(i);
        let picked = matches!(does, Does::Building(b) if b == building);
        panel.spawn((
            button(does, picked),
            Node {
                justify_content: JustifyContent::Start,
                ..row_node()
            },
            children![ui::label(name, 14.0, 500, BRIGHT)],
        ));
    }
    let line = || Node {
        column_gap: Val::Px(6.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        margin: UiRect::top(Val::Px(6.0)),
        ..default()
    };
    panel.spawn(line()).with_children(|line| {
        line.spawn((
            button(Does::Page(-1), false),
            row_node(),
            children![ui::label("‹", 18.0, 700, BRIGHT)],
        ));
        line.spawn(ui::label(
            format!("{} / {pages}", page + 1),
            13.0,
            500,
            SOFT,
        ));
        line.spawn((
            button(Does::Page(1), false),
            row_node(),
            children![ui::label("›", 18.0, 700, BRIGHT)],
        ));
    });
    let b = &buildings()[building];
    let name = if french() { &b.fr } else { &b.en };
    panel.spawn(ui::label(name.clone(), 16.0, 700, BRIGHT));
    panel.spawn(line()).with_children(|line| {
        for step in [-100, -10, -1, 0, 1, 10, 100] {
            if step == 0 {
                let floor = format!("{} {}", t("Floor", "Étage"), storey + 1);
                line.spawn(ui::label(floor, 15.0, 700, BRIGHT));
                continue;
            }
            line.spawn((
                button(Does::Storey(step), false),
                row_node(),
                children![ui::label(format!("{step:+}"), 13.0, 600, BRIGHT)],
            ));
        }
    });
    let to = Stop::Storey {
        building: building as u16,
        storey,
    };
    panel.spawn((
        button(Does::Go(to), true),
        Node {
            column_gap: Val::Px(10.0),
            margin: UiRect::top(Val::Px(6.0)),
            ..row_node()
        },
        children![
            ui::icon(icons, Icon::Arrow, 17.0, WARM),
            ui::label(
                t("Go to this floor", "Aller à cet étage"),
                15.0,
                700,
                BRIGHT
            ),
        ],
    ));
}

/// Its state is of one game only.
pub fn forget(mut lift: ResMut<Lift>) {
    *lift = Lift::default();
}
