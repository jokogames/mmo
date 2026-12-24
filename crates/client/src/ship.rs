//! Ships: voxels in a grid of their own, built with the Compas and flown.
//!
//! A ship starts as its piloting post, its core: in build mode, N sets one where the Compas
//! aims, turned the way it looks. The ship grows from it as the Compas sets voxels against it,
//! in the station's paints and a quarter of a metre each, like the station. On foot, E near a
//! core takes the controls (one pilot at a time, the server decides), F leaves them, the
//! player then standing on top of the ship, over the deck.
//!
//! At the controls the ship flies in the station's frame, its thrusters holding it against the
//! deck's gravity: ZQSD pushes forward, back and sideways, Space and C up and down, the mouse
//! turns its nose, A and E roll it, Shift is full thrust. Flight assist brings it to rest when
//! nothing is pushed. Its voxels stop on the station's. Speeds are cheated, as everywhere for now.
//!
//! Every ship is kept by the server and seen by everyone; one being flown by someone else glides
//! to where its pilot last said it was.
//!
//! Shift is a boost, not for ever: it empties in a few seconds and fills again slowly while the
//! ship cruises (`rules::Boost`, which the server counts too). Ships stop on the station's voxels,
//! on the giant station's outside, on each other, on the asteroid, the planets, the moons, the
//! belts' rocks and the portals' rings.
//!
//! Out of the station's frame a ship is in a beacon's (see `mmo_protocol::nav`): it is a child of
//! that beacon's entity. In ultra-boost it is placed in the system on its own, where the warp puts
//! it at every moment.
//!
//! Over a world it may land on, a ship is brought down by itself to the ground and stays there, in a
//! frame of that ground's ([`Frame::Ground`]), until it climbs back; its pilot steps out and walks.
//!
//! Every player is given a ship, a shuttle (`mmo_protocol::starter`), waiting on a pad of the
//! hangar while they are aboard: only they fly it, and it cannot be built on. Taking the controls
//! of a ship in the hangar launches it: it rises over the others, turns to the mouth and flies out
//! by itself, then the controls are the pilot's. Near the great asteroid, the left button fires
//! the mining laser (the server fills the hold); back in the hangar, the hold is unloaded into the
//! player's account. Everyone's lasers are seen.

use crate::lang::t;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::nav::{self, Anchor, Frame, Site, Warp};
use mmo_protocol::rules::{self, ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF};
use mmo_protocol::{ClientMessage, MAX_SHIP_DISTANCE, MAX_SHIP_REACH, ServerMessage, ShipPlace};

use crate::space::{Cosmos, Focus, Rails, Step, WorldPos, dquat, dvec};
use crate::system::{Frames, ShipFrame, SystemThing};
use crate::travel::{Autopilot, Passage, Phase};
use crate::voxel::Solid;
use crate::way;

use crate::net::Connection;
use crate::player::{Footing, Player, blocked, ground_under, in_ships};
use crate::station::{Deck, Insides, Station};
use crate::voxel::{Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen, Session};

/// From where the player stands, how near a ship's core they take its controls (a little short of
/// what the server allows).
const REACH: f32 = rules::BOARD_REACH - 0.5;
/// Metres a second, cruising and boosting (a ship's top speed).
const CRUISE: f32 = rules::CRUISE_SPEED;
const FULL: f32 = rules::MAX_SHIP_SPEED;
/// In a portal's pull: how fast a ship gathers speed, and loses it.
const PULLED_ACCELERATION: f32 = 600.0;
/// The voxels of a ship tested against the giant station's outside and other ships, at most.
const COARSE_PROBES: usize = 300;
/// The launch: how fast a ship rises from its pad, and how fast it leaves by the mouth.
const RISE: f32 = 7.0;
const LAUNCH_SPEED: f32 = 70.0;
/// How long another's laser is drawn after the server last said it was on.
const LASER_SHOWN: f64 = 1.2;
/// Radians a second of roll.
const ROLL: f32 = 1.4;
const MOUSE: f32 = 0.0025;
/// How often the pilot says where the ship is.
const REPORT_EVERY: f32 = 0.1;
/// How a ship's push follows what is asked of it (see `Helm::gather`), its turning the mouse, and
/// its nose the way of a trip: shares a second.
const PUSH_GAIN: f32 = 1.4;
const PUSH_LAG: f32 = 4.5;
const SPIN_LAG: f32 = 4.5;
const NOSE_LAG: f32 = 2.2;
/// How quickly a ship flown by someone else catches up with where they said it was.
const GLIDE: f32 = 10.0;
/// The voxels tested against the station's, at most, a frame.
const PROBES: usize = 6_000;
/// The core: an active block of cyan light, the one paint no wheel reaches.
const CORE_COLOR: [f32; 3] = [0.25, 1.6, 2.4];

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShipNews>()
            .init_resource::<HelmInput>()
            .init_resource::<Autopilot>()
            .add_systems(
                OnEnter(Screen::Playing),
                ((start, spawn_beam).after(crate::station::spawn_station),),
            )
            .add_systems(
                Update,
                (
                    news,
                    measure,
                    take_or_leave.run_if(crate::loading::loaded),
                    fly,
                    glide,
                    warp_along,
                    place_in_frames,
                    lasers,
                    place_beam,
                )
                    .chain()
                    .in_set(Step::Physics)
                    .after(crate::compas::apply_remote)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// What the server said about ships, waiting to be applied.
#[derive(Resource, Default)]
pub struct ShipNews(pub Vec<ServerMessage>);

#[derive(Component)]
pub struct Ship {
    pub id: u64,
    pub name: String,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub owner: String,
    pub pilot: Option<String>,
    /// Where its pilot last said it was, when someone else flies it.
    target: Option<Transform>,
    /// How it is turned in space while on a trip's rails: its nose comes round to the way.
    nose: Option<Quat>,
    /// Some of its voxels (all of a small ship), tested against the station's in flight, and
    /// fewer, against the rest.
    probes: Vec<Vec3>,
    coarse: Vec<Vec3>,
    /// How far its farthest voxel is from its core, metres.
    pub extent: f32,
    /// How many voxels it has, its core included.
    pub count: usize,
    /// Its owner's starter ship.
    pub starter: bool,
    /// What it is drawn from, if it was given; whether it has not flown yet, and may be drawn
    /// otherwise.
    pub design: Option<mmo_protocol::shipyard::Design>,
    pub fresh: bool,
    /// Built on a world's ground: the frame it truly stands in, that of the ground under its first
    /// voxel. `frame` is then the one of who looks at it when they are on the same world, for it to
    /// be as solid to them as a ship is.
    pub base: Option<Frame>,
    /// Ore in its hold.
    pub hold: u32,
    /// Until when (game clock) its laser is drawn on the asteroid.
    pub laser_until: f64,
    /// The frame its place is in.
    pub frame: Frame,
    /// Its ultra-boost under way.
    pub warp: Option<Warp>,
}

impl Ship {
    /// Whether it is this player's own ship, waiting for them at the station, at Special's
    /// platform or where it landed.
    pub fn waits_for(&self, name: &str) -> bool {
        let down = self.frame.has_deck() || matches!(self.frame, Frame::Ground { .. });
        self.starter && self.owner == name && down && self.warp.is_none()
    }
}

/// The beam of light over the player's own ship, seen from across the hangar.
#[derive(Component)]
struct OwnBeam;
const BEAM_HEIGHT: f32 = 34.0;

fn spawn_beam(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    // A thin bright core in a wider glow.
    for (radius, alpha) in [(0.12, 0.85), (0.55, 0.22)] {
        commands.spawn((
            InGame,
            OwnBeam,
            Mesh3d(meshes.add(Cylinder::new(radius, BEAM_HEIGHT).mesh().resolution(12))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgba(0.3, 1.0, 0.5, alpha),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                ..default()
            })),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            ChildOf(station),
        ));
    }
}

/// The beam stands over the ship while the player is on foot.
fn place_beam(
    session: Res<Session>,
    helm: Res<Helm>,
    ships: Query<(&Ship, &Transform), Without<OwnBeam>>,
    mut beams: Query<(&mut Transform, &mut Visibility), With<OwnBeam>>,
) {
    let own = ships.iter().find(|(ship, _)| {
        helm.ship.is_none() && ship.waits_for(&session.name) && ship.frame == Frame::Station
    });
    for (mut at, mut seen) in &mut beams {
        seen.set_if_neq(if own.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some((_, ship)) = own {
            at.translation = ship.translation + Vec3::Y * (2.0 + BEAM_HEIGHT / 2.0);
        }
    }
}

/// The ore the player has brought back, all told.
#[derive(Resource, Default)]
pub struct Ore(pub u64);

/// A ship's mining laser: a beam of light, child of the ship, hidden when off.
#[derive(Component)]
struct Laser;

/// The paints a ship is drawn with: the station's, then its core's.
#[derive(Resource)]
pub struct ShipGrid {
    template: Grid,
    pub core: Voxel,
    laser_mesh: Handle<Mesh>,
    laser_material: Handle<StandardMaterial>,
}

impl ShipGrid {
    /// How big a voxel is, metres, and the colour of a paint.
    pub fn voxel(&self) -> f32 {
        self.template.scale
    }

    pub fn color(&self, paint: Voxel) -> [f32; 4] {
        self.template.color(paint)
    }

    /// A new ship's grid: its core alone.
    fn new_grid(&self) -> Grid {
        let mut grid = self.template.clone();
        grid.set(IVec3::ZERO, self.core);
        grid
    }
}

/// Whose controls the player holds, or asked for.
#[derive(Resource, Default)]
pub struct Helm {
    /// The ship flown, once the server said so.
    pub ship: Option<Entity>,
    /// The ship whose controls were asked for, waiting for the server's answer.
    pub asked: Option<u64>,
    pub velocity: Vec3,
    /// How hard its engines push now, and how fast it turns about its own axes: neither changes at
    /// once, a ship has weight.
    push: Vec3,
    spin: Vec3,
    /// How fast lasers move it, on top of its own speed ([`crate::laser`]).
    dragged: Vec3,
    since_report: f32,
    last_sent: Option<ShipPlace>,
    /// A line said to the player for a moment: what, and until when.
    pub said: Option<(String, f64)>,
    /// The launch under way: the waypoints left.
    launch: Vec<Vec3>,
    /// The laser held on the asteroid now, and when mining was last told to the server.
    pub mining: bool,
    since_mine: f32,
    /// The laser held by a capture scenario, as the left button would.
    pub fire: bool,
    /// Where a capture scenario puts the ship, at once (here only).
    pub teleport: Option<Transform>,
    /// Not before then is an unload asked again.
    unload_after: f64,
    /// Its boost, as the server counts it.
    pub boost: rules::Boost,
    /// Asked to stop where it is, out of ultra-boost too (as X does).
    pub stop: bool,
}

impl Helm {
    /// The controls of a ship asked for (as E does).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn ask(&mut self, connection: &Connection, ship: u64) {
        self.asked = Some(ship);
        connection.send(ClientMessage::Pilot { ship: Some(ship) });
    }

    /// Its speed brought toward the one wanted, as hard as `rate` at most: the push itself comes
    /// and goes little by little, and eases off as the speed wanted nears.
    fn gather(&mut self, wanted: Vec3, rate: f32, dt: f32) {
        let push = ((wanted - self.velocity) * PUSH_GAIN).clamp_length_max(rate);
        self.push = self.push.lerp(push, 1.0 - (-PUSH_LAG * dt).exp());
        let top = wanted.length().max(self.velocity.length());
        self.velocity = (self.velocity + self.push * dt).clamp_length_max(top);
    }

    /// The launch's waypoints still ahead (none once the controls are the pilot's).
    pub fn launching(&self) -> usize {
        self.launch.len()
    }
}

/// Whether the player is at a ship's controls.
pub fn piloting(helm: Option<Res<Helm>>) -> bool {
    helm.is_some_and(|h| h.ship.is_some())
}

/// The sticks, set by a capture scenario instead of the keyboard and the mouse: thrust in the
/// ship's frame (-z forward, each axis -1 to 1), turn rates (radians a second about its own x,
/// y, z), full thrust.
#[derive(Resource, Default)]
pub struct HelmInput(pub Option<(Vec3, Vec3, bool)>);

#[cfg(not(target_arch = "wasm32"))]
pub fn place_of(transform: &Transform) -> ShipPlace {
    place_in(transform, Frame::Station)
}

pub fn place_in(transform: &Transform, frame: Frame) -> ShipPlace {
    ShipPlace {
        position: transform.translation.to_array(),
        rotation: transform.rotation.normalize().to_array(),
        frame,
    }
}

fn transform_of(place: &ShipPlace) -> Transform {
    Transform::from_translation(Vec3::from_array(place.position))
        .with_rotation(Quat::from_array(place.rotation).normalize())
}

fn start(
    mut commands: Commands,
    session: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cosmos: ResMut<Cosmos>,
    stations: Query<Entity, With<Station>>,
    insides: Query<&VoxelBody, With<Insides>>,
) {
    let (Ok(station), Ok(insides)) = (stations.single(), insides.single()) else {
        return;
    };
    let mut template = insides.grid.empty_like();
    let core = template.paint(CORE_COLOR, Finish::Screen);
    // A beam a metre long along -z from its start, scaled to its length.
    let laser_mesh = meshes.add(
        Cuboid::new(0.35, 0.35, 1.0)
            .mesh()
            .build()
            .translated_by(Vec3::new(0.0, 0.0, -0.5)),
    );
    let laser_material = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.3, 0.9),
        emissive: LinearRgba::rgb(8.0, 1.2, 7.0),
        unlit: true,
        ..default()
    });
    let paints = ShipGrid {
        template,
        core,
        laser_mesh,
        laser_material,
    };
    commands.insert_resource(Ore(session.welcome.ore));
    let mut helm = Helm::default();
    // Where the player was left: aboard, or on a world.
    cosmos.shown = session
        .welcome
        .place
        .map_or(nav::SOL, |p| cosmos.nav.system_of(p.frame));
    for ship in &session.welcome.ships {
        let entity = spawn_ship(&mut commands, station, &paints, ship);
        // Back at the controls they held when they went, wherever that was.
        if ship.pilot.as_deref() == Some(session.name.as_str()) {
            helm.ship = Some(entity);
            cosmos.shown = cosmos.nav.system_of(ship.place.frame);
        }
    }
    commands.insert_resource(paints);
    commands.insert_resource(helm);
}

fn spawn_ship(
    commands: &mut Commands,
    station: Entity,
    paints: &ShipGrid,
    ship: &mmo_protocol::Ship,
) -> Entity {
    let mut grid = if ship.base {
        paints.template.clone()
    } else {
        paints.new_grid()
    };
    let shape = ship.shape();
    let platform = ship.platform.then(|| {
        let (voxels, _) = mmo_protocol::platform::changed(&ship.voxels, &[]);
        voxels.into_iter().collect::<Vec<_>>()
    });
    for &(at, voxel) in platform.as_deref().unwrap_or(&shape) {
        if (voxel as usize) < paints.core as usize && voxel != 0 {
            grid.set(IVec3::from_array(at), voxel);
        }
    }
    let spawned = commands.spawn((
        InGame,
        Ship {
            id: ship.id,
            name: ship.name.clone(),
            owner: ship.owner.clone(),
            pilot: ship.pilot.clone(),
            target: None,
            nose: None,
            probes: Vec::new(),
            coarse: Vec::new(),
            extent: 0.0,
            count: 1,
            starter: ship.starter,
            design: ship.design,
            fresh: ship.fresh,
            base: ship.base.then_some(ship.place.frame),
            hold: ship.hold,
            laser_until: 0.0,
            frame: ship.place.frame,
            warp: None,
        },
        VoxelBody::new(grid),
        transform_of(&ship.place),
        Visibility::default(),
        ChildOf(station),
        children![(
            Laser,
            Mesh3d(paints.laser_mesh.clone()),
            MeshMaterial3d(paints.laser_material.clone()),
            Transform::default(),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
        )],
    ));
    spawned.id()
}

/// The server's news of ships: new ones, gone ones, moved ones, who pilots which.
#[allow(clippy::too_many_arguments)]
fn news(
    mut commands: Commands,
    mut news: ResMut<ShipNews>,
    session: Res<Session>,
    paints: Option<Res<ShipGrid>>,
    mut helm: ResMut<Helm>,
    mut ore: ResMut<Ore>,
    mut autopilot: ResMut<Autopilot>,
    mut cosmos: ResMut<Cosmos>,
    mut passage: ResMut<Passage>,
    time: Res<Time>,
    stations: Query<Entity, With<Station>>,
    mut ships: Query<(Entity, &mut Ship, &mut Transform)>,
    mut players: Query<(&mut Player, &mut Transform, &mut Footing), Without<Ship>>,
) {
    let (Some(paints), Ok(station)) = (paints, stations.single()) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    // The ships drawn again this frame, not to be found among the others yet.
    let mut drawn: std::collections::HashMap<u64, Entity> = std::collections::HashMap::new();
    for message in news.0.drain(..) {
        let find = |id: u64| ships.iter().find(|(_, s, _)| s.id == id).map(|(e, _, _)| e);
        match message {
            ServerMessage::ShipAdded { ship } => {
                if find(ship.id).is_none() {
                    if ship.owner == session.name && ship.base {
                        helm.said = Some((
                            t(
                                "A base begins here: it stays, and everyone can see it",
                                "Une base commence ici : elle reste, et tout le monde peut la voir",
                            )
                            .into(),
                            now + 6.0,
                        ));
                    } else if ship.owner == session.name
                        && ship.lit.is_empty()
                        && !ship.links.is_empty()
                    {
                        helm.said = Some((
                            t(
                                "Mining drone ready: E on the activator on its roof turns it on",
                                "Drone mineur prêt : E sur l'activateur de son toit pour l'allumer",
                            )
                            .into(),
                            now + 8.0,
                        ));
                    } else if ship.owner == session.name {
                        helm.said = Some((
                            format!(
                                "{} {}",
                                ship.name,
                                t(
                                    ": its helm is in place",
                                    " : son poste de pilotage est posé"
                                )
                            ),
                            now + 4.0,
                        ));
                    }
                    spawn_ship(&mut commands, station, &paints, &ship);
                }
            }
            ServerMessage::Redrawn { ship } => {
                if let Some(old) = drawn.remove(&ship.id).or_else(|| find(ship.id)) {
                    if helm.ship == Some(old) {
                        helm.ship = None;
                    }
                    commands.entity(old).despawn();
                }
                drawn.insert(ship.id, spawn_ship(&mut commands, station, &paints, &ship));
                // Made on the ground one walks on: one stands in its frame from now on, where
                // one was.
                if ship.owner == session.name
                    && let Ok((mut player, mut at, mut footing)) = players.single_mut()
                    && footing.frame != ship.place.frame
                    && let Frame::Ground { body, .. } = ship.place.frame
                    && let Some((_, _, terrain)) = cosmos.nav.body(body)
                    && let Some((there, turn)) = Site::new(terrain, ship.place.frame)
                        .point_of(footing.frame, at.translation.to_array())
                {
                    *footing = Footing::new(ship.place.frame);
                    at.translation = Vec3::from_array(there) + Vec3::Y * 0.3;
                    player.heading += turn;
                    player.grounded = false;
                }
            }
            ServerMessage::ShipRemoved { ship } => {
                if let Some(entity) = find(ship) {
                    if helm.ship == Some(entity) {
                        helm.ship = None;
                    }
                    commands.entity(entity).despawn();
                }
            }
            ServerMessage::ShipMoved { ship, place } => {
                if let Some(entity) = find(ship)
                    && helm.ship != Some(entity)
                    && let Ok((_, mut s, mut at)) = ships.get_mut(entity)
                {
                    if s.frame != place.frame && s.warp.is_none() {
                        // Elsewhere now: there at once.
                        s.frame = place.frame;
                        *at = transform_of(&place);
                    }
                    if s.warp.is_none() {
                        s.target = Some(transform_of(&place));
                    }
                }
            }
            ServerMessage::ShipWarped { ship, warp } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                if let Ok((_, mut s, _)) = ships.get_mut(entity) {
                    s.warp = Some(warp);
                    s.target = None;
                    commands
                        .entity(entity)
                        .remove::<ChildOf>()
                        .insert(WorldPos::default());
                }
                if helm.ship == Some(entity) {
                    if autopilot.engaged() {
                        autopilot.phase = Phase::Warping;
                    } else {
                        // Called off while the server was being asked.
                        helm.stop = true;
                    }
                }
            }
            ServerMessage::ShipPlaced { ship, place } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                let mine = helm.ship == Some(entity);
                let Ok((_, mut s, mut at)) = ships.get_mut(entity) else {
                    continue;
                };
                if mine && cosmos.nav.system_of(place.frame) != cosmos.nav.system_of(s.frame) {
                    // Through the portal: there once the view is covered (below).
                    passage.arrive(place, now);
                    continue;
                }
                s.frame = place.frame;
                s.warp = None;
                s.target = None;
                *at = transform_of(&place);
                commands.entity(entity).remove::<WorldPos>();
                if mine {
                    // Stopped on the way.
                    helm.velocity = Vec3::ZERO;
                    helm.last_sent = None;
                    helm.stop = false;
                    autopilot.cancel();
                    helm.said = Some((
                        t("Out of ultra-boost", "Ultra-boost coupé").into(),
                        now + 3.0,
                    ));
                }
            }
            ServerMessage::Piloted { ship, pilot } => {
                let Some(entity) = find(ship) else {
                    continue;
                };
                let mine = pilot.as_deref() == Some(session.name.as_str());
                let mut at = None;
                if let Ok((_, mut s, t)) = ships.get_mut(entity) {
                    s.pilot = pilot.clone();
                    if mine {
                        s.target = None;
                    }
                    at = (s.frame == Frame::Station).then_some(t.translation);
                }
                if mine && helm.asked == Some(ship) {
                    helm.asked = None;
                    helm.ship = Some(entity);
                    helm.velocity = Vec3::ZERO;
                    helm.last_sent = None;
                    if autopilot.phase != Phase::Boarding {
                        autopilot.cancel();
                    }
                    // In the hangar: out by itself, over the others, through the mouth.
                    helm.launch = match at {
                        Some(p) if rules::in_hangar(p.to_array()) => launch_path(p),
                        _ => Vec::new(),
                    };
                } else if !mine && helm.asked == Some(ship) {
                    helm.asked = None;
                    if let Some(other) = pilot {
                        helm.said = Some((
                            format!("{} {other}", t("At the helm:", "Aux commandes :")),
                            now + 3.0,
                        ));
                    }
                } else if !mine && helm.ship == Some(entity) {
                    // The server took them away (a connection that came back, say).
                    helm.ship = None;
                }
            }
            ServerMessage::Hold {
                ship,
                ore: held,
                mining,
            } => {
                if let Some(entity) = find(ship)
                    && let Ok((_, mut s, _)) = ships.get_mut(entity)
                {
                    s.hold = held;
                    if mining {
                        s.laser_until = now + LASER_SHOWN;
                    }
                }
            }
            ServerMessage::Delivered { owner, ore: total } if owner == session.name => {
                let brought = total.saturating_sub(ore.0);
                ore.0 = total;
                helm.said = Some((
                    format!(
                        "{} +{brought}  ·  {total} {}",
                        t("Drone unloaded:", "Drone déchargé :"),
                        t("all told", "au total")
                    ),
                    now + 5.0,
                ));
            }
            ServerMessage::Account { ore: total } => {
                let brought = total.saturating_sub(ore.0);
                ore.0 = total;
                helm.said = Some((
                    format!(
                        "+{brought} {}  ·  {total} {}",
                        t("ore unloaded", "minerai déchargé"),
                        t("all told", "au total")
                    ),
                    now + 5.0,
                ));
            }
            _ => {}
        }
    }
    // Out of the portal, at the speed it went in, on.
    if let Some(place) = passage.emerge(now)
        && let Some(entity) = helm.ship
        && let Ok((_, mut s, mut at)) = ships.get_mut(entity)
    {
        s.frame = place.frame;
        s.target = None;
        *at = transform_of(&place);
        let speed = helm.velocity.length();
        helm.velocity = at.rotation * Vec3::NEG_Z * speed;
        helm.last_sent = None;
        cosmos.shown = cosmos.nav.system_of(place.frame);
        if matches!(autopilot.phase, Phase::Jumping | Phase::Approach) {
            autopilot.leg_done(now);
        }
    }
}

/// The way out of the hangar from where a ship is: up over the others, then out by the mouth and
/// on a little (the rules' launch path).
fn launch_path(from: Vec3) -> Vec<Vec3> {
    let mut path: Vec<Vec3> = rules::launch_path(from.to_array())
        .into_iter()
        .map(Vec3::from_array)
        .collect();
    if let Some(last) = path.last().copied() {
        path.push(last + Vec3::new(0.0, 20.0, -120.0));
    }
    path
}

/// A ship's size and the voxels tested in flight, measured again when it changed.
fn measure(mut ships: Query<(&VoxelBody, &mut Ship), Changed<VoxelBody>>) {
    for (body, mut ship) in &mut ships {
        let grid = &body.grid;
        let cells: Vec<IVec3> = grid.voxels().map(|(p, _)| p).collect();
        let stride = cells.len().div_ceil(PROBES).max(1);
        ship.count = cells.len();
        ship.extent = cells
            .iter()
            .map(|c| grid.center(*c).length() + grid.scale)
            .fold(0.0, f32::max);
        ship.probes = cells
            .iter()
            .step_by(stride)
            .map(|c| grid.center(*c))
            .collect();
        let stride = cells.len().div_ceil(COARSE_PROBES).max(1);
        ship.coarse = cells
            .iter()
            .step_by(stride)
            .map(|c| grid.center(*c))
            .collect();
    }
}

/// Whether a ship, put there, would have a voxel inside one of the station's.
fn collides(at: &Transform, probes: &[Vec3], station: &Grid) -> bool {
    probes
        .iter()
        .any(|p| station.at_point(at.transform_point(*p)) != crate::voxel::AIR)
}

/// E (or F) on foot near a core: the controls asked for. F at the controls: they are left, the player
/// standing on the ship, if it is over the deck.
#[allow(clippy::too_many_arguments)]
fn take_or_leave(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    session: Res<Session>,
    (deck, activator): (Res<Deck>, Res<crate::logic::Aimed>),
    mut helm: ResMut<Helm>,
    mut rig: ResMut<crate::player::CameraRig>,
    compas: Option<Res<crate::compas::Compas>>,
    mut autopilot: ResMut<Autopilot>,
    cosmos: Res<Cosmos>,
    mut players: Query<(&mut Player, &mut Transform, &mut Visibility, &mut Footing)>,
    ships: Boarded,
    insides: Query<&VoxelBody, (With<Insides>, Without<Ship>)>,
) {
    let now = time.elapsed_secs_f64();
    // (E rolls the ship in flight: it only takes the controls, F takes and leaves them.)
    // Landed, E leaves them too; the autopilot does, once there.
    let landed = helm
        .ship
        .and_then(|e| ships.get(e).ok())
        .is_some_and(|(_, s, ..)| matches!(s.frame, Frame::Ground { .. }) && s.warp.is_none());
    let pressed = keys.just_pressed(KeyCode::KeyF)
        || ((helm.ship.is_none() && !activator.0 || landed) && keys.just_pressed(KeyCode::KeyE))
        || (landed && autopilot.phase == Phase::StepOut);
    if !pressed || compas.is_some_and(|c| c.active) {
        return;
    }
    let (Ok((mut player, mut body, mut seen, mut footing)), Ok(insides)) =
        (players.single_mut(), insides.single())
    else {
        return;
    };
    let send = |message| {
        if let Some(connection) = &connection {
            connection.send(message);
        }
    };
    if let Some(entity) = helm.ship {
        let Ok((_, ship, at, _)) = ships.get(entity) else {
            helm.ship = None;
            return;
        };
        if !helm.launch.is_empty() {
            return;
        }
        if landed && let Frame::Ground { body: world, .. } = ship.frame {
            let Some((_, _, terrain)) = cosmos.nav.body(world) else {
                return;
            };
            send(ClientMessage::Pilot { ship: None });
            helm.ship = None;
            body.translation = beside_landed(&Site::new(terrain, ship.frame), at, &ships);
            *footing = Footing::new(ship.frame);
            player.velocity = Vec3::ZERO;
            player.grounded = true;
            // Facing the open ground, the ship beside.
            let forward = at.rotation * Vec3::NEG_Z;
            player.heading = (-forward.x).atan2(-forward.z);
            rig.yaw = player.heading;
            rig.pitch = -0.12;
            *seen = Visibility::Inherited;
            autopilot.landed(now);
            return;
        }
        if !ship.frame.has_deck() || ship.warp.is_some() {
            helm.said = Some((
                t(
                    "Nowhere to step off out here: back to the station first",
                    "Nulle part où descendre ici : revenez d'abord à la station",
                )
                .into(),
                now + 3.0,
            ));
            return;
        }
        // On the ship's top, straight over its core: the first place the body fits.
        let aboard = ship.frame == Frame::Station;
        let others = ships_in(ship.frame, &ships);
        let core = at.translation;
        let out = (0..400)
            .map(|k| core + Vec3::Y * (k as f32 * 0.25 - 0.5))
            .find(|p| {
                if aboard {
                    !blocked(*p, &insides.grid, &others)
                } else {
                    !in_ships(*p, &others)
                }
            });
        let over = |p: &Vec3| {
            p.y > -2.0
                && if aboard {
                    deck.on_deck(p.x, p.z, 0.35)
                } else {
                    mmo_protocol::platform::is_over(p.to_array())
                }
        };
        match out.filter(over) {
            Some(p) => {
                send(ClientMessage::ShipMoved {
                    ship: ship.id,
                    place: place_in(at, ship.frame),
                });
                *footing = Footing::new(ship.frame);
                send(ClientMessage::Pilot { ship: None });
                helm.ship = None;
                body.translation = p;
                player.velocity = Vec3::ZERO;
                player.grounded = false;
                let forward = at.rotation * Vec3::NEG_Z;
                player.heading = (-forward.x).atan2(-forward.z);
                rig.yaw = player.heading;
                rig.pitch = -0.25;
                *seen = Visibility::Inherited;
            }
            None => {
                helm.said = Some((
                    t(
                        "Bring the ship back over the deck to step off",
                        "Ramenez le vaisseau au-dessus du pont pour en descendre",
                    )
                    .into(),
                    now + 3.0,
                ));
            }
        }
        return;
    }
    let near = in_reach(
        ships
            .iter()
            .filter(|(_, s, ..)| s.frame == footing.frame && s.warp.is_none())
            .map(|(_, s, t, _)| (s, t.translation)),
        body.translation,
        &session.name,
    );
    if let Some(ship) = near {
        helm.asked = Some(ship.id);
        send(ClientMessage::Pilot {
            ship: Some(ship.id),
        });
    }
}

type Boarded<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Ship,
        &'static Transform,
        &'static VoxelBody,
    ),
    Without<Player>,
>;

/// The ships standing in a frame, their voxels and where they are.
fn ships_in<'a>(frame: Frame, ships: &'a Boarded) -> Vec<(&'a Grid, &'a Transform)> {
    ships
        .iter()
        .filter(|(_, s, ..)| s.frame == frame && s.warp.is_none())
        .map(|(_, _, t, b)| (&b.grid, t))
        .collect()
}

/// Where one steps out of a ship landed: on the ground beside it, where the body fits.
fn beside_landed(site: &Site, ship: &Transform, ships: &Boarded) -> Vec3 {
    let standing = ships_in(site.frame, ships);
    let reach = rules::boarding_spot([0.0; 3])[0];
    let spots: Vec<Vec3> = (0..12)
        .map(|k| {
            // To its right first, then round it.
            let turn = if k % 2 == 0 { k / 2 } else { 11 - k / 2 };
            let way = Quat::from_rotation_y(turn as f32 / 12.0 * std::f32::consts::TAU);
            let spot = ship.translation + ship.rotation * (way * Vec3::X) * reach;
            let half = Vec2::splat(0.35);
            spot.with_y(ground_under(site, spot.xz() - half, spot.xz() + half))
        })
        .collect();
    spots
        .iter()
        .copied()
        .find(|p| {
            !in_ships(*p, &standing) && (p.y + rules::PAD_HEIGHT - ship.translation.y).abs() < 2.0
        })
        .unwrap_or(spots[0])
}

/// What a ship flies among, in the frame it is in: spheres (the asteroid, planets, moons, the
/// belts' rocks) and a portal's rings (their radius and their tube's).
struct Obstacles {
    spheres: Vec<(Vec3, f32)>,
    /// The portal's: where, turned how (in its xy plane).
    rings: Vec<(Transform, f32, f32)>,
}

/// The box the station's deck and its rooms fill, in its frame.
const INSIDES: (Vec3, Vec3) = (
    Vec3::new(-125.0, -12.0, -225.0),
    Vec3::new(140.0, 45.0, 95.0),
);

/// The obstacles of a frame at `now`.
fn obstacles(cosmos: &Cosmos, frame: Frame, now: f64) -> Obstacles {
    let mut spheres = Vec::new();
    let mut rings = Vec::new();
    match frame {
        Frame::Station => spheres.push((
            Vec3::from_array(ASTEROID_CENTER),
            ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF),
        )),
        // Landed, it stays where it is.
        Frame::Ground { .. } => {}
        Frame::Beacon(_) | Frame::Open { .. } => {
            let (origin, turn) = cosmos.nav.frame_at(frame, now);
            let back = dquat(turn).inverse();
            let local =
                |at: [f64; 3]| back * (DVec3::from_array(at) - DVec3::from_array(origin)).as_vec3();
            let system = cosmos.system();
            if let Frame::Beacon(id) = frame
                && let Some(beacon) = cosmos.nav.beacon(id)
            {
                match beacon.anchor {
                    Anchor::Belt(belt) => spheres.extend(crate::system::belt_rocks(belt)),
                    Anchor::Portal(_) => {
                        rings.push((Transform::IDENTITY, nav::PORTAL_RADIUS, nav::PORTAL_TUBE));
                    }
                    Anchor::Sight(i) => spheres.extend(crate::sights::solid(i)),
                    _ => {}
                }
            }
            spheres.push((local([0.0; 3]), system.star.radius as f32 * 1.05));
            for (i, planet) in system.planets.iter().enumerate() {
                let at = system.planet_state(i, now).position;
                // Over its highest ground, in its upper air: lower, only landing ships go.
                spheres.push((local(at), (planet.radius + nav::AIR_TOP * 0.8) as f32));
            }
            let here = match frame {
                Frame::Beacon(id) => cosmos.nav.beacon(id).map(|b| b.anchor),
                _ => None,
            };
            for (i, moon) in cosmos.nav.moons(cosmos.shown).iter().enumerate() {
                // (Of the crumbs, only the one whose beacon this is.)
                if moon.round() || here == Some(Anchor::Moon(i)) {
                    let at = cosmos.nav.moon_position(cosmos.shown, i, now);
                    let clear = moon.radius * 1.15 + 300.0;
                    spheres.push((local(at), clear as f32));
                }
            }
        }
    }
    Obstacles { spheres, rings }
}

/// A ship's middle kept out of the obstacles, `clear` metres off them, sliding along: where it
/// ends, its speed losing what went into them.
fn keep_out(obstacles: &Obstacles, clear: f32, mut position: Vec3, velocity: &mut Vec3) -> Vec3 {
    for &(center, radius) in &obstacles.spheres {
        let off = position - center;
        let room = radius + clear;
        if off.length_squared() < room * room {
            let out = off.normalize_or(Vec3::Y);
            position = center + out * room;
            *velocity -= out * velocity.dot(out).min(0.0);
        }
    }
    for (gate, radius, tube) in &obstacles.rings {
        // The nearest point of the ring's middle circle (in its own xy plane).
        let local = gate.rotation.inverse() * (position - gate.translation);
        let on = local.xy().normalize_or(Vec2::X) * *radius;
        let near = gate.translation + gate.rotation * on.extend(0.0);
        let off = position - near;
        let room = tube + clear;
        if off.length_squared() < room * room {
            let out = off.normalize_or(Vec3::Z);
            position = near + out * room;
            *velocity -= out * velocity.dot(out).min(0.0);
        }
    }
    position
}

/// A ship's voxels against another body's: a grid, and how to go from the ship's frame to it.
struct Against<'a> {
    grid: &'a Grid,
    into: bevy::math::Affine3A,
}

fn collides_with(at: &Transform, probes: &[Vec3], against: &Against) -> bool {
    probes.iter().any(|p| {
        let there = against.into.transform_point3(at.transform_point(*p));
        against.grid.at_point(there) != crate::voxel::AIR
    })
}

type OtherShip<'a> = (
    Entity,
    &'a Ship,
    &'a Transform,
    &'a VoxelBody,
    Option<&'a ChildOf>,
);

/// At the controls: the ship pushed and turned (or flown by the autopilot), stopped by what it
/// meets, its place told to the server.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fly(
    time: Res<Time>,
    session: Res<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    input: Res<HelmInput>,
    cosmos: Res<Cosmos>,
    windows: Query<&CursorOptions, With<PrimaryWindow>>,
    connection: Option<Res<Connection>>,
    mut helm: ResMut<Helm>,
    mut autopilot: ResMut<Autopilot>,
    mut passage: ResMut<Passage>,
    mut ships: Query<(&Ship, &mut Transform, Option<&ChildOf>), With<Helmed>>,
    others: Query<OtherShip, Without<Helmed>>,
    (insides, solids, stations, fired, graphics): (
        Query<&VoxelBody, With<Insides>>,
        Query<(&Solid, &GlobalTransform)>,
        Query<&GlobalTransform, With<Station>>,
        Res<crate::laser::Fired>,
        Res<crate::graphics::Graphics>,
    ),
    mut players: Query<(&mut Visibility, &mut Footing), With<Player>>,
) {
    // The body is in the seat: out of sight; back when the controls are left, however.
    if let Ok((mut seen, mut footing)) = players.single_mut() {
        if helm.ship.is_some() && footing.frame != Frame::Station {
            *footing = Footing::new(Frame::Station);
        }
        seen.set_if_neq(if helm.ship.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    let Some(entity) = helm.ship else {
        if !autopilot.on_foot() {
            autopilot.cancel();
        }
        return;
    };
    // (Marked as the ship flown a frame after the controls are taken.)
    let (Ok((ship, mut at, parent)), Ok(insides)) = (ships.get_mut(entity), insides.single())
    else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let now = time.elapsed_secs_f64();
    let universe = session.universe_time(&time);
    helm.mining = false;
    let send = |message| {
        if let Some(connection) = &connection {
            connection.send(message);
        }
    };
    // X stops whatever the ship is doing.
    let stop = std::mem::take(&mut helm.stop) || keys.just_pressed(KeyCode::KeyX);
    // In ultra-boost the warp flies it, until it is there or stopped; down to a world or up from it
    // too, but nothing stops it in the air.
    if let Some(warp) = &ship.warp {
        helm.velocity = Vec3::ZERO;
        if stop && !cosmos.nav.may_stop(warp, universe) {
            helm.said = Some((
                t(
                    "Crossing the atmosphere: it cannot be stopped",
                    "Traversée de l'atmosphère : impossible d'arrêter",
                )
                .into(),
                now + 3.0,
            ));
        } else if stop {
            send(ClientMessage::Stop { ship: ship.id });
        }
        return;
    }
    // Through the portal: straight on, then held while in between.
    if passage.holds(now) {
        if stop {
            autopilot.cancel();
        }
        if !passage.in_tunnel(now) {
            at.translation += helm.velocity * dt;
            if nav::in_portal(at.translation.to_array()) && passage.ask(now) {
                // Where it is first, for the server to know it in the ring.
                helm.since_report = REPORT_EVERY;
                report(&mut helm, &connection, ship.id, &at, ship.frame, dt);
                send(ClientMessage::Jump { ship: ship.id });
            }
        }
        return;
    }
    if let Some(put) = helm.teleport.take() {
        *at = put;
        helm.velocity = Vec3::ZERO;
    }
    let frame = ship.frame;

    // Launching: the ship flies itself out of the hangar, its nose turning to the mouth.
    if let Some(&next) = helm.launch.first() {
        let rising = helm.launch.len() == 3;
        let top = if rising { RISE } else { LAUNCH_SPEED };
        let to = next - at.translation;
        helm.gather(to.normalize_or_zero() * top, 22.0, dt);
        at.translation += helm.velocity * dt;
        // Round the corners, not stopped at them.
        if to.length() < if rising { 2.5 } else { 12.0 }
            || to.dot(helm.velocity) < 0.0 && to.length() < 30.0
        {
            helm.launch.remove(0);
        }
        // Its nose comes round as it gets under way.
        let k = (helm.velocity.length() / 5.0).min(1.0) * 1.6 * dt;
        at.rotation = at.rotation.slerp(Quat::IDENTITY, k.min(1.0));
        report(&mut helm, &connection, ship.id, &at, frame, dt);
        return;
    }

    // Out of the hangar (or not in it): the trip begun on foot goes on.
    if autopilot.phase == Phase::Boarding {
        autopilot.depart(&cosmos, frame, at.translation, now);
    }
    if let Frame::Ground { body, .. } = frame {
        // Landed: it stays there until asked to climb.
        helm.velocity = Vec3::ZERO;
        if !autopilot.engaged() {
            if keys.just_pressed(KeyCode::Space) {
                autopilot.climb(body);
            }
        } else if stop {
            autopilot.cancel();
            helm.said = Some((
                t("Autopilot off", "Pilote automatique coupé").into(),
                now + 2.5,
            ));
        } else {
            let velocity = helm.velocity;
            autopilot.steer(
                &cosmos,
                frame,
                &at,
                velocity,
                universe,
                now,
                dt,
                &mut |message| send(message),
                ship.id,
                &|_, reach| reach,
            );
        }
        return;
    }

    let pulled = frame != Frame::Station
        && matches!(frame, Frame::Beacon(id) if cosmos.nav.beacon(id).is_some_and(|b| matches!(b.anchor, Anchor::Portal(_))))
        && at.translation.length() < nav::PORTAL_ZONE;
    let (mut wish, mut turn, mut full) = match input.0 {
        Some(sticks) => sticks,
        None => {
            let held = windows
                .single()
                .is_ok_and(|c| c.grab_mode == CursorGrabMode::Locked);
            let mut wish = Vec3::ZERO;
            let axis = |plus: &[KeyCode], minus: &[KeyCode]| {
                keys.any_pressed(plus.iter().copied()) as i32 as f32
                    - keys.any_pressed(minus.iter().copied()) as i32 as f32
            };
            wish.z = axis(
                &[KeyCode::KeyS, KeyCode::ArrowDown],
                &[KeyCode::KeyW, KeyCode::ArrowUp],
            );
            wish.x = axis(
                &[KeyCode::KeyD, KeyCode::ArrowRight],
                &[KeyCode::KeyA, KeyCode::ArrowLeft],
            );
            wish.y = axis(
                &[KeyCode::Space],
                &[KeyCode::KeyC, KeyCode::ControlLeft, KeyCode::ControlRight],
            );
            let mut turn = Vec3::ZERO;
            if held && dt > 0.0 {
                let moved = motion.delta * graphics.mouse() * MOUSE;
                turn.x = -moved.y / dt;
                turn.y = -moved.x / dt;
            }
            // A and E on AZERTY (Q and E on QWERTY).
            turn.z = axis(&[KeyCode::KeyQ], &[KeyCode::KeyE]) * ROLL;
            let full = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            (wish, turn, full)
        }
    };

    // How far a way is clear before the ship: of the bodies, of the station and all that is
    // outside it, of the other ships.
    let spheres = obstacles(&cosmos, frame, universe);
    let here = at.translation;
    let own = parent.map(|p| p.parent());
    let place = stations.single().ok().filter(|_| frame == Frame::Station);
    let free = |way: Vec3, reach: f32| {
        let mut clear = reach;
        for (center, radius) in &spheres.spheres {
            clear = clear.min(way::to_ball(here, way, *center, radius + ship.extent * 2.0));
        }
        for (other, s, t, _, theirs) in &others {
            if other != entity && s.warp.is_none() && theirs.map(|p| p.parent()) == own {
                let room = s.extent + ship.extent * 1.5;
                clear = clear.min(way::to_ball(here, way, t.translation, room));
            }
        }
        let Some(station) = place else {
            return clear;
        };
        // The middle and four points about it: a ship is wide.
        let (a, b) = way.any_orthonormal_pair();
        let wide = ship.extent * 1.4;
        let mut meet = |grid: &Grid, into: bevy::math::Affine3A, min: Vec3, max: Vec3| {
            let dir = into.transform_vector3(way);
            let middle = into.transform_point3(here);
            let room = Vec3::splat(wide);
            if way::through_box(middle, dir, min - room, max + room)
                .is_none_or(|(enter, _)| enter > clear)
            {
                return;
            }
            for aside in [Vec3::ZERO, a, -a, b, -b] {
                let from = into.transform_point3(here + aside * wide);
                let Some((enter, leave)) = way::through_box(from, dir, min, max) else {
                    continue;
                };
                let last = leave.min(clear);
                if enter >= last {
                    continue;
                }
                if let Some((cell, _)) = grid.raycast(from + dir * enter, dir, last - enter) {
                    clear = clear.min((grid.center(cell) - from).dot(dir).max(0.0));
                }
            }
        };
        for (solid, global) in &solids {
            let into = global.affine().inverse() * station.affine();
            meet(&solid.grid, into, solid.min, solid.max);
        }
        let (min, max) = INSIDES;
        meet(&insides.grid, bevy::math::Affine3A::IDENTITY, min, max);
        clear
    };

    // The autopilot flies instead, until it is done or the pilot takes over.
    let mut rotation = at.rotation;
    if autopilot.engaged() {
        if stop || (input.0.is_none() && wish != Vec3::ZERO) {
            autopilot.cancel();
            helm.said = Some((
                t("Autopilot off", "Pilote automatique coupé").into(),
                now + 2.5,
            ));
        } else if let Some((w, r, f)) = autopilot.steer(
            &cosmos,
            frame,
            &at,
            helm.velocity,
            universe,
            now,
            dt,
            &mut |message| send(message),
            ship.id,
            &free,
        ) {
            wish = w;
            turn = Vec3::ZERO;
            rotation = r;
            full = f;
        }
        // (A leap's begins when the server takes the ship: see `news`. Begun on asking, a refusal
        // would be a white flash for nothing.)
        if autopilot.phase == Phase::Jumping && nav::in_portal(at.translation.to_array()) && pulled
        {
            passage.begin(now);
        }
    } else if pulled && wish.z < 0.0 && nav::in_portal(at.translation.to_array()) {
        // Flown into the ring by hand.
        passage.begin(now);
    }
    // It comes into a turn, and out of it.
    let spin = helm.spin.lerp(turn, 1.0 - (-SPIN_LAG * dt).exp());
    helm.spin = spin;
    let rotation = (rotation
        * Quat::from_rotation_y(spin.y * dt)
        * Quat::from_rotation_x(spin.x * dt)
        * Quat::from_rotation_z(spin.z * dt))
    .normalize();

    // Cruising, or boosting while the boost lasts; in a portal's pull, faster still.
    let boosting = full && helm.boost.left > 0.0 && !pulled;
    let (top, gather) = if pulled && full {
        (nav::PORTAL_SPEED, PULLED_ACCELERATION)
    } else if boosting {
        (FULL, rules::BOOST_ACCELERATION)
    } else {
        (CRUISE, rules::CRUISE_ACCELERATION)
    };
    let wanted = rotation * wish.clamp(Vec3::splat(-1.0), Vec3::ONE) * top;
    let braking = if pulled {
        PULLED_ACCELERATION
    } else {
        rules::BRAKING
    };
    let rate = if wanted.length() + 0.5 < helm.velocity.length() {
        braking
    } else {
        gather
    };
    helm.gather(wanted, rate, dt);
    let speed = helm.velocity.length();
    helm.boost.step(
        !pulled && speed > CRUISE * rules::BOOSTING_ABOVE.min(1.05),
        dt,
    );
    // Drawn or driven by the lasers that meet it.
    let lasers = fired.on(entity);
    helm.dragged = Vec3::from_array(mmo_protocol::laser::eased(
        helm.dragged.to_array(),
        lasers.unwrap_or_default().to_array(),
        dt,
    ));
    if lasers.is_some() && helm.said.as_ref().is_none_or(|(_, until)| *until < now) {
        let said = t("Held by a laser", "Pris dans un laser");
        helm.said = Some((said.into(), now + 1.0));
    }
    let mut position = at.translation + (helm.velocity + helm.dragged) * dt;
    let limit = MAX_SHIP_DISTANCE * 0.99;
    if position.length() > limit {
        position = position.normalize() * limit;
        helm.velocity = Vec3::ZERO;
    }
    // Kept off the asteroid, the planets, the moons, the rocks and the rings, sliding along.
    let obstacles = obstacles(&cosmos, frame, universe);
    let mut velocity = helm.velocity;
    position = keep_out(&obstacles, ship.extent, position, &mut velocity);
    helm.velocity = velocity;

    // The laser, held on the asteroid within range; the hold, unloaded in the hangar.
    let aimed = windows
        .single()
        .is_ok_and(|c| c.grab_mode == CursorGrabMode::Locked);
    let held = (aimed && buttons.pressed(MouseButton::Left)) || helm.fire;
    let home = frame == Frame::Station;
    if held && may_mine(frame, position) && ship.hold < rules::HOLD {
        helm.mining = true;
        helm.since_mine += dt;
        if helm.since_mine >= rules::MINING_TICK {
            helm.since_mine = 0.0;
            send(ClientMessage::Mine { ship: ship.id });
        }
    } else {
        helm.since_mine = rules::MINING_TICK;
    }
    if home && ship.hold > 0 && rules::in_hangar(position.to_array()) && now > helm.unload_after {
        helm.unload_after = now + 2.0;
        send(ClientMessage::Unload { ship: ship.id });
    }

    // Stopped by the station's voxels and the giant station's, and by the other ships in the same
    // frame; a ship already in them (something was built through it) flies out freely.
    let here = *at;
    let parent = parent.map(|p| p.parent());
    let mut against: Vec<Against> = Vec::new();
    for (other, s, t, body, theirs) in &others {
        if other == entity
            || s.warp.is_some()
            || theirs.map(|p| p.parent()) != parent
            || t.translation.distance(position) > s.extent + ship.extent + 4.0
        {
            continue;
        }
        let into = Transform::from_translation(t.translation)
            .with_rotation(t.rotation)
            .compute_affine()
            .inverse();
        against.push(Against {
            grid: &body.grid,
            into,
        });
    }
    if home && let Ok(station) = stations.single() {
        for (solid, global) in &solids {
            let into = global.affine().inverse() * station.affine();
            let inside = into.transform_point3(position);
            let reach = Vec3::splat(ship.extent + solid.grid.scale);
            if inside.cmpge(solid.min - reach).all() && inside.cmple(solid.max + reach).all() {
                against.push(Against {
                    grid: &solid.grid,
                    into,
                });
            }
        }
    }
    let grid = if home { Some(&insides.grid) } else { None };
    let probes = &ship.probes;
    let coarse = &ship.coarse;
    let hit = |t: &Transform| {
        grid.is_some_and(|g| collides(t, probes, g))
            || against.iter().any(|a| collides_with(t, coarse, a))
    };
    let try_at = |translation: Vec3, rotation: Quat| Transform {
        translation,
        rotation,
        scale: Vec3::ONE,
    };
    let (translation, rotation) = if hit(&here) || !hit(&try_at(position, rotation)) {
        (position, rotation)
    } else if !hit(&try_at(position, here.rotation)) {
        (position, here.rotation)
    } else {
        // Along whichever axes are free, so it slides on what it touches.
        let mut slid = here.translation;
        for axis in 0..3 {
            let mut moved = slid;
            moved[axis] = position[axis];
            if hit(&try_at(moved, here.rotation)) {
                helm.velocity[axis] = 0.0;
                helm.dragged[axis] = 0.0;
            } else {
                slid = moved;
            }
        }
        let turned = if hit(&try_at(slid, rotation)) {
            here.rotation
        } else {
            rotation
        };
        (slid, turned)
    };
    at.translation = translation;
    at.rotation = rotation;
    report(&mut helm, &connection, ship.id, &at, frame, dt);
}

/// Where the ship is, told to the server a few times a second while it moves.
fn report(
    helm: &mut Helm,
    connection: &Option<Res<Connection>>,
    ship: u64,
    at: &Transform,
    frame: Frame,
    dt: f32,
) {
    helm.since_report += dt;
    if helm.since_report < REPORT_EVERY {
        return;
    }
    helm.since_report = 0.0;
    let place = place_in(at, frame);
    if helm.last_sent == Some(place) {
        return;
    }
    helm.last_sent = Some(place);
    if let Some(connection) = connection {
        connection.send(ClientMessage::ShipMoved { ship, place });
    }
}

/// The ship the player flies.
#[derive(Component)]
pub struct Helmed;

/// Ships in ultra-boost, placed where their warp puts them (the pilot's at the floating origin);
/// at its end, at their arrival in the beacon's frame.
fn warp_along(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut helm: ResMut<Helm>,
    mut autopilot: ResMut<Autopilot>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut Transform,
        &GlobalTransform,
        Option<&mut WorldPos>,
    )>,
) {
    let k = 1.0 - (-NOSE_LAG * time.delta_secs()).exp();
    let universe = session.universe_time(&time);
    let now = time.elapsed_secs_f64();
    for (entity, mut ship, mut at, seen, position) in &mut ships {
        let Some(warp) = ship.warp else {
            ship.nose = None;
            continue;
        };
        let Some(arrival) = cosmos.nav.arrival_place(&warp, ship.id) else {
            ship.warp = None;
            continue;
        };
        if universe >= warp.start + warp.duration {
            ship.warp = None;
            ship.frame = arrival.frame;
            ship.target = None;
            *at = transform_of(&arrival);
            let boosted = warp.way == nav::Way::Boost;
            // (Before Special's platform, it faces it.)
            if boosted
                && let Some(nose) = ship.nose.take()
                && arrival.frame != Frame::platform()
            {
                // Turned as it came.
                let (_, frame) = cosmos.nav.frame_at(arrival.frame, universe);
                at.rotation = (dquat(frame).inverse() * nose).normalize();
            }
            commands.entity(entity).remove::<WorldPos>();
            if helm.ship == Some(entity) {
                // Out of ultra-boost it still runs on a little.
                let left = if boosted { CRUISE * 0.7 } else { 0.0 };
                helm.velocity = at.rotation * Vec3::NEG_Z * left;
                helm.push = Vec3::ZERO;
                helm.spin = Vec3::ZERO;
                helm.last_sent = None;
                if autopilot.phase == Phase::Warping {
                    autopilot.leg_done(now);
                }
            }
            continue;
        }
        let (there, turn) = cosmos.nav.warp_pose(&warp, universe);
        match position {
            Some(mut p) => p.0 = dvec(there),
            None => {
                commands.entity(entity).insert(WorldPos(dvec(there)));
            }
        }
        // From how it was turned before, round to its way.
        let nose = ship.nose.unwrap_or_else(|| seen.rotation());
        let nose = nose.slerp(dquat(turn), k).normalize();
        ship.nose = Some(nose);
        at.rotation = nose;
    }
}

/// Every ship hangs from its frame's entity: the station's, or its beacon's when that beacon is in
/// the system drawn, or a point of open space's, there as long as a ship is; a ship elsewhere is out of sight. The view's floating origin follows the
/// ship flown.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn place_in_frames(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut frames: ResMut<Frames>,
    helm: Res<Helm>,
    mut focus: ResMut<Focus>,
    stations: Query<Entity, With<Station>>,
    beacons: Query<(), With<ShipFrame>>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut Transform,
        Option<&ChildOf>,
        &mut Visibility,
        Has<Helmed>,
    )>,
    mut people: Query<(Entity, &mut Footing, Option<&ChildOf>, Has<Player>)>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let mut used: Vec<Frame> = Vec::new();
    // The entity of a frame out in space or on the ground, made when there is none yet. (Once the
    // system drawn is the one shown: the frames of the last one go with it.)
    let mut frame_of = |commands: &mut Commands, frames: &mut Frames, frame: Frame| {
        if cosmos.nav.system_of(frame) != cosmos.shown || frames.drawn != Some(cosmos.shown) {
            return None;
        }
        used.push(frame);
        let entity = *frames.open.entry(frame).or_insert_with(|| {
            let universe = session.universe_time(&time);
            let (at, turn) = cosmos.nav.frame_at(frame, universe);
            commands
                .spawn((
                    InGame,
                    SystemThing,
                    ShipFrame,
                    Rails::Frame(frame),
                    WorldPos(dvec(at)),
                    Transform::from_rotation(dquat(turn)),
                    Visibility::default(),
                ))
                .id()
        });
        Some(entity)
    };
    // The ground one is on: the bases of that world are seen from its frame.
    let ground = match helm.ship {
        Some(flown) => ships.get(flown).ok().map(|s| s.1.frame),
        None => people
            .iter()
            .find(|(.., player)| *player)
            .map(|(_, f, ..)| f.frame),
    };
    let site = ground.and_then(|frame| match frame {
        Frame::Ground { body, .. } => Some(Site::new(cosmos.nav.body(body)?.2, frame)),
        _ => None,
    });
    for (entity, mut ship, mut at, parent, mut seen, helmed) in &mut ships {
        if let Some(own) = ship.base {
            let foot = Vec3::Y * mmo_protocol::BASE_FOOT;
            let (frame, place) = match site.as_ref().and_then(|s| {
                let (foot_of, turn) = s.seen_from_here(own)?;
                Some((s.frame, Vec3::from_array(foot_of), Quat::from_array(turn)))
            }) {
                Some((frame, origin, turn)) => (
                    frame,
                    Transform::from_translation(origin + turn * foot)
                        .with_rotation(turn.normalize()),
                ),
                None => (own, Transform::from_translation(foot)),
            };
            if ship.frame != frame {
                ship.frame = frame;
                *at = place;
            }
        }
        let ship = &*ship;
        let mine = helm.ship == Some(entity);
        if mine != helmed {
            if mine {
                commands.entity(entity).insert(Helmed);
            } else {
                commands.entity(entity).remove::<Helmed>();
            }
        }
        if ship.warp.is_some() {
            let here = cosmos
                .nav
                .system_of(ship.warp.map_or(Frame::Station, |w| w.from));
            seen.set_if_neq(if here == cosmos.shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if mine {
                focus.0 = Some(entity);
            }
            continue;
        }
        let wanted = match ship.frame {
            Frame::Station if cosmos.shown == nav::SOL => Some(station),
            Frame::Station => None,
            Frame::Beacon(id) => frames
                .beacons
                .get(&id)
                .copied()
                .filter(|e| beacons.contains(*e)),
            Frame::Open { .. } | Frame::Ground { .. } => {
                frame_of(&mut commands, &mut frames, ship.frame)
            }
        };
        seen.set_if_neq(if wanted.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let wanted = wanted.unwrap_or(station);
        if parent.map(|p| p.parent()) != Some(wanted) {
            commands.entity(entity).insert(ChildOf(wanted));
        }
        if mine {
            focus.0 = Some(wanted);
        }
    }
    // People too: aboard the station, or on the ground where their ship landed.
    for (entity, mut footing, parent, player) in &mut people {
        let wanted = match footing.frame {
            Frame::Station => (cosmos.shown == nav::SOL).then_some(station),
            // (Special's platform: where its beacon's ships are.)
            Frame::Beacon(id) => frames
                .beacons
                .get(&id)
                .copied()
                .filter(|e| beacons.contains(*e)),
            frame => frame_of(&mut commands, &mut frames, frame),
        };
        if footing.there != wanted.is_some() {
            footing.there = wanted.is_some();
        }
        let wanted = wanted.unwrap_or(station);
        if parent.map(|p| p.parent()) != Some(wanted) {
            commands.entity(entity).insert(ChildOf(wanted));
        }
        if player && helm.ship.is_none() {
            focus.0 = Some(wanted);
        }
    }
    frames.open.retain(|frame, entity| {
        let kept = used.contains(frame);
        if !kept {
            commands.entity(*entity).despawn();
        }
        kept
    });
}

/// Ships flown by others, gliding to where their pilots say they are.
fn glide(time: Res<Time>, helm: Res<Helm>, mut ships: Query<(Entity, &Ship, &mut Transform)>) {
    let k = (GLIDE * time.delta_secs()).min(1.0);
    for (entity, ship, mut at) in &mut ships {
        if helm.ship == Some(entity) || ship.warp.is_some() {
            continue;
        }
        if let Some(target) = ship.target {
            at.translation = at.translation.lerp(target.translation, k);
            at.rotation = at.rotation.slerp(target.rotation, k);
        }
    }
}

type Beam = (&'static mut Transform, &'static mut Visibility);

/// Every ship's laser: on the asteroid while its pilot fires it, from its nose to the rock.
fn lasers(
    time: Res<Time>,
    helm: Res<Helm>,
    ships: Query<(Entity, &Ship, &Transform, &Children)>,
    mut beams: Query<Beam, (With<Laser>, Without<Ship>)>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, ship, at, children) in &ships {
        let (rock, radius) = rock_in(ship.frame).unwrap_or_default();
        let on = if helm.ship == Some(entity) {
            helm.mining
        } else {
            ship.laser_until > now
        };
        for child in children.iter() {
            let Ok((mut beam, mut seen)) = beams.get_mut(child) else {
                continue;
            };
            seen.set_if_neq(if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if !on {
                continue;
            }
            // In the ship's frame: from its nose toward the rock's middle, ending at its ground.
            let nose = Vec3::new(0.0, -0.2, -5.0);
            let start = at.transform_point(nose);
            let to = rock - start;
            let length = (to.length() - radius * 0.9).max(1.0);
            let local = at.rotation.inverse() * to.normalize_or(Vec3::NEG_Z);
            let flicker = 1.0 + 0.25 * ((now * 37.0).sin() as f32);
            *beam = Transform::from_translation(nose)
                .looking_to(local, Vec3::Y)
                .with_scale(Vec3::new(flicker, flicker, length));
        }
    }
}

/// The view from behind and above the ship flown, farther for a bigger ship: in the station's
/// frame.
pub fn pilot_view(at: &Transform, extent: f32) -> Transform {
    let r = extent.max(1.0);
    let local = Vec3::new(0.0, 0.8 + r * 0.55, 3.0 + r * 2.2);
    Transform::from_translation(at.translation + at.rotation * local)
        .with_rotation(at.rotation * Quat::from_rotation_x(-0.12))
}

/// The rock there is to mine in a frame: its middle, its radius.
pub fn rock_in(frame: Frame) -> Option<(Vec3, f32)> {
    if frame == Frame::Station {
        let radius = ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF);
        return Some((Vec3::from_array(ASTEROID_CENTER), radius));
    }
    let sight = crate::sights::sight_of(frame)?;
    Some((Vec3::ZERO, mmo_protocol::sights::SIGHTS[sight].ore?))
}

/// Whether a ship there can mine.
pub fn may_mine(frame: Frame, at: Vec3) -> bool {
    rock_in(frame).is_some_and(|(rock, radius)| at.distance(rock) <= radius + rules::MINING_RANGE)
}

/// Within the reach of a ship's voxels to place them: the bounds a ship may grow to.
pub fn within_reach(cell: IVec3) -> bool {
    cell.abs().max_element() <= MAX_SHIP_REACH
}

/// Of the ships in the frame one stands in (the station's, or a world's ground), the one whose
/// controls one could take, or would see taken: the nearest within reach that is not someone
/// else's own, nor a base.
pub fn in_reach<'a>(
    ships: impl Iterator<Item = (&'a Ship, Vec3)>,
    from: Vec3,
    name: &str,
) -> Option<&'a Ship> {
    ships
        .filter(|(s, _)| s.warp.is_none() && s.base.is_none())
        .filter(|(s, _)| !s.starter || s.owner == name)
        .map(|(s, at)| (s, at.distance(from)))
        .filter(|(_, d)| *d < REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_goes_and_comes_back() {
        let at = Transform::from_xyz(6.0, 0.125, -150.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let back = transform_of(&place_of(&at));
        assert!(back.translation.distance(at.translation) < 1e-6);
        assert!(back.rotation.angle_between(at.rotation) < 1e-4);
        assert!(place_of(&at).is_sane());
    }

    #[test]
    fn a_ship_meets_the_station_by_its_voxels() {
        let mut station = Grid::new(0.25);
        let stone = station.paint([0.5, 0.5, 0.5], Finish::Matte);
        // A floor under y = 0.
        for z in -20..20 {
            for x in -20..20 {
                station.set(IVec3::new(x, -1, z), stone);
            }
        }
        let ship = station.empty_like();
        let probes = vec![ship.center(IVec3::ZERO), ship.center(IVec3::new(0, -1, 4))];
        // Its lowest voxel resting on the floor: clear.
        let resting = Transform::from_xyz(0.125, 0.375, 0.125);
        assert!(!collides(&resting, &probes, &station));
        // A quarter of a metre lower: into the floor.
        let sunk = Transform::from_xyz(0.125, 0.125, 0.125);
        assert!(collides(&sunk, &probes, &station));
        // Tipped tail down, its tail voxel goes into the floor.
        let tipped = resting.with_rotation(Quat::from_rotation_x(0.3));
        assert!(collides(&tipped, &probes, &station));
    }

    #[test]
    fn a_ship_is_kept_out_of_rocks_and_of_the_portal_s_ring() {
        let rocks = Obstacles {
            spheres: vec![(Vec3::ZERO, 100.0)],
            rings: Vec::new(),
        };
        // Into the rock at a slant: put back on it, only what went inward lost.
        let mut velocity = Vec3::new(-50.0, 20.0, 0.0);
        let at = keep_out(&rocks, 10.0, Vec3::new(90.0, 0.0, 0.0), &mut velocity);
        assert!((at.x - 110.0).abs() < 1e-3);
        assert!(velocity.distance(Vec3::new(0.0, 20.0, 0.0)) < 1e-3);
        let portal = Obstacles {
            spheres: Vec::new(),
            rings: vec![(Transform::IDENTITY, nav::PORTAL_RADIUS, nav::PORTAL_TUBE)],
        };
        // Through its middle freely, not through its ring.
        let mut velocity = Vec3::NEG_Z * 100.0;
        assert_eq!(
            keep_out(&portal, 10.0, Vec3::ZERO, &mut velocity),
            Vec3::ZERO
        );
        let on_ring = Vec3::new(nav::PORTAL_RADIUS, 0.0, 500.0);
        let out = keep_out(&portal, 10.0, on_ring, &mut velocity);
        assert!(out.z > nav::PORTAL_TUBE && velocity.length() < 1.0);
    }

    #[test]
    fn two_ships_meet_by_their_voxels() {
        let mut other = Grid::new(0.25);
        let steel = other.paint([0.5, 0.5, 0.5], Finish::Matte);
        other.set(IVec3::ZERO, steel);
        let place = Transform::from_xyz(40.0, 5.0, -8.0);
        let against = Against {
            grid: &other,
            into: place.compute_affine().inverse(),
        };
        let probes = [other.center(IVec3::ZERO)];
        assert!(collides_with(&place, &probes, &against));
        let beside = Transform::from_xyz(40.6, 5.0, -8.0);
        assert!(!collides_with(&beside, &probes, &against));
    }

    #[test]
    fn the_view_is_behind_and_above() {
        let at = Transform::from_xyz(0.0, 10.0, 0.0);
        let view = pilot_view(&at, 4.0);
        assert!(view.translation.z > 8.0 && view.translation.y > 11.0);
        // Looking along the ship's forward, a little down.
        let look = view.rotation * Vec3::NEG_Z;
        assert!(look.z < -0.95 && look.y < 0.0);
    }
}
