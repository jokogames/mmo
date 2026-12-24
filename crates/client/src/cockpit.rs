//! What a pilot reads: the speed, the boost and the hold at the bottom of the screen, what the
//! ship is doing over them; at the top, while the autopilot goes somewhere, where to and how far
//! there is still to go. And on foot, what the key E does here.

use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::nav::{Frame, Way};
use mmo_protocol::rules;

use crate::lang::{french, t};
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, Origin, distance_live, distance_text, speed_parts};
use crate::trail::Trail;
use crate::travel::{Autopilot, Passage};
use crate::ui::{
    self, ACCENT, BRIGHT, GO, Gauge, Icon, Icons, SOFT, WARM, floating, icon, key, kicker, label,
    panel, paper, set_text, shown,
};
use crate::{InGame, Screen, Session};

pub struct CockpitPlugin;

impl Plugin for CockpitPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), spawn)
            .add_systems(
                Update,
                (instruments, voyage, prompt).run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Component)]
struct Cockpit;
#[derive(Component)]
struct BoostGauge;
#[derive(Component)]
struct HoldGauge;
#[derive(Component)]
struct VoyagePanel;
#[derive(Component)]
struct VoyageGauge;
/// "X: stop", while it can be.
#[derive(Component)]
struct StopHint;
#[derive(Component)]
struct PromptPanel;
#[derive(Component)]
struct PromptKey;

/// The texts that change, by what they say.
#[derive(Component, Clone, Copy, PartialEq)]
enum Says {
    Speed,
    Unit,
    Hold,
    State,
    Doing,
    Destination,
    Left,
    Arrival,
    Prompt,
}

fn across(top: Val, bottom: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        top,
        bottom,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(8.0),
        ..default()
    }
}

fn line(justify: JustifyContent) -> Node {
    Node {
        width: Val::Percent(100.0),
        align_items: AlignItems::Center,
        justify_content: justify,
        column_gap: Val::Px(8.0),
        ..default()
    }
}

fn spawn(mut commands: Commands, icons: Res<Icons>) {
    commands
        .spawn((
            InGame,
            Cockpit,
            Visibility::Hidden,
            Pickable::IGNORE,
            across(Val::Auto, Val::Px(16.0)),
        ))
        .with_children(|bottom| {
            bottom.spawn((Says::State, floating("", 15.0, 600, BRIGHT)));
            bottom
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(20.0),
                        ..panel(UiRect::axes(Val::Px(20.0), Val::Px(9.0)))
                    },
                    paper(ACCENT),
                ))
                .with_children(|desk| {
                    let side = Node {
                        width: Val::Px(if crate::touch::on() { 114.0 } else { 148.0 }),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(7.0),
                        ..default()
                    };
                    desk.spawn(side.clone()).with_children(|left| {
                        left.spawn((
                            line(JustifyContent::FlexStart),
                            children![
                                icon(&icons, Icon::Bolt, 17.0, ACCENT),
                                kicker("BOOST", SOFT),
                            ],
                        ));
                        ui::gauge(left, BoostGauge, ACCENT, 12);
                    });
                    desk.spawn((
                        Node {
                            width: Val::Px(132.0),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        children![
                            (
                                Says::Speed,
                                label("", 36.0, 700, BRIGHT),
                                TextLayout::no_wrap(),
                                bevy::text::LineHeight::RelativeToFont(1.0),
                            ),
                            (Says::Unit, kicker("", SOFT)),
                        ],
                    ));
                    desk.spawn(side).with_children(|right| {
                        right.spawn((
                            line(JustifyContent::FlexStart),
                            children![
                                icon(&icons, Icon::Cargo, 17.0, WARM),
                                kicker(t("HOLD", "SOUTE"), SOFT),
                                (
                                    Says::Hold,
                                    label("", 12.0, 700, BRIGHT),
                                    TextLayout::no_wrap(),
                                    Node {
                                        margin: UiRect::left(Val::Auto),
                                        ..default()
                                    },
                                ),
                            ],
                        ));
                        ui::gauge(right, HoldGauge, WARM, 12);
                    });
                });
        });
    // Where the autopilot goes.
    let size = if crate::touch::on() { 17.0 } else { 21.0 };
    commands
        .spawn((
            InGame,
            VoyagePanel,
            Visibility::Hidden,
            Pickable::IGNORE,
            across(Val::Px(16.0), Val::Auto),
        ))
        .with_children(|top| {
            top.spawn((
                Node {
                    width: Val::Px(if crate::touch::on() { 330.0 } else { 430.0 }),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..panel(UiRect::axes(Val::Px(18.0), Val::Px(11.0)))
                },
                paper(ACCENT),
            ))
            .with_children(|card| {
                card.spawn((
                    line(JustifyContent::SpaceBetween),
                    children![
                        (Says::Doing, kicker("", ACCENT)),
                        (Says::Arrival, label("", 13.0, 600, SOFT)),
                    ],
                ));
                card.spawn((
                    line(JustifyContent::SpaceBetween),
                    children![
                        (
                            Says::Destination,
                            label("", size, 700, BRIGHT),
                            TextLayout::no_wrap(),
                        ),
                        (
                            Says::Left,
                            label("", size, 700, ACCENT),
                            TextLayout::no_wrap(),
                        ),
                    ],
                ));
                ui::gauge(card, VoyageGauge, ACCENT, 48);
                // A thumb has its own round button for it.
                if !crate::touch::on() {
                    card.spawn((
                        StopHint,
                        line(JustifyContent::FlexEnd),
                        children![key("X"), label(t("Stop", "Arrêter"), 13.0, 500, SOFT)],
                    ));
                }
            });
        });
    // What can be done here, and what is said to the player.
    commands.spawn((
        InGame,
        Pickable::IGNORE,
        across(
            Val::Auto,
            Val::Px(if crate::touch::on() { 112.0 } else { 168.0 }),
        ),
        children![(
            PromptPanel,
            Visibility::Hidden,
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(11.0),
                ..panel(UiRect::axes(Val::Px(15.0), Val::Px(8.0)))
            },
            paper(GO),
            children![
                (
                    PromptKey,
                    ui::Asks(KeyCode::KeyE),
                    Visibility::Inherited,
                    key("E")
                ),
                (Says::Prompt, label("", 16.0, 600, BRIGHT)),
            ],
        )],
    ));
}

fn say(texts: &mut Query<(&Says, &mut Text)>, what: Says, said: &str) {
    for (says, mut text) in texts.iter_mut() {
        if *says == what {
            set_text(&mut text, said);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn instruments(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    helm: Option<Res<Helm>>,
    passage: Res<Passage>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    mut roots: Query<&mut Visibility, With<Cockpit>>,
    mut texts: Query<(&Says, &mut Text)>,
    mut boosts: Query<&mut Gauge, (With<BoostGauge>, Without<HoldGauge>)>,
    mut holds: Query<&mut Gauge, With<HoldGauge>>,
) {
    let Ok(mut seen) = roots.single_mut() else {
        return;
    };
    let (Some(helm), Ok((ship, at))) = (helm.filter(|h| h.ship.is_some()), flown.single()) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    let now = time.elapsed_secs_f64();
    let universe = session.universe_time(&time);
    let speed = match ship.warp {
        Some(w) => {
            let at = |t: f64| DVec3::from_array(cosmos.nav.warp_pose(&w, t).0);
            match w.way {
                Way::Boost => (at(universe + 0.1) - at(universe)).length() * 10.0,
                // Against the ground, not the star.
                _ => {
                    let high = |t: f64| cosmos.nav.altitude(&w, t).unwrap_or(0.0);
                    (high(universe + 0.1) - high(universe)).abs() * 10.0
                }
            }
        }
        None => f64::from(helm.velocity.length()),
    };
    let (number, unit) = speed_parts(speed);
    say(&mut texts, Says::Speed, &number);
    say(&mut texts, Says::Unit, unit);
    say(
        &mut texts,
        Says::Hold,
        &format!("{} / {}", ship.hold, rules::HOLD),
    );
    if let Ok(mut gauge) = boosts.single_mut() {
        let share = helm.boost.share();
        Gauge::show(&mut gauge, share, if share < 0.25 { WARM } else { ACCENT });
    }
    if let Ok(mut gauge) = holds.single_mut() {
        let full = ship.hold >= rules::HOLD;
        let share = ship.hold as f32 / rules::HOLD as f32;
        Gauge::show(&mut gauge, share, if full { GO } else { WARM });
    }
    let rock = crate::ship::rock_in(ship.frame)
        .filter(|_| ship.warp.is_none())
        .map(|(middle, radius)| at.translation.distance(middle) - radius);
    let home = ship.frame == mmo_protocol::nav::Frame::Station;
    let state = if passage.holds(now) {
        t("Through the portal", "Passage du portail").to_string()
    } else if helm.launching() > 0 {
        t("Leaving the hangar", "Sortie du hangar").to_string()
    } else if rock.is_none_or(|far| !home && far > 1_500.0) {
        String::new()
    } else if ship.hold >= rules::HOLD {
        t(
            "Hold full: back to the hangar",
            "Soute pleine : retour au hangar",
        )
        .to_string()
    } else if helm.mining {
        t("Mining", "Minage en cours").to_string()
    } else if rock.is_some_and(|far| far <= rules::MINING_RANGE) {
        if crate::touch::on() {
            t(
                "Keep a thumb on Laser to mine",
                "Gardez le pouce sur Laser pour miner",
            )
        } else {
            t(
                "Hold the left button to mine",
                "Maintenez le clic gauche pour miner",
            )
        }
        .to_string()
    } else {
        match rock.filter(|far| *far < 4_000.0) {
            Some(far) => format!(
                "{} {}",
                t("Ore at", "Minerai à"),
                distance_text(f64::from(far.max(0.0)))
            ),
            None => String::new(),
        }
    };
    say(&mut texts, Says::State, &state);
}

/// Where to, how far there is still to go (from where the ship is at this very moment, so that it
/// runs down all along the ultra-boost), and when it is there.
#[allow(clippy::too_many_arguments)]
fn voyage(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    autopilot: Res<Autopilot>,
    trail: Res<Trail>,
    flown: Query<(&Ship, &GlobalTransform), With<Helmed>>,
    places: Query<(&Ship, &Transform), With<Helmed>>,
    mut panels: Query<&mut Visibility, (With<VoyagePanel>, Without<StopHint>)>,
    mut hints: Query<&mut Visibility, With<StopHint>>,
    mut gauges: Query<&mut Gauge, With<VoyageGauge>>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let (Ok(mut seen), Ok(mut gauge)) = (panels.single_mut(), gauges.single_mut()) else {
        return;
    };
    let universe = session.universe_time(&time);
    let flown = flown.single().ok();
    let flown_at = places.single().ok();
    let warp = flown.and_then(|(ship, _)| ship.warp);
    let held = warp.is_some_and(|w| !cosmos.nav.may_stop(&w, universe));
    for mut hint in &mut hints {
        hint.set_if_neq(match held {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
    }
    if flown.is_none() && autopilot.on_foot() {
        // On foot to one's ship, the trip ahead.
        seen.set_if_neq(Visibility::Inherited);
        let beacon = autopilot.target.and_then(|to| cosmos.nav.beacon(to));
        let left = trail
            .left
            .map_or(String::new(), |d| distance_text(d.into()));
        say(&mut texts, Says::Doing, autopilot.doing());
        say(
            &mut texts,
            Says::Destination,
            match &autopilot.goal {
                Some(goal) => &goal.name,
                None => beacon.map_or("", |b| b.name(french())),
            },
        );
        say(&mut texts, Says::Left, &left);
        say(&mut texts, Says::Arrival, "");
        Gauge::show(&mut gauge, 0.0, ACCENT);
        return;
    }
    if let (Some((_, at)), Some(goal), None) = (flown_at, &autopilot.goal, warp) {
        // Straight to something near.
        seen.set_if_neq(Visibility::Inherited);
        let left = (at.translation.distance(goal.at) - goal.stop).max(0.0);
        say(&mut texts, Says::Doing, autopilot.doing());
        say(&mut texts, Says::Destination, &goal.name);
        say(&mut texts, Says::Left, &distance_text(left.into()));
        say(&mut texts, Says::Arrival, "");
        Gauge::show(&mut gauge, 0.0, ACCENT);
        return;
    }
    let to = warp.map(|w| w.to).or_else(|| autopilot.heading_to());
    let (Some((_, at)), Some(to)) = (flown, to) else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Inherited);
    let there = DVec3::from_array(cosmos.nav.beacon_world(to, universe));
    let name = cosmos.nav.beacon(to).map_or("", |b| b.name(french()));
    let doing = match warp {
        Some(w) => match (w.way, cosmos.nav.may_stop(&w, universe)) {
            (Way::Boost, _) => "ULTRA-BOOST",
            (_, false) => t("CROSSING THE ATMOSPHERE", "TRAVERSÉE DE L'ATMOSPHÈRE"),
            (Way::Land { .. }, _) => t("DOWN TO THE GROUND", "DESCENTE VERS LE SOL"),
            (Way::Climb { .. }, _) => t("BACK TO SPACE", "RETOUR DANS L'ESPACE"),
        },
        None => autopilot.doing(),
    };
    let (left, share, arrival) = match warp {
        Some(w) if w.way != Way::Boost => {
            let gone = (universe - w.start) / w.duration.max(1.0);
            let words = match w.way {
                Way::Land { .. } => t("above the ground", "au-dessus du sol"),
                _ => t("of altitude", "d'altitude"),
            };
            (
                cosmos.nav.altitude(&w, universe).unwrap_or(0.0),
                gone.clamp(0.0, 1.0),
                words.to_string(),
            )
        }
        Some(w) => {
            let (here, _) = cosmos.nav.warp_position(&w, universe);
            let left = (there - DVec3::from_array(here)).length();
            let whole = cosmos
                .nav
                .warp_distance(w.from, w.from_position, w.to, universe);
            let seconds = (w.start + w.duration - universe).max(0.0);
            (
                left,
                1.0 - left / whole.max(1.0),
                format!("{} {seconds:.0} s", t("there in", "arrivée dans")),
            )
        }
        None => {
            let here = origin.0 + at.translation().as_dvec3();
            ((there - here).length(), 0.0, String::new())
        }
    };
    say(&mut texts, Says::Doing, doing);
    say(&mut texts, Says::Destination, name);
    say(&mut texts, Says::Left, &distance_live(left));
    say(&mut texts, Says::Arrival, &arrival);
    Gauge::show(&mut gauge, share as f32, ACCENT);
}

/// On foot near one's ship: what E does. And what was just said to the player.
#[allow(clippy::too_many_arguments)]
fn prompt(
    time: Res<Time>,
    session: Res<Session>,
    helm: Option<Res<Helm>>,
    (compas, activator): (Option<Res<crate::compas::Compas>>, Res<crate::logic::Aimed>),
    players: Query<(&Transform, &Footing), With<Player>>,
    ships: Query<(&Ship, &Transform), Without<Player>>,
    flown: Query<&Ship, With<Helmed>>,
    (context, lift): (
        Res<crate::context::Context>,
        Res<crate::station::lift::Lift>,
    ),
    mut panels: Query<&mut Visibility, (With<PromptPanel>, Without<PromptKey>)>,
    mut caps: Query<(&mut Visibility, &mut Node), With<PromptKey>>,
    mut texts: Query<(&Says, &mut Text)>,
) {
    let (Some(helm), Ok(mut seen), Ok((mut cap, mut cap_node))) =
        (helm, panels.single_mut(), caps.single_mut())
    else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let building = compas.is_some_and(|c| c.active);
    let mut usable = false;
    let mut line = String::new();
    if context.open.is_some() {
        // The menu of a right click opens over it, and would let it show through.
    } else if let Some((said, until)) = &helm.said
        && now < *until
    {
        line.clone_from(said);
    } else if helm.ship.is_some()
        && let Ok(ship) = flown.single()
        && matches!(ship.frame, Frame::Ground { .. })
        && ship.warp.is_none()
    {
        usable = true;
        line = t(
            "Step out  ·  Space: take off",
            "Descendre  ·  Espace : décoller",
        )
        .into();
    } else if lift.near.is_some() && !activator.0 {
        if !lift.open {
            usable = true;
            line = t("Lift: the whole station", "Ascenseur : toute la station").into();
        }
    } else if helm.ship.is_none()
        && !building
        && !activator.0
        && let Ok((body, footing)) = players.single()
        && let Some(ship) = crate::ship::in_reach(
            ships
                .iter()
                .filter(|(s, _)| s.frame == footing.frame && s.warp.is_none())
                .map(|(s, at)| (s, at.translation)),
            body.translation,
            &session.name,
        )
    {
        line = match &ship.pilot {
            Some(pilot) => format!("{pilot} {}", t("is at the controls", "est aux commandes")),
            None => {
                usable = helm.asked != Some(ship.id);
                let does = t("Take the controls", "Prendre les commandes");
                format!("{does}  ·  {}", ship.name)
            }
        };
    }
    seen.set_if_neq(shown(!line.is_empty()));
    cap.set_if_neq(shown(usable));
    let display = if usable { Display::Flex } else { Display::None };
    if cap_node.display != display {
        cap_node.display = display;
    }
    if !line.is_empty() {
        say(&mut texts, Says::Prompt, &line);
    }
}
