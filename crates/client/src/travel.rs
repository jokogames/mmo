//! Navigation at the helm, in the vein of EVE Online's: Tab opens the list of places a ship can
//! go (the beacons of `mmo_protocol::nav`), each with how far it is; pick one and the autopilot
//! takes it there. It finds the way (through the portal of Jupiter for Proxima Centauri), turns
//! the ship toward it, gathers speed up to cruising, then asks the server for ultra-boost; out of
//! the warp, it flies through the portal when the way goes on beyond, and warps again.
//!
//! It works on foot as well: the player runs to their ship by the quickest way, takes its controls,
//! and the trip begins. When the place is a world one can land on, the trip ends on its ground: the
//! ship goes down through the air, its pilot steps out, and the autopilot is off. A right click on
//! a place goes there at once. X stops it all at any time, but leaving the hangar and crossing an
//! atmosphere. The places the player keeps (their bookmarks) are at the top of the list.
//!
//! The two ways to go far look nothing alike. Ultra-boost is speed: the ship flies there, streaks
//! of light rushing past, the bodies growing, and X stops it anywhere on the way. A portal is a
//! passage: the view fades to white, a tunnel of light turns around the ship, and after another
//! fade it is there, in the other system (see [`Passage`]).

use std::cell::Cell;

use bevy::math::DVec3;
use bevy::mesh::TorusMeshBuilder;

use bevy::prelude::*;
use mmo_protocol::nav::{self, Frame, Leg};
use mmo_protocol::rules;
use mmo_protocol::{ClientMessage, ShipPlace};

use crate::lang::{french, t};
use crate::net::Connection;
use crate::player::{self, CameraRig, Footing, Player, keys_direction};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::{Cosmos, Origin, dquat, speed_text};
use crate::trail::Trail;
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, SOFT, WARM};
use crate::{InGame, Screen, Session};

pub struct TravelPlugin;

impl Plugin for TravelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NavPanel>()
            .init_resource::<Passage>()
            .add_systems(
                OnEnter(Screen::Playing),
                (spawn_panel, spawn_flash, spawn_streaks, spawn_tunnel),
            )
            .add_systems(
                Update,
                (show_panel, bookmark, pick, refresh_panel, fade)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                walk_to_ship.run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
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
    /// On foot, running to the ship.
    Walking,
    /// Beside it: its controls asked for, then the hangar left.
    Boarding,
    /// Down to the ground asked for, and up from it: then flown as a warp is.
    Landing,
    Climbing,
    /// Straight to a point of the frame one is in.
    Flying,
    /// Landed: out of the ship.
    StepOut,
    /// Out of the station's neighbourhood first, up over its deck.
    Leaving,
    /// Round a portal's ring by one of its relays, to where the way out is clear.
    Round,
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

/// A point of a frame to fly to, how near it, and what is there.
#[derive(Clone, Debug)]
pub struct Goal {
    pub frame: Frame,
    pub at: Vec3,
    pub stop: f32,
    pub name: String,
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
    /// The point flown to, when it is no beacon.
    pub goal: Option<Goal>,
    /// The base to land beside, when one was asked for.
    pub base: Option<u64>,
    /// The place of that world picked to land on (the way from its centre, in its own frame).
    pub spot: Option<[f32; 3]>,
    /// How fast the ship is being turned, radians a second.
    turning: f32,
    /// On foot: the nearest to the ship so far, and since when no nearer.
    nearest: f32,
    stuck_since: f64,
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
const TURN: f32 = 1.8;
/// How far before a waypoint the autopilot turns for the next one: it cuts the corner, in a curve.
const CORNER: f32 = 260.0;

/// Where to steer to follow waypoints in a curve: a point of the way ahead some way beyond the
/// ship, on the line to the waypoint, or already bending toward the one after it as it comes near.
fn pursue(at: Vec3, waypoints: &[Vec3], end: Option<Vec3>) -> Option<Vec3> {
    let next = *waypoints.first()?;
    let after = waypoints.get(1).copied().or(end);
    let near = at.distance(next);
    match after {
        Some(after) if near < CORNER * 2.0 => {
            // Between the two, the nearer the waypoint the more toward the next one.
            let k = 1.0 - (near / (CORNER * 2.0)).clamp(0.0, 1.0);
            Some(next.lerp(after, k * 0.5))
        }
        _ => Some(next),
    }
}

impl Autopilot {
    pub fn engaged(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
        self.goal = None;
        self.legs.clear();
        self.waypoints.clear();
    }

    /// To a beacon, and down beside a base of that world.
    pub fn beside(&mut self, base: Option<u64>) {
        self.base = base;
        self.spot = None;
    }

    /// Whether it is the player it moves, not their ship.
    pub fn on_foot(&self) -> bool {
        matches!(self.phase, Phase::Walking | Phase::Boarding)
    }

    /// Off to a beacon, from where the player stands: to their ship first.
    pub fn engage_on_foot(&mut self, cosmos: &Cosmos, to: u16, from: Frame, now: f64) {
        self.cancel();
        self.target = Some(to);
        if from != Frame::Station && cosmos.nav.route_down(from, to).is_empty() {
            self.notice = Some((t("You are there", "Vous y êtes").into(), now + 3.0));
            return;
        }
        self.phase = Phase::Walking;
        self.nearest = f32::INFINITY;
        self.stuck_since = now;
        self.tries = 0;
    }

    /// Straight to a point of the frame the ship is in, out of the hangar first.
    pub fn fly_to(&mut self, goal: Goal, at: Vec3, now: f64) {
        self.cancel();
        self.target = None;
        if at.distance(goal.at) <= goal.stop {
            self.notice = Some((t("You are there", "Vous y êtes").into(), now + 3.0));
            return;
        }
        if goal.frame == Frame::Station
            && rules::in_hangar(at.to_array())
            && !rules::in_hangar(goal.at.to_array())
        {
            let high = rules::HANGAR_FLIGHT_HEIGHT;
            self.waypoints = vec![at.with_y(high), Vec3::new(at.x, high, rules::OUTSIDE_Z)];
        }
        self.phase = Phase::Flying;
        self.stuck_since = now;
        self.goal = Some(goal);
    }

    /// The same from on foot: to one's ship first.
    pub fn fly_to_on_foot(&mut self, goal: Goal, now: f64) {
        self.cancel();
        self.target = None;
        self.goal = Some(goal);
        self.phase = Phase::Walking;
        self.nearest = f32::INFINITY;
        self.stuck_since = now;
        self.tries = 0;
    }

    /// At the controls, out of the hangar: the trip begun on foot goes on.
    pub fn depart(&mut self, cosmos: &Cosmos, frame: Frame, at: Vec3, now: f64) {
        if let Some(goal) = self.goal.take().filter(|g| g.frame == frame) {
            return self.fly_to(goal, at, now);
        }
        match self.target {
            Some(to) => self.engage(cosmos, to, frame, at, now),
            None => self.cancel(),
        }
    }

    /// Up from the ground to the world's beacon, and no farther.
    pub fn climb(&mut self, body: u16) {
        self.cancel();
        self.target = Some(body);
        self.legs = vec![Leg::Climb(body)];
        self.start_leg(Frame::Beacon(body), Vec3::splat(1.0e6));
    }

    /// Out of the ship, on the ground of where it was going: done.
    pub fn landed(&mut self, now: f64) {
        self.base = None;
        self.spot = None;
        if self.phase == Phase::StepOut {
            let name = self.name().unwrap_or_default();
            self.notice = Some((
                format!("{name} : {}", t("the ground is yours", "à vous d'explorer")),
                now + 6.0,
            ));
        }
        self.cancel();
    }

    fn name(&self) -> Option<&'static str> {
        let all = nav::beacons();
        Some(all.get(self.target? as usize)?.name(french()))
    }

    /// Off to a beacon, from where the ship is.
    pub fn engage(&mut self, cosmos: &Cosmos, to: u16, frame: Frame, at: Vec3, now: f64) {
        self.cancel();
        self.target = Some(to);
        self.legs = cosmos.nav.route_down(frame, to);
        self.tries = 0;
        if self.legs.is_empty() {
            self.notice = Some((t("You are there", "Vous y êtes").into(), now + 3.0));
            return;
        }
        self.start_leg(frame, at);
    }

    fn start_leg(&mut self, frame: Frame, at: Vec3) {
        self.tries = 0;
        self.asked_at = f64::NEG_INFINITY;
        self.phase = match self.legs.first() {
            None => Phase::Idle,
            Some(Leg::Land(_)) => Phase::Landing,
            Some(Leg::Climb(_)) => Phase::Climbing,
            Some(Leg::Jump(_)) => Phase::Approach,
            Some(Leg::Warp(_) | Leg::Leap(_))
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
            Some(Leg::Warp(_) | Leg::Leap(_)) => Phase::Align,
        };
    }

    /// A leg done (out of the warp, or through the portal): on to the next, or there.
    pub fn leg_done(&mut self, now: f64) {
        let done = (!self.legs.is_empty()).then(|| self.legs.remove(0));
        if self.legs.is_empty() {
            if matches!(done, Some(Leg::Land(_))) {
                self.phase = Phase::StepOut;
                return;
            }
            self.phase = Phase::Idle;
            if let Some(name) = self.name() {
                self.notice = Some((format!("{} {name}", t("Arrived:", "Arrivée :")), now + 5.0));
            }
        } else {
            // Not by the station: a beacon's frame, or out of a portal.
            self.start_leg(Frame::Beacon(0), Vec3::splat(1.0e6));
        }
    }

    /// The place of the leg under way, while it flies the ship.
    pub fn heading_to(&self) -> Option<u16> {
        match self.legs.first().filter(|_| self.engaged())? {
            Leg::Warp(id) | Leg::Jump(id) | Leg::Leap(id) | Leg::Land(id) | Leg::Climb(id) => {
                Some(*id)
            }
        }
    }

    /// What it is doing, in a few words.
    pub fn doing(&self) -> &'static str {
        match self.phase {
            Phase::Idle => "",
            Phase::Walking => t(
                "AUTOPILOT: TO YOUR SHIP",
                "PILOTE AUTO : VERS VOTRE VAISSEAU",
            ),
            Phase::Boarding => t("AUTOPILOT: DEPARTURE", "PILOTE AUTO : DÉPART"),
            Phase::Landing | Phase::StepOut => t("LANDING", "ATTERRISSAGE"),
            Phase::Climbing => t("TAKE-OFF", "DÉCOLLAGE"),
            Phase::Flying => t("AUTOPILOT: STRAIGHT THERE", "PILOTE AUTO : EN ROUTE"),
            Phase::Leaving => t("LEAVING THE STATION", "SORTIE DE LA STATION"),
            Phase::Round => t(
                "AUTOPILOT: ROUND THE PORTAL",
                "PILOTE AUTO : CONTOURNEMENT DU PORTAIL",
            ),
            Phase::Align => t("AUTOPILOT: ALIGNING", "PILOTE AUTO : ALIGNEMENT"),
            Phase::Accelerate | Phase::Asked => t(
                "AUTOPILOT: GATHERING SPEED",
                "PILOTE AUTO : PRISE DE VITESSE",
            ),
            Phase::Warping => "ULTRA-BOOST",
            _ if matches!(self.legs.first(), Some(Leg::Leap(_))) => t(
                "AUTOPILOT: LEAP BETWEEN THE STARS",
                "PILOTE AUTO : SAUT INTERSTELLAIRE",
            ),
            Phase::Approach | Phase::Jumping => t(
                "AUTOPILOT: INTO THE PORTAL",
                "PILOTE AUTO : VERS LE PORTAIL",
            ),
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
        // (Straight on, its turning dies down.)
        let turning = Cell::new(self.turning * (1.0 - (3.0 * dt).min(1.0)));
        let was = self.turning;
        let way = self.steered(
            cosmos, frame, at, velocity, universe, now, dt, send, ship, was, &turning,
        );
        self.turning = turning.get();
        way
    }

    #[allow(clippy::too_many_arguments)]
    fn steered(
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
        was: f32,
        turning: &Cell<f32>,
    ) -> Option<(Vec3, Quat, bool)> {
        let ahead = Vec3::NEG_Z;
        let face = |dir: Vec3| {
            let wanted = Transform::default()
                .looking_to(dir.normalize_or(Vec3::NEG_Z), Vec3::Y)
                .rotation;
            let angle = at.rotation.angle_between(wanted);
            // Into the turn little by little, and out of it as the way comes ahead.
            let rate = was + (TURN.min(angle * 2.0) - was) * (1.0 - (-3.5 * dt).exp());
            turning.set(rate);
            let k = if angle > 1e-4 {
                (rate * dt / angle).min(1.0)
            } else {
                1.0
            };
            (at.rotation.slerp(wanted, k), angle)
        };
        // Which way the beacon of the next warp is, in the ship's frame.
        let toward = |id: u16| {
            let from = at.translation.to_array();
            let target = cosmos
                .nav
                .arrival_world(frame, from, id, universe, universe);
            let target = DVec3::from_array(target);
            let here =
                DVec3::from_array(cosmos.nav.world(frame, at.translation.to_array(), universe));
            let (_, turn) = cosmos.nav.frame_at(frame, universe);
            dquat(turn).inverse() * (target - here).normalize_or(DVec3::NEG_Z).as_vec3()
        };
        // To another system's star, as it is seen in the sky.
        let toward_star = |id: u16| {
            let there = cosmos.nav.beacon(id).map_or(0, |b| b.system);
            let (a, b) = (
                nav::catalog_position(cosmos.nav.system_of(frame)),
                nav::catalog_position(there),
            );
            let way = DVec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
            let (_, turn) = cosmos.nav.frame_at(frame, universe);
            dquat(turn).inverse() * way.normalize_or(DVec3::NEG_Z).as_vec3()
        };
        match (self.phase.clone(), self.legs.first().copied()) {
            (Phase::Align, Some(Leg::Leap(id))) => {
                let (turned, angle) = face(toward_star(id));
                if angle < 0.15 {
                    self.phase = Phase::Accelerate;
                }
                Some((ahead * angle.cos().max(0.0).powi(2), turned, false))
            }
            (Phase::Accelerate, Some(Leg::Leap(id))) => {
                let (turned, _) = face(toward_star(id));
                if velocity.length() >= rules::WARP_SPEED * 1.1 {
                    send(ClientMessage::Leap { ship, to: id });
                    self.phase = Phase::Jumping;
                    self.asked_at = now;
                }
                Some((ahead, turned, false))
            }
            (Phase::Jumping, Some(Leg::Leap(id))) => {
                if now - self.asked_at > 5.0 {
                    self.tries += 1;
                    if self.tries > 2 {
                        self.cancel();
                        self.notice = Some((t("Leap refused", "Saut refusé").into(), now + 4.0));
                        return None;
                    }
                    self.phase = Phase::Accelerate;
                }
                let (turned, _) = face(toward_star(id));
                Some((ahead, turned, false))
            }
            (Phase::Leaving, _) => {
                let Some(&next) = self.waypoints.first() else {
                    self.phase = Phase::Align;
                    return Some((Vec3::ZERO, at.rotation, false));
                };
                if next.distance(at.translation) < CORNER * 0.5 {
                    self.waypoints.remove(0);
                }
                let aim = pursue(at.translation, &self.waypoints, None).unwrap_or(next);
                let (turned, _) = face(aim - at.translation);
                Some((ahead, turned, false))
            }
            (Phase::Flying, _) => {
                let Some(goal) = self.goal.clone().filter(|g| g.frame == frame) else {
                    self.cancel();
                    return None;
                };
                if let Some(next) = self.waypoints.first()
                    && next.distance(at.translation) < 30.0
                {
                    self.waypoints.remove(0);
                }
                let last = self.waypoints.is_empty();
                let aim = pursue(at.translation, &self.waypoints, Some(goal.at)).unwrap_or(goal.at);
                let to = aim - at.translation;
                let left = to.length() - if last { goal.stop } else { 0.0 };
                if last && left < 2.0 {
                    self.cancel();
                    self.notice = Some((
                        format!("{} {}", t("Arrived:", "Arrivée :"), goal.name),
                        now + 4.0,
                    ));
                    return Some((Vec3::ZERO, at.rotation, false));
                }
                let (turned, angle) = face(to);
                if velocity.length() > 2.0 || angle > 0.3 {
                    self.stuck_since = now;
                } else if now - self.stuck_since > 5.0 {
                    self.cancel();
                    let blocked = t("The way is blocked", "Le chemin est bloqué");
                    self.notice = Some((blocked.into(), now + 4.0));
                    return None;
                }
                // Fast from afar, and slower as it comes near: it stops there, not beyond.
                let share = ((left * 90.0).sqrt() / rules::CRUISE_SPEED).clamp(0.04, 1.0);
                let share = if last { share } else { share.min(0.3) };
                // Thrust eases in as the nose comes round: it curves there, never stops to turn.
                let thrust = ahead * share * angle.cos().max(0.0).powi(2);
                Some((thrust, turned, last && left > 3_000.0 && angle < 0.1))
            }
            (Phase::Round, _) => {
                let Some(&next) = self.waypoints.first() else {
                    self.phase = Phase::Align;
                    return Some((Vec3::ZERO, at.rotation, false));
                };
                let to = next - at.translation;
                if to.length() < 6_000.0 {
                    // Near enough: on to the warp, turning on the way.
                    self.waypoints.remove(0);
                }
                let (turned, angle) = face(to);
                let thrust = ahead * angle.cos().max(0.0).powi(2);
                Some((thrust, turned, to.length() > 5_000.0 && angle < 0.3))
            }
            (Phase::Align, Some(Leg::Warp(id))) => {
                // Never through a portal's ring.
                let here = at.translation.to_array();
                if let Some(relay) = cosmos.nav.round_the_ring(frame, here, id, universe) {
                    self.waypoints = vec![Vec3::from_array(relay)];
                    self.phase = Phase::Round;
                    return Some((Vec3::ZERO, at.rotation, false));
                }
                // Speed gathered while the nose comes round: a curve, not a turn on the spot.
                let (turned, angle) = face(toward(id));
                if angle < 0.15 {
                    self.phase = Phase::Accelerate;
                }
                Some((ahead * angle.cos().max(0.0).powi(2), turned, false))
            }
            (Phase::Accelerate, Some(Leg::Warp(id))) => {
                let (turned, _) = face(toward(id));
                if velocity.length() >= rules::WARP_SPEED * 1.1 {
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
                // Into the ring's middle; from beside the ring, round by a relay first.
                let here = at.translation;
                if let Some(relay) = nav::round_to_ring(here.to_array()) {
                    let (turned, _) = face(Vec3::from_array(relay) - here);
                    return Some((ahead, turned, true));
                }
                let (turned, _) = face(-here);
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
            (Phase::Landing | Phase::Climbing, Some(leg)) => {
                if now - self.asked_at > 1.5 {
                    self.tries += 1;
                    if self.tries > 6 {
                        self.cancel();
                        self.notice =
                            Some((t("Landing refused", "Manœuvre refusée").into(), now + 4.0));
                        return None;
                    }
                    self.asked_at = now;
                    send(match leg {
                        Leg::Land(body) => ClientMessage::Land {
                            ship,
                            body,
                            base: self.base,
                            spot: self.spot,
                        },
                        _ => ClientMessage::Climb { ship },
                    });
                }
                Some((Vec3::ZERO, at.rotation, false))
            }
            (Phase::Warping | Phase::StepOut, _) => None,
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
    /// The places the player keeps, in the order they were added.
    pub bookmarks: Vec<u16>,
    since_refresh: f32,
}

/// How many places are kept at most: what the list shows.
const BOOKMARKS: usize = 10;

#[derive(Component)]
struct PanelRoot;
#[derive(Component)]
struct Row(u16);
#[derive(Component)]
struct RowText(u16);
/// The star beside a place's name: kept or not.
#[derive(Component)]
struct Star(u16);
/// A place's row among the bookmarks, shown while it is one.
#[derive(Component)]
struct Kept(u16);
/// Said when there is no bookmark.
#[derive(Component)]
struct NoneKept;
#[derive(Component)]
struct Engage;
#[derive(Component)]
struct Cancel;
/// How far a place is, beside its name.
#[derive(Component)]
struct RowFar(u16);
/// What the great button says: what it does, or what is missing for it to.
#[derive(Component)]
struct EngageText;
#[derive(Component)]
struct Flash;

fn spawn_panel(
    mut commands: Commands,
    mut places: ResMut<NavPanel>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    icons: Res<Icons>,
) {
    places.bookmarks.clone_from(&session.welcome.bookmarks);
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
                bottom: Val::Px(crate::hud::OVER_BUTTONS),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                ..ui::panel(UiRect::all(Val::Px(14.0)))
            },
            ui::glass(ACCENT),
        ))
        .id();
    commands.entity(root).with_children(|panel| {
        panel.spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            },
            children![
                ui::icon(&icons, Icon::Compass, 24.0, ACCENT),
                ui::label("Navigation", 21.0, 700, BRIGHT),
                (
                    ui::label(
                        t(
                            "Right click on a place: go there by itself",
                            "Clic droit sur un lieu : y aller tout seul",
                        ),
                        13.0,
                        500,
                        SOFT,
                    ),
                    Node {
                        margin: UiRect::left(Val::Auto),
                        ..default()
                    },
                ),
            ],
        ));
        // The bookmarks, two on a line: a row for every place, shown when it is kept.
        panel.spawn(ui::kicker(t("BOOKMARKS", "FAVORIS"), WARM));
        panel
            .spawn(Node {
                width: Val::Px(552.0),
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(16.0),
                ..default()
            })
            .with_children(|kept| {
                kept.spawn((
                    NoneKept,
                    ui::label(
                        t(
                            "None: a click on a place's star keeps it here",
                            "Aucun : un clic sur l'étoile d'un lieu le garde ici",
                        ),
                        13.0,
                        400,
                        SOFT,
                    ),
                ));
                for (id, beacon) in (0u16..).zip(cosmos.nav.beacons.iter()) {
                    let name = match beacon.en == "Proxima b" {
                        true => t("Proxima b (exoplanet)", "Proxima b (exoplanète)"),
                        false => beacon.name(french()),
                    };
                    kept.spawn(place_row(id, name, &icons, Val::Px(268.0)))
                        .insert(Kept(id));
                }
            });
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
                t("SOLAR SYSTEM", "SYSTÈME SOLAIRE"),
                group(&|b| b.system == nav::SOL && !is_moon(b)),
            )],
            vec![
                ("SATELLITES", group(&|b| is_moon(b))),
                (
                    t("PROXIMA, BY THE PORTAL", "PROXIMA, PAR LE PORTAIL"),
                    group(&|b| b.system == nav::PROXIMA),
                ),
            ],
        ];
        // Out among the other stars: the system one is in too.
        let shown = cosmos.shown;
        let mut columns = columns;
        if shown >= mmo_protocol::reach::FIRST {
            let name = cosmos
                .nav
                .beacons
                .iter()
                .find(|b| b.system == shown && b.anchor == nav::Anchor::Star)
                .map_or("", |b| b.en);
            columns[1].push((name, group(&|b| b.system == shown)));
        }
        panel
            .spawn(Node {
                column_gap: Val::Px(16.0),
                ..default()
            })
            .with_children(|sides| {
                for groups in columns {
                    sides
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            width: Val::Px(268.0),
                            ..default()
                        })
                        .with_children(|side| {
                            for (title, rows) in groups {
                                side.spawn((
                                    ui::kicker(title, ACCENT),
                                    Node {
                                        margin: UiRect::vertical(Val::Px(4.0)),
                                        ..default()
                                    },
                                ));
                                for (id, name) in rows {
                                    side.spawn(place_row(id, name, &icons, Val::Auto));
                                }
                            }
                        });
                }
            });
        panel
            .spawn(Node {
                margin: UiRect::top(Val::Px(3.0)),
                column_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|buttons| {
                let shape = Node {
                    height: Val::Px(40.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(10.0),
                    padding: UiRect::horizontal(Val::Px(15.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: ui::corners(11.0),
                    ..default()
                };
                let go = Color::srgba(0.04, 0.34, 0.46, 0.85);
                buttons.spawn((
                    Engage,
                    Button,
                    Node {
                        flex_grow: 1.0,
                        ..shape.clone()
                    },
                    ui::Lights(go, Color::srgba(0.07, 0.52, 0.68, 0.95)),
                    BackgroundColor(go),
                    BorderColor::all(ACCENT),
                    children![
                        (EngageText, ui::label("", 15.0, 700, BRIGHT)),
                        ui::key(t("Enter", "Entrée")),
                    ],
                ));
                buttons.spawn((
                    Cancel,
                    Button,
                    shape,
                    ui::Lights(Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.1)),
                    BackgroundColor(Color::NONE),
                    BorderColor::all(SOFT.with_alpha(0.5)),
                    children![
                        ui::label(t("Stop", "Arrêter"), 15.0, 600, BRIGHT),
                        ui::key("X"),
                    ],
                ));
            });
    });
}

/// A place of the list: its star, its name, and how far it is.
fn place_row(id: u16, name: &str, icons: &Icons, width: Val) -> impl Bundle {
    (
        Row(id),
        Button,
        Node {
            width,
            align_items: AlignItems::Center,
            column_gap: Val::Px(7.0),
            padding: UiRect::new(Val::Px(4.0), Val::Px(9.0), Val::Px(1.0), Val::Px(1.0)),
            border: UiRect::left(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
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
                    ..default()
                },
                ImageNode::new(icons.get(Icon::Star)).with_color(SOFT.with_alpha(0.3)),
            ),
            (RowText(id), ui::label(name, 13.0, 600, BRIGHT)),
            (
                RowFar(id),
                ui::label("", 13.0, 400, SOFT),
                Node {
                    margin: UiRect::left(Val::Auto),
                    ..default()
                },
            ),
        ],
    )
}

/// The white of the portals, over everything.
fn spawn_flash(mut commands: Commands) {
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

/// The list, shown while it is open (its button and its key are with the others, in `hud.rs`).
fn show_panel(panel: Res<NavPanel>, mut roots: Query<&mut Visibility, With<PanelRoot>>) {
    for mut seen in &mut roots {
        seen.set_if_neq(ui::shown(panel.open));
    }
}

/// A click on a place's star keeps it among the bookmarks, another takes it out.
fn bookmark(
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    mut places: ResMut<NavPanel>,
    mut autopilot: ResMut<Autopilot>,
    stars: Query<(&Interaction, &Star), Changed<Interaction>>,
) {
    for (interaction, star) in &stars {
        if *interaction != Interaction::Pressed {
            continue;
        }
        let kept = !places.bookmarks.contains(&star.0);
        if !kept {
            places.bookmarks.retain(|b| *b != star.0);
        } else if places.bookmarks.len() < BOOKMARKS {
            places.bookmarks.push(star.0);
        } else {
            let full = t("Ten bookmarks at most", "Dix favoris au plus");
            autopilot.notice = Some((full.into(), time.elapsed_secs_f64() + 3.0));
            continue;
        }
        if let Some(connection) = &connection {
            connection.send(ClientMessage::Bookmark {
                beacon: star.0,
                kept,
            });
        }
    }
}

/// A row picks its beacon, a right click on it goes there; the buttons (or Enter, or X) start the
/// autopilot and stop it.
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
    rows: Query<(Ref<Interaction>, &Row)>,
    engage: Query<&Interaction, (Changed<Interaction>, With<Engage>)>,
    cancel: Query<&Interaction, (Changed<Interaction>, With<Cancel>)>,
    ships: Query<(&Ship, &Transform), With<Helmed>>,
    players: Query<&Footing, With<Player>>,
) {
    let now = time.elapsed_secs_f64();
    let mut go = engage.iter().any(|i| *i == Interaction::Pressed)
        || (panel.open && keys.just_pressed(KeyCode::Enter));
    for (interaction, row) in &rows {
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            panel.picked = Some(row.0);
        }
        let right = panel.open && buttons.just_pressed(MouseButton::Right);
        if right && *interaction != Interaction::None {
            panel.picked = Some(row.0);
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

/// Off to a beacon: at the controls of a ship, or on foot to one's ship first. Whether it could.
pub fn set_off(
    autopilot: &mut Autopilot,
    cosmos: &Cosmos,
    passage: &Passage,
    to: u16,
    flown: Option<(&Ship, &Transform)>,
    feet: Frame,
    now: f64,
) -> bool {
    let Some((ship, at)) = flown else {
        autopilot.engage_on_foot(cosmos, to, feet, now);
        return true;
    };
    if passage.holds(now) {
        return false;
    }
    if ship.warp.is_some() {
        let busy = t("Stop first (X)", "Arrêtez d'abord le vaisseau (X)");
        autopilot.notice = Some((busy.into(), now + 3.0));
        return false;
    }
    autopilot.engage(cosmos, to, ship.frame, at.translation, now);
    true
}

/// How near its ship the player asks for its controls, a little short of what the server allows.
const BOARD: f32 = rules::BOARD_REACH - 0.8;
/// Without getting any nearer for so long, the player jumps; then gives up.
const HOP: f64 = 0.7;
const GIVE_UP: f64 = 12.0;

/// The autopilot on foot: the player runs to their ship, by the quickest way through the station or
/// straight over the ground of a world, then takes its controls. X or any step of their own stops it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn walk_to_ship(
    time: Res<Time>,
    session: Res<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    trail: Res<Trail>,
    connection: Option<Res<Connection>>,
    compas: Option<Res<crate::compas::Compas>>,
    helm: Option<ResMut<Helm>>,
    rig: Option<ResMut<CameraRig>>,
    runner: Option<ResMut<player::Autopilot>>,
    mut autopilot: ResMut<Autopilot>,
    players: Query<(&Player, &Transform, &Footing)>,
    ships: Query<(&Ship, &Transform), Without<Player>>,
    mut ran: Local<bool>,
) {
    let (Some(mut helm), Some(mut rig), Some(mut runner), Ok((player, body, footing))) =
        (helm, rig, runner, players.single())
    else {
        return;
    };
    if helm.ship.is_some() || !autopilot.on_foot() {
        if std::mem::take(&mut *ran) {
            *runner = player::Autopilot::default();
        }
        return;
    }
    *ran = true;
    let now = time.elapsed_secs_f64();
    let stop = std::mem::take(&mut helm.stop)
        || keys.just_pressed(KeyCode::KeyX)
        || keys_direction(&keys) != Vec2::ZERO
        || compas.is_some_and(|c| c.active);
    // (The player stops at the next frame.)
    let give_up = |autopilot: &mut Autopilot, why: &str| {
        autopilot.cancel();
        autopilot.notice = Some((why.into(), now + 4.0));
    };
    if stop {
        let off = t("Autopilot off", "Pilote automatique coupé");
        return give_up(&mut autopilot, off);
    }
    let own = ships
        .iter()
        .find(|(s, _)| s.waits_for(&session.name) && s.frame == footing.frame);
    let Some((ship, at)) = own else {
        let gone = t("Your ship is not here", "Votre vaisseau n'est pas ici");
        return give_up(&mut autopilot, gone);
    };
    let here = body.translation;
    let far = here.distance(at.translation);
    if far < BOARD {
        runner.0 = None;
        let asked = autopilot.phase == Phase::Boarding;
        if !asked || now - autopilot.asked_at > 2.0 {
            if asked {
                autopilot.tries += 1;
            }
            if autopilot.tries > 4 {
                let refused = t("The controls are refused", "Commandes refusées");
                return give_up(&mut autopilot, refused);
            }
            autopilot.phase = Phase::Boarding;
            autopilot.asked_at = now;
            if let Some(connection) = &connection {
                helm.ask(connection, ship.id);
            }
        }
        return;
    }
    autopilot.phase = Phase::Walking;
    // How far there is still to go, for knowing whether one gets on.
    let left = trail.left.unwrap_or(far);
    if left < autopilot.nearest - 0.4 {
        autopilot.nearest = left;
        autopilot.stuck_since = now;
    }
    let stuck = now - autopilot.stuck_since;
    if stuck > GIVE_UP {
        let blocked = t("The way is blocked", "Le chemin est bloqué");
        return give_up(&mut autopilot, blocked);
    }
    let flat = here.xz();
    // Along the lane, a little ahead; cell by cell when that does not do.
    let next = if stuck < HOP {
        let nearest = trail
            .way
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.0.distance(flat).total_cmp(&b.1.0.distance(flat)))
            .map_or(0, |(i, _)| i);
        trail
            .way
            .get((nearest + 3).min(trail.way.len().saturating_sub(1)))
            .map(|p| p.0)
    } else {
        trail.steps.iter().copied().find(|p| p.distance(flat) > 0.7)
    };
    let next = next.unwrap_or(at.translation.xz());
    runner.0 = Some(Vec3::new(next.x, 0.0, next.y));
    runner.1 = stuck > HOP && (stuck * 1.2).fract() < 0.1;
    // The view comes round behind the player.
    let mut turn = (player.heading - rig.yaw).rem_euclid(std::f32::consts::TAU);
    if turn > std::f32::consts::PI {
        turn -= std::f32::consts::TAU;
    }
    rig.yaw += turn * (2.0 * time.delta_secs()).min(1.0);
}

/// The list's rows: the picked one lit, the one the ship is at marked, each with its distance.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn refresh_panel(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    origin: Res<Origin>,
    mut panel: ResMut<NavPanel>,
    ships: Query<&Ship, With<Helmed>>,
    players: Query<&Footing, With<Player>>,
    mut kept: Query<(Option<&Kept>, &mut Node), Or<(With<Kept>, With<NoneKept>)>>,
    mut stars: Query<(&Star, &Interaction, &mut ImageNode)>,
    mut rows: Query<(&Row, &Interaction, &mut BackgroundColor, &mut BorderColor)>,
    mut names: Query<(&RowText, &mut TextColor)>,
    mut fars: Query<(&RowFar, &mut Text), Without<EngageText>>,
    mut engages: Query<&mut Text, With<EngageText>>,
) {
    if !panel.open {
        panel.since_refresh = 1.0;
        return;
    }
    for (row, interaction, mut background, mut border) in &mut rows {
        let picked = panel.picked == Some(row.0);
        background.set_if_neq(BackgroundColor(if picked {
            ACCENT.with_alpha(0.24)
        } else if *interaction == Interaction::Hovered {
            Color::srgba(1.0, 1.0, 1.0, 0.08)
        } else {
            Color::NONE
        }));
        border.set_if_neq(BorderColor::all(if picked { ACCENT } else { Color::NONE }));
    }
    for (row, mut node) in &mut kept {
        let seen = match row {
            Some(row) => panel.bookmarks.contains(&row.0),
            None => panel.bookmarks.is_empty(),
        };
        let display = if seen { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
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
    let ship = ships.single().ok();
    if let Ok(mut engage) = engages.single_mut() {
        ui::set_text(
            &mut engage,
            match panel.picked {
                None => t("Pick a place", "Choisissez un lieu"),
                Some(_) => t("Autopilot", "Pilote automatique"),
            },
        );
    }
    panel.since_refresh += time.delta_secs();
    if panel.since_refresh < 0.1 {
        return;
    }
    panel.since_refresh = 0.0;
    let universe = session.universe_time(&time);
    let afoot = players.single().map_or(Frame::Station, |f| f.frame);
    // (On a world's ground, one is at its beacon's place.)
    let frame = match ship.map_or(afoot, |s| s.frame) {
        Frame::Ground { body, .. } => Frame::Beacon(body),
        frame => frame,
    };
    let warping = ship.is_some_and(|s| s.warp.is_some());
    let here_system = cosmos.shown;
    let at_it = |id: u16| !warping && cosmos.nav.beacon(id).is_some_and(|b| b.frame(id) == frame);
    for (row, mut color) in &mut names {
        color.set_if_neq(TextColor(if at_it(row.0) { ui::GO } else { BRIGHT }));
    }
    // Where the view is (in ultra-boost too).
    let here = origin.0;
    for (row, mut text) in &mut fars {
        let Some(beacon) = cosmos.nav.beacon(row.0) else {
            continue;
        };
        let far = if at_it(row.0) {
            t("here", "ici").to_string()
        } else if beacon.system == here_system {
            let there = DVec3::from_array(cosmos.nav.beacon_world(row.0, universe));
            crate::space::distance_text((there - here).length())
        } else {
            t("4.25 ly", "4,25 al").to_string()
        };
        ui::set_text(&mut text, far);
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
struct Streak(Vec3, f32);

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
    for k in 0..180 {
        let a = random() * std::f32::consts::TAU;
        let r = 6.0 + random() * 40.0;
        let z = -420.0 + random() * 440.0;
        commands.spawn((
            InGame,
            Streak(
                Vec3::new(a.cos() * r, a.sin() * r, z),
                (k as f32 + 0.5) / 180.0,
            ),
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
    graphics: Res<crate::graphics::Graphics>,
    mut streaks: Query<(&mut Streak, &mut Transform, &mut Visibility)>,
) {
    // (Not going down to a world, nor up from it.)
    let warping = flown
        .single()
        .is_ok_and(|s| s.warp.is_some_and(|w| w.way == nav::Way::Boost));
    let Ok(camera) = camera.single() else {
        return;
    };
    let dt = time.delta_secs();
    let share = graphics.streaks();
    for (mut streak, mut at, mut seen) in &mut streaks {
        let warping = warping && streak.1 < share;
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

    #[test]
    fn from_deep_in_the_station_to_the_ground_of_proxima_b() {
        let cosmos = Cosmos::default();
        let find = |name: &str| cosmos.nav.beacons.iter().position(|b| b.en == name);
        let b = find("Proxima b").unwrap() as u16;
        let mut autopilot = Autopilot::default();
        autopilot.engage_on_foot(&cosmos, b, Frame::Station, 0.0);
        assert!(autopilot.on_foot() && autopilot.engaged());
        autopilot.phase = Phase::Boarding;
        autopilot.depart(&cosmos, Frame::Station, Vec3::new(6.0, 30.0, -300.0), 1.0);
        assert_eq!(autopilot.legs.len(), 4);
        for phase in [Phase::Approach, Phase::Align, Phase::Landing] {
            autopilot.phase = Phase::Warping;
            autopilot.leg_done(2.0);
            assert_eq!(autopilot.phase, phase);
        }
        autopilot.phase = Phase::Warping;
        autopilot.leg_done(3.0);
        assert_eq!(autopilot.phase, Phase::StepOut);
        autopilot.landed(4.0);
        assert!(!autopilot.engaged() && autopilot.notice.is_some());
        // There already.
        let here = Frame::Ground {
            body: b,
            face: 0,
            cell: [5, 5],
        };
        autopilot.engage_on_foot(&cosmos, b, here, 5.0);
        assert!(!autopilot.engaged());
        // And home again from there, up first.
        autopilot.depart(&cosmos, here, Vec3::ZERO, 6.0);
        autopilot.engage(&cosmos, 0, here, Vec3::ZERO, 6.0);
        assert_eq!(autopilot.phase, Phase::Climbing);
    }
}
