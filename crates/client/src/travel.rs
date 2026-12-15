//! Navigation at the helm, in the vein of EVE Online's: Tab opens the list of places a ship can
//! go (the beacons of `mmo_protocol::nav`), each with how far it is; pick one and the autopilot
//! takes it there. It finds the way (through the portal of Jupiter for Proxima Centauri), turns
//! the ship toward it, gathers speed up to cruising, then asks the server for ultra-boost; out of
//! the warp, it flies through the portal when the way goes on beyond, and warps again.
//!
//! The two ways to go far look nothing alike. Ultra-boost is speed: the ship flies there, streaks
//! of light rushing past, the bodies growing, and X stops it anywhere on the way. A portal is a
//! passage: the view fades to white, a tunnel of light turns around the ship, and after another
//! fade it is there, in the other system (see [`Passage`]).

use bevy::math::DVec3;
use bevy::mesh::TorusMeshBuilder;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::nav::{self, Frame, Leg};
use mmo_protocol::rules;
use mmo_protocol::{ClientMessage, ShipPlace};

use crate::lang::{french, t};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, Origin, dquat, speed_text};
use crate::{InGame, Screen, Session};

pub struct TravelPlugin;

impl Plugin for TravelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NavPanel>()
            .init_resource::<Passage>()
            .add_systems(
                OnEnter(Screen::Playing),
                (spawn_panel, spawn_streaks, spawn_tunnel),
            )
            .add_systems(
                Update,
                (toggle_panel, pick, refresh_panel, fade)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                (streaks, tunnel)
                    .after(crate::player::follow_camera)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the autopilot is doing.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// Out of the station's neighbourhood first, up over its deck.
    Leaving,
    /// Turning to where the warp goes.
    Align,
    /// Gathering speed up to cruising.
    Accelerate,
    /// Ultra-boost asked for, waiting for the server.
    Asked,
    Warping,
    /// Flying into the portal's ring.
    Approach,
    /// In the ring, the way through asked for.
    Jumping,
}

/// The autopilot: where it goes, the legs left, what it is doing.
#[derive(Resource, Default)]
pub struct Autopilot {
    pub target: Option<u16>,
    pub legs: Vec<Leg>,
    pub phase: Phase,
    waypoints: Vec<Vec3>,
    asked_at: f64,
    tries: u32,
    /// A line said for a moment (arrived, refused), and until when.
    pub notice: Option<(String, f64)>,
}

/// A passage through a portal, as the pilot sees it: the view covered, the tunnel, the view
/// covered again, then uncovered on the other side.
#[derive(Resource, Default)]
pub struct Passage {
    /// When the ring was entered, and when the ship was put on the other side (game clock).
    began: Option<f64>,
    through: Option<f64>,
    /// Where the server said it comes out, until it is put there.
    arrival: Option<ShipPlace>,
    /// When the server was last asked.
    asked: f64,
}

/// The view fading to white as the ring is entered, seconds.
const COVER: f64 = 0.6;
/// How long the server's answer is waited for, the view covered.
const WAIT: f64 = 3.0;
/// In the tunnel, its first and last moments fading.
const TUNNEL: f64 = 3.0;
const TUNNEL_IN: f64 = 0.6;
const TUNNEL_OUT: f64 = 0.4;
/// The other side coming out of the white.
const UNCOVER: f64 = 1.4;

impl Passage {
    /// The ring entered (nothing if already going through).
    pub fn begin(&mut self, now: f64) {
        if !self.holds(now) {
            *self = Passage {
                began: Some(now),
                ..default()
            };
        }
    }

    /// The server says where the ship comes out.
    pub fn arrive(&mut self, place: ShipPlace, now: f64) {
        self.begin(now);
        self.arrival = Some(place);
    }

    /// Whether to ask the server now: until it answers, a few times a second (it takes the ship
    /// through only once it knows it in the ring).
    pub fn ask(&mut self, now: f64) -> bool {
        let ask = self.through.is_none() && self.arrival.is_none() && now - self.asked > 0.15;
        if ask {
            self.asked = now;
        }
        ask
    }

    /// Where to put the ship, once, when the view is covered.
    pub fn emerge(&mut self, now: f64) -> Option<ShipPlace> {
        if self.began.is_none_or(|b| now < b + COVER) {
            return None;
        }
        let place = self.arrival.take()?;
        self.through = Some(now);
        Some(place)
    }

    /// Whether the ship is on its way through, out of its pilot's hands.
    pub fn holds(&self, now: f64) -> bool {
        match (self.began, self.through) {
            (_, Some(through)) => now < through + TUNNEL,
            (Some(began), None) => now < began + COVER + WAIT,
            (None, None) => false,
        }
    }

    pub fn in_tunnel(&self, now: f64) -> bool {
        self.through.is_some_and(|t| (t..t + TUNNEL).contains(&now))
    }

    /// How much the view is covered, from 0 to 1.
    fn cover(&self, now: f64) -> f32 {
        let cover = match (self.began, self.through) {
            (_, Some(through)) => {
                let since = now - through;
                if since < TUNNEL_IN {
                    1.0 - since / TUNNEL_IN
                } else if since < TUNNEL {
                    1.0 - (TUNNEL - since) / TUNNEL_OUT
                } else {
                    1.0 - (since - TUNNEL) / UNCOVER
                }
            }
            (Some(began), None) => {
                let since = now - began;
                if since < COVER + WAIT {
                    since / COVER
                } else {
                    // No answer: back to where it was.
                    1.0 - (since - COVER - WAIT) / UNCOVER
                }
            }
            (None, None) => 0.0,
        };
        cover.clamp(0.0, 1.0) as f32
    }
}

/// How fast the autopilot turns the ship, radians a second.
const TURN: f32 = 1.2;

impl Autopilot {
    pub fn engaged(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
        self.legs.clear();
        self.waypoints.clear();
    }

    /// Off to a beacon, from where the ship is.
    pub fn engage(&mut self, cosmos: &Cosmos, to: u16, frame: Frame, at: Vec3, now: f64) {
        self.cancel();
        self.target = Some(to);
        self.legs = cosmos.nav.route(frame, to);
        self.tries = 0;
        if self.legs.is_empty() {
            self.notice = Some((t("You are there", "Vous y êtes").into(), now + 3.0));
            return;
        }
        self.start_leg(frame, at);
    }

    fn start_leg(&mut self, frame: Frame, at: Vec3) {
        self.tries = 0;
        self.phase = match self.legs.first() {
            None => Phase::Idle,
            Some(Leg::Jump(_)) => Phase::Approach,
            Some(Leg::Warp(_))
                if frame == Frame::Station && at.length() < rules::WARP_CLEARANCE + 400.0 =>
            {
                // Up over the deck, by the bots' way out.
                self.waypoints = rules::route_out(at.x)
                    .into_iter()
                    .map(Vec3::from_array)
                    .filter(|w| w.y > at.y + 20.0)
                    .chain([Vec3::new(6.0, 1_800.0, -900.0)])
                    .collect();
                Phase::Leaving
            }
            Some(Leg::Warp(_)) => Phase::Align,
        };
    }

    /// A leg done (out of the warp, or through the portal): on to the next, or there.
    pub fn leg_done(&mut self, now: f64) {
        if !self.legs.is_empty() {
            self.legs.remove(0);
        }
        if self.legs.is_empty() {
            self.phase = Phase::Idle;
            let name = self
                .target
                .and_then(|id| nav::beacons().get(id as usize).map(|b| b.name(french())));
            if let Some(name) = name {
                self.notice = Some((format!("{} {name}", t("Arrived:", "Arrivée :")), now + 5.0));
            }
        } else {
            // Not by the station: a beacon's frame, or out of a portal.
            self.start_leg(Frame::Beacon(0), Vec3::splat(1.0e6));
        }
    }

    /// What it says it does.
    pub fn status(&self, cosmos: &Cosmos) -> String {
        let to = |id: u16| cosmos.nav.beacon(id).map_or("", |b| b.name(french()));
        let leg = match self.legs.first() {
            Some(Leg::Warp(id)) | Some(Leg::Jump(id)) => to(*id),
            None => "",
        };
        let doing = match self.phase {
            Phase::Idle => return String::new(),
            Phase::Leaving => t(
                "Autopilot: clear of the station",
                "Pilote auto : on s'éloigne de la station",
            ),
            Phase::Align => t("Autopilot: aligning to", "Pilote auto : alignement vers"),
            Phase::Accelerate => t(
                "Autopilot: gathering speed for",
                "Pilote auto : prise de vitesse vers",
            ),
            Phase::Asked => t(
                "Autopilot: ultra-boost to",
                "Pilote auto : ultra-boost vers",
            ),
            Phase::Warping => t("Ultra-boost to", "Ultra-boost vers"),
            Phase::Approach => t("Autopilot: into", "Pilote auto : entrée dans le"),
            Phase::Jumping => t("Through", "Passage du"),
        };
        match self.phase {
            Phase::Leaving => doing.to_string(),
            _ => format!("{doing} {leg}"),
        }
    }

    /// Its hands on the controls this frame: the thrust wished (in the ship's frame), how the
    /// ship is turned, and whether it is full thrust. None while the warp flies it.
    #[allow(clippy::too_many_arguments)]
    pub fn steer(
        &mut self,
        cosmos: &Cosmos,
        frame: Frame,
        at: &Transform,
        velocity: Vec3,
        universe: f64,
        now: f64,
        dt: f32,
        send: &mut dyn FnMut(ClientMessage),
        ship: u64,
    ) -> Option<(Vec3, Quat, bool)> {
        let ahead = Vec3::NEG_Z;
        let face = |dir: Vec3| {
            let wanted = Transform::default()
                .looking_to(dir.normalize_or(Vec3::NEG_Z), Vec3::Y)
                .rotation;
            let angle = at.rotation.angle_between(wanted);
            let k = if angle > 1e-4 {
                (TURN * dt / angle).min(1.0)
            } else {
                1.0
            };
            (at.rotation.slerp(wanted, k), angle)
        };
        // Which way the beacon of the next warp is, in the ship's frame.
        let toward = |id: u16| {
            let target = DVec3::from_array(cosmos.nav.beacon_world(id, universe));
            let here =
                DVec3::from_array(cosmos.nav.world(frame, at.translation.to_array(), universe));
            let (_, turn) = cosmos.nav.frame_at(frame, universe);
            dquat(turn).inverse() * (target - here).normalize_or(DVec3::NEG_Z).as_vec3()
        };
        match (self.phase.clone(), self.legs.first().copied()) {
            (Phase::Leaving, _) => {
                let Some(&next) = self.waypoints.first() else {
                    self.phase = Phase::Align;
                    return Some((Vec3::ZERO, at.rotation, false));
                };
                if next.distance(at.translation) < 60.0 {
                    self.waypoints.remove(0);
                }
                let (turned, _) = face(next - at.translation);
                Some((ahead, turned, false))
            }
            (Phase::Align, Some(Leg::Warp(id))) => {
                let (turned, angle) = face(toward(id));
                if angle < 0.04 {
                    self.phase = Phase::Accelerate;
                }
                Some((Vec3::ZERO, turned, false))
            }
            (Phase::Accelerate, Some(Leg::Warp(id))) => {
                let (turned, _) = face(toward(id));
                if velocity.length() >= rules::CRUISE_SPEED * 0.92 {
                    send(ClientMessage::Warp { ship, to: id });
                    self.phase = Phase::Asked;
                    self.asked_at = now;
                }
                Some((ahead, turned, false))
            }
            (Phase::Asked, Some(Leg::Warp(id))) => {
                if now - self.asked_at > 4.0 {
                    self.tries += 1;
                    if self.tries > 2 {
                        self.cancel();
                        self.notice = Some((
                            t("Ultra-boost refused", "Ultra-boost refusé").into(),
                            now + 4.0,
                        ));
                        return None;
                    }
                    self.phase = Phase::Align;
                }
                let (turned, _) = face(toward(id));
                Some((ahead, turned, false))
            }
            (Phase::Approach | Phase::Jumping, Some(Leg::Jump(_))) => {
                // Into the ring's middle, along its axis.
                let (turned, _) = face(-at.translation);
                if nav::in_portal(at.translation.to_array()) {
                    if self.phase == Phase::Approach || now - self.asked_at > 0.2 {
                        send(ClientMessage::Jump { ship });
                        self.asked_at = now;
                    }
                    self.phase = Phase::Jumping;
                } else if self.phase == Phase::Jumping && now - self.asked_at > 6.0 {
                    self.phase = Phase::Approach;
                }
                Some((ahead, turned, true))
            }
            (Phase::Warping, _) => None,
            _ => {
                self.cancel();
                None
            }
        }
    }
}

/// Whether the navigation list is open, and the beacon picked in it.
#[derive(Resource, Default)]
pub struct NavPanel {
    pub open: bool,
    pub picked: Option<u16>,
    since_refresh: f32,
}

#[derive(Component)]
struct PanelRoot;
#[derive(Component)]
struct Row(u16);
#[derive(Component)]
struct RowText(u16);
#[derive(Component)]
struct Engage;
#[derive(Component)]
struct Cancel;
#[derive(Component)]
struct Notice;
#[derive(Component)]
struct Flash;

const ACCENT: Color = Color::srgb(0.36, 0.92, 1.0);
const TEXT: Color = Color::srgb(0.88, 0.95, 1.0);
const FAINT: Color = Color::srgb(0.55, 0.66, 0.76);

fn spawn_panel(mut commands: Commands, cosmos: Res<Cosmos>) {
    let font = |size: f32| TextFont::from_font_size(size);
    let root = commands
        .spawn((
            InGame,
            PanelRoot,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(14.0),
                top: Val::Px(150.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(8.0)),
                row_gap: Val::Px(1.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BorderColor::all(ACCENT.with_alpha(0.6)),
            BackgroundColor(Color::srgba(0.01, 0.04, 0.07, 0.94)),
        ))
        .id();
    commands.entity(root).with_children(|panel| {
        panel.spawn((
            Text::new(t("NAVIGATION   ·   Tab", "NAVIGATION   ·   Tab")),
            font(13.0),
            TextColor(ACCENT),
        ));
        // Two columns, for the whole list to hold on a 720-pixel-high screen: the places of the
        // solar system, then its moons and Proxima Centauri.
        let is_moon = |b: &nav::Beacon| matches!(b.anchor, nav::Anchor::Moon(_));
        let group = |wanted: &dyn Fn(&nav::Beacon) -> bool| -> Vec<(u16, &'static str)> {
            (0u16..)
                .zip(cosmos.nav.beacons.iter())
                .filter(|(_, b)| wanted(b))
                .map(|(id, b)| (id, b.name(french())))
                .collect()
        };
        let columns = [
            vec![(
                t("Solar system", "Système solaire"),
                group(&|b| b.system == nav::SOL && !is_moon(b)),
            )],
            vec![
                (t("Moons", "Satellites"), group(&|b| is_moon(b))),
                (
                    t(
                        "Proxima Centauri (by the portal)",
                        "Proxima du Centaure (par le portail)",
                    ),
                    group(&|b| b.system != nav::SOL),
                ),
            ],
        ];
        panel
            .spawn(Node {
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|sides| {
                for groups in columns {
                    sides
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            width: Val::Px(250.0),
                            ..default()
                        })
                        .with_children(|side| {
                            for (title, rows) in groups {
                                side.spawn((
                                    Text::new(title),
                                    font(11.0),
                                    TextColor(FAINT),
                                    Node {
                                        margin: UiRect::vertical(Val::Px(4.0)),
                                        ..default()
                                    },
                                ));
                                for (id, name) in rows {
                                    side.spawn((
                                        Row(id),
                                        Button,
                                        Node {
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(1.0)),
                                            border_radius: BorderRadius::all(Val::Px(3.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::NONE),
                                        children![(
                                            RowText(id),
                                            Text::new(name),
                                            font(12.0),
                                            TextColor(TEXT)
                                        )],
                                    ));
                                }
                            }
                        });
                }
            });
        panel
            .spawn(Node {
                margin: UiRect::top(Val::Px(6.0)),
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|buttons| {
                for (label, primary) in [
                    (t("Autopilot (Enter)", "Pilote auto (Entrée)"), true),
                    (t("Stop (X)", "Arrêter (X)"), false),
                ] {
                    let mut button = buttons.spawn((
                        Button,
                        Node {
                            padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BorderColor::all(if primary { ACCENT } else { FAINT }),
                        BackgroundColor(if primary {
                            Color::srgba(0.05, 0.45, 0.6, 0.4)
                        } else {
                            Color::NONE
                        }),
                        children![(Text::new(label), font(13.0), TextColor(TEXT))],
                    ));
                    if primary {
                        button.insert(Engage);
                    } else {
                        button.insert(Cancel);
                    }
                }
            });
    });
    // The notice (arrived, refused), and the white of the portals.
    commands.spawn((
        InGame,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(30.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Notice,
            Text::new(""),
            font(22.0),
            TextColor(ACCENT),
            TextShadow::default()
        )],
    ));
    commands.spawn((
        InGame,
        Flash,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
        GlobalZIndex(50),
        Pickable::IGNORE,
    ));
}

/// Tab opens and closes the list at the helm (the mouse is given back while it is open).
fn toggle_panel(
    keys: Res<ButtonInput<KeyCode>>,
    helm: Option<Res<Helm>>,
    mut panel: ResMut<NavPanel>,
    mut roots: Query<&mut Visibility, With<PanelRoot>>,
    mut windows: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let piloting = helm.is_some_and(|h| h.ship.is_some());
    if !piloting {
        panel.open = false;
    } else if keys.just_pressed(KeyCode::Tab) {
        panel.open = !panel.open;
        if panel.open
            && let Ok(mut cursor) = windows.single_mut()
        {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
    }
    for mut seen in &mut roots {
        seen.set_if_neq(if panel.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// A row picks its beacon; the buttons (or Enter, or X) start the autopilot and stop the ship.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn pick(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    helm: Option<ResMut<Helm>>,
    passage: Res<Passage>,
    mut panel: ResMut<NavPanel>,
    mut autopilot: ResMut<Autopilot>,
    rows: Query<(&Interaction, &Row), Changed<Interaction>>,
    engage: Query<&Interaction, (Changed<Interaction>, With<Engage>)>,
    cancel: Query<&Interaction, (Changed<Interaction>, With<Cancel>)>,
    ships: Query<(&Ship, &Transform), With<Helmed>>,
) {
    let now = time.elapsed_secs_f64();
    for (interaction, row) in &rows {
        if *interaction == Interaction::Pressed {
            panel.picked = Some(row.0);
        }
    }
    let Some(mut helm) = helm.filter(|h| h.ship.is_some()) else {
        return;
    };
    let Ok((ship, at)) = ships.single() else {
        return;
    };
    let go = engage.iter().any(|i| *i == Interaction::Pressed)
        || (panel.open && keys.just_pressed(KeyCode::Enter));
    if go && ship.warp.is_none() && !passage.holds(now) {
        match panel.picked {
            Some(to) => autopilot.engage(&cosmos, to, ship.frame, at.translation, now),
            None => {
                autopilot.notice = Some((
                    t(
                        "Pick a place in the list",
                        "Choisissez un lieu dans la liste",
                    )
                    .into(),
                    now + 3.0,
                ));
            }
        }
    }
    if cancel.iter().any(|i| *i == Interaction::Pressed) {
        helm.stop = true;
    }
}

/// The list's rows: the picked one lit, the one the ship is at marked, each with its distance.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn refresh_panel(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    mut panel: ResMut<NavPanel>,
    autopilot: Res<Autopilot>,
    ships: Query<&Ship, With<Helmed>>,
    mut rows: Query<(&Row, &Interaction, &mut BackgroundColor)>,
    mut texts: Query<(&RowText, &mut Text, &mut TextColor)>,
    mut notices: Query<&mut Text, (With<Notice>, Without<RowText>)>,
) {
    let now = time.elapsed_secs_f64();
    if let Ok(mut notice) = notices.single_mut() {
        let line = match &autopilot.notice {
            Some((said, until)) if now < *until => said.clone(),
            _ => String::new(),
        };
        if notice.0 != line {
            notice.0 = line;
        }
    }
    for (row, interaction, mut background) in &mut rows {
        let wanted = if panel.picked == Some(row.0) {
            ACCENT.with_alpha(0.28)
        } else if *interaction == Interaction::Hovered {
            Color::srgba(1.0, 1.0, 1.0, 0.07)
        } else {
            Color::NONE
        };
        background.set_if_neq(BackgroundColor(wanted));
    }
    panel.since_refresh += time.delta_secs();
    if !panel.open || panel.since_refresh < 0.3 {
        return;
    }
    panel.since_refresh = 0.0;
    let Ok(ship) = ships.single() else {
        return;
    };
    let universe = session.universe_time(&time);
    let here_system = cosmos.nav.system_of(ship.frame);
    // Where the view is (in ultra-boost too).
    let here = origin.0;
    for (row, mut text, mut color) in &mut texts {
        let Some(beacon) = cosmos.nav.beacon(row.0) else {
            continue;
        };
        let at_it = ship.warp.is_none() && beacon.frame(row.0) == ship.frame;
        let far = if at_it {
            t("here", "ici").to_string()
        } else if beacon.system == here_system {
            let there = DVec3::from_array(cosmos.nav.beacon_world(row.0, universe));
            crate::space::distance_text((there - here).length())
        } else {
            format!("4.25 {}", t("ly", "al"))
        };
        let line = format!("{}   ·   {far}", beacon.name(french()));
        if text.0 != line {
            text.0 = line;
        }
        let wanted = if at_it { ACCENT } else { TEXT };
        if color.0 != wanted {
            color.0 = wanted;
        }
    }
}

/// The white the view fades to and from, in and out of a portal.
fn fade(
    time: Res<Time>,
    passage: Res<Passage>,
    mut fades: Query<&mut BackgroundColor, With<Flash>>,
) {
    let alpha = passage.cover(time.elapsed_secs_f64());
    for mut background in &mut fades {
        background.set_if_neq(BackgroundColor(Color::srgba(0.86, 0.94, 1.0, alpha)));
    }
}

/// The tunnel between two portals, around the camera; hidden the rest of the time.
#[derive(Component)]
struct Tunnel;

/// A ring of it, rushing past: how far ahead it starts, and which way it turns.
#[derive(Component)]
struct TunnelRing(f32, f32);

const TUNNEL_LENGTH: f32 = 1_800.0;
const TUNNEL_RADIUS: f32 = 70.0;
const TUNNEL_RINGS: usize = 36;

fn spawn_tunnel(
    mut commands: Commands,
    mut passage: ResMut<Passage>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    *passage = Passage::default();
    let mut glow = |c: [f32; 3], k: f32| {
        materials.add(StandardMaterial {
            base_color: Color::linear_rgb(c[0] * k, c[1] * k, c[2] * k),
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    let wall = glow([0.010, 0.016, 0.05], 1.0);
    let end = glow([0.8, 0.95, 1.0], 6.0);
    let neons = [glow([0.2, 0.9, 1.0], 5.0), glow([1.0, 0.25, 0.9], 4.0)];
    // Closed behind the camera and ahead, so that nothing of either system shows.
    let shell = meshes.add(Cylinder::new(TUNNEL_RADIUS, TUNNEL_LENGTH + 200.0));
    let light = meshes.add(Circle::new(TUNNEL_RADIUS * 0.45));
    // Eight-sided, so that it is seen turning.
    let ring = meshes.add(
        TorusMeshBuilder {
            torus: Torus {
                minor_radius: 1.1,
                major_radius: TUNNEL_RADIUS * 0.93,
            },
            minor_resolution: 6,
            major_resolution: 8,
            ..default()
        }
        .build()
        .rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    );
    commands
        .spawn((InGame, Tunnel, Transform::default(), Visibility::Hidden))
        .with_children(|tunnel| {
            tunnel.spawn((
                Mesh3d(shell),
                MeshMaterial3d(wall),
                Transform::from_xyz(0.0, 0.0, -TUNNEL_LENGTH * 0.5)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                bevy::light::NotShadowCaster,
            ));
            tunnel.spawn((
                Mesh3d(light),
                MeshMaterial3d(end),
                Transform::from_xyz(0.0, 0.0, -TUNNEL_LENGTH),
                bevy::light::NotShadowCaster,
            ));
            for i in 0..TUNNEL_RINGS {
                let at = TUNNEL_LENGTH * i as f32 / TUNNEL_RINGS as f32;
                tunnel.spawn((
                    TunnelRing(at, if i % 2 == 0 { 1.0 } else { -1.0 }),
                    Mesh3d(ring.clone()),
                    MeshMaterial3d(neons[i % 2].clone()),
                    Transform::default(),
                    bevy::light::NotShadowCaster,
                ));
            }
        });
}

#[allow(clippy::type_complexity)]
fn tunnel(
    time: Res<Time>,
    passage: Res<Passage>,
    camera: Query<&Transform, (With<crate::sky::MainCamera>, Without<Tunnel>)>,
    mut tunnels: Query<(&mut Transform, &mut Visibility), With<Tunnel>>,
    mut rings: Query<
        (&TunnelRing, &mut Transform),
        (Without<Tunnel>, Without<crate::sky::MainCamera>),
    >,
) {
    let now = time.elapsed_secs_f64();
    let (Ok(camera), Ok((mut at, mut seen))) = (camera.single(), tunnels.single_mut()) else {
        return;
    };
    let inside = passage.in_tunnel(now);
    seen.set_if_neq(if inside {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !inside {
        return;
    }
    *at = *camera;
    let since = (now - passage.through.unwrap_or(now)) as f32;
    // Faster and faster.
    let gone = 350.0 * since + 220.0 * since * since;
    for (ring, mut at) in &mut rings {
        let ahead = (ring.0 - gone).rem_euclid(TUNNEL_LENGTH);
        at.translation.z = 30.0 - ahead;
        at.rotation = Quat::from_rotation_z(ring.1 * since * 0.9 + ahead * 0.004);
    }
}

/// A streak of light of the ultra-boost, where it is about the camera.
#[derive(Component)]
struct Streak(Vec3);

fn spawn_streaks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(Cuboid::new(0.06, 0.06, 26.0));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.6, 0.9, 1.0),
        emissive: LinearRgba::rgb(2.0, 4.0, 6.0),
        unlit: true,
        ..default()
    });
    let mut state = 0x5747_u64;
    let mut random = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 40) as f32) / (1u64 << 24) as f32
    };
    for _ in 0..180 {
        let a = random() * std::f32::consts::TAU;
        let r = 6.0 + random() * 40.0;
        let z = -420.0 + random() * 440.0;
        commands.spawn((
            InGame,
            Streak(Vec3::new(a.cos() * r, a.sin() * r, z)),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
        ));
    }
}

fn streaks(
    time: Res<Time>,
    camera: Query<&Transform, (With<crate::sky::MainCamera>, Without<Streak>)>,
    flown: Query<&Ship, With<Helmed>>,
    mut streaks: Query<(&mut Streak, &mut Transform, &mut Visibility)>,
) {
    let warping = flown.single().is_ok_and(|s| s.warp.is_some());
    let Ok(camera) = camera.single() else {
        return;
    };
    let dt = time.delta_secs();
    for (mut streak, mut at, mut seen) in &mut streaks {
        seen.set_if_neq(if warping {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !warping {
            continue;
        }
        streak.0.z += 900.0 * dt;
        if streak.0.z > 20.0 {
            streak.0.z -= 440.0;
        }
        at.translation = camera.translation + camera.rotation * streak.0;
        at.rotation = camera.rotation;
    }
}

/// The speed a warp goes at its fastest, for the record.
#[allow(dead_code)]
pub fn top_warp_speed(distance: f64) -> String {
    let d = nav::warp_duration(distance);
    let k = 0.001;
    let s = (nav::warp_fraction(0.5 + k, distance) - nav::warp_fraction(0.5 - k, distance))
        * distance
        / (2.0 * k * d);
    speed_text(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passage_covers_the_view_while_the_ship_is_moved() {
        let mut passage = Passage::default();
        assert!(!passage.holds(10.0) && passage.cover(10.0) == 0.0);
        passage.begin(10.0);
        let out = ShipPlace {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Beacon(33),
        };
        passage.arrive(out, 10.1);
        // Not before the view is covered, then once.
        assert!(passage.emerge(10.3).is_none());
        assert!(passage.cover(10.6) > 0.99);
        assert_eq!(passage.emerge(10.7), Some(out));
        assert!(passage.emerge(10.8).is_none());
        // The tunnel seen, then covered again as it ends, then the other side.
        assert!(passage.in_tunnel(12.0) && passage.cover(12.0) == 0.0);
        let end = 10.7 + TUNNEL + 0.01;
        assert!(passage.cover(end) > 0.95 && !passage.holds(end));
        assert_eq!(passage.cover(20.0), 0.0);
        // Never answered: let go of.
        passage.begin(30.0);
        assert!(passage.holds(31.0) && !passage.holds(34.0));
        assert_eq!(passage.cover(40.0), 0.0);
    }

    #[test]
    fn the_autopilot_finds_its_way_to_proxima() {
        let cosmos = Cosmos::default();
        let proxima = cosmos
            .nav
            .beacons
            .iter()
            .position(|b| b.en == "Proxima Centauri")
            .unwrap() as u16;
        let mut autopilot = Autopilot::default();
        autopilot.engage(
            &cosmos,
            proxima,
            Frame::Station,
            Vec3::new(6.0, 30.0, -300.0),
            0.0,
        );
        // Out from beside the station first, then three legs: warp, portal, warp.
        assert_eq!(autopilot.phase, Phase::Leaving);
        assert_eq!(autopilot.legs.len(), 3);
        autopilot.phase = Phase::Warping;
        autopilot.leg_done(1.0);
        assert_eq!(autopilot.phase, Phase::Approach);
        autopilot.phase = Phase::Jumping;
        autopilot.leg_done(2.0);
        assert_eq!(autopilot.phase, Phase::Align);
        autopilot.leg_done(3.0);
        assert!(!autopilot.engaged());
        assert!(autopilot.notice.as_ref().unwrap().0.contains("Proxima"));
    }
}
