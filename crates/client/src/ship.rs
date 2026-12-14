//! Ships: voxels in a grid of their own, built with the Compas and flown.
//!
//! A ship starts as its piloting post, its core: in build mode, N sets one where the Compas
//! aims, turned the way it looks. The ship grows from it as the Compas sets voxels against it,
//! in the station's paints and a quarter of a metre each, like the station. On foot, F near a
//! core takes the controls (one pilot at a time, the server decides), F again leaves them, the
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
//! Every player is given a ship, a shuttle (`mmo_protocol::starter`), waiting on a pad of the
//! hangar while they are aboard: only they fly it, and it cannot be built on. Taking the controls
//! of a ship in the hangar launches it: it rises over the others, turns to the mouth and flies out
//! by itself, then the controls are the pilot's. Near the great asteroid, the left button fires
//! the mining laser (the server fills the hold); back in the hangar, the hold is unloaded into the
//! player's account. Everyone's lasers are seen.

use crate::lang::t;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::rules::{self, ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF};
use mmo_protocol::{ClientMessage, MAX_SHIP_DISTANCE, MAX_SHIP_REACH, ServerMessage, ShipPlace};

use crate::net::Connection;
use crate::player::{Player, blocked};
use crate::station::{Deck, Insides, Station};
use crate::voxel::{Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen, Session};

/// From where the player stands, how near a ship's core they take its controls (a little short of
/// what the server allows).
const REACH: f32 = rules::BOARD_REACH - 0.5;
/// Metres a second, cruising and at full thrust (a ship's top speed).
const CRUISE: f32 = 30.0;
const FULL: f32 = rules::MAX_SHIP_SPEED;
/// The launch: how fast a ship rises from its pad, and how fast it leaves by the mouth.
const RISE: f32 = 7.0;
const LAUNCH_SPEED: f32 = 70.0;
/// How long another's laser is drawn after the server last said it was on.
const LASER_SHOWN: f64 = 1.2;
/// How quickly the speed follows the sticks (per second): flight assist.
const ASSIST: f32 = 1.5;
/// Radians a second of roll.
const ROLL: f32 = 1.4;
const MOUSE: f32 = 0.0025;
/// How often the pilot says where the ship is.
const REPORT_EVERY: f32 = 0.1;
/// How quickly a ship flown by someone else catches up with where they said it was.
const GLIDE: f32 = 10.0;
/// The voxels tested against the station's, at most, a frame.
const PROBES: usize = 6_000;
/// The core: a block of cyan light, the one paint no wheel reaches.
const CORE_COLOR: [f32; 3] = [0.25, 1.6, 2.4];

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShipNews>()
            .init_resource::<HelmInput>()
            .add_systems(
                OnEnter(Screen::Playing),
                (start.after(crate::station::spawn_station), spawn_hud),
            )
            .add_systems(
                Update,
                (
                    news,
                    measure,
                    take_or_leave.run_if(crate::loading::loaded),
                    fly,
                    glide,
                    lasers,
                    show_hud,
                )
                    .chain()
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
    /// Some of its voxels (all of a small ship), tested against the station's in flight.
    probes: Vec<Vec3>,
    /// How far its farthest voxel is from its core, metres.
    pub extent: f32,
    /// How many voxels it has, its core included.
    pub count: usize,
    /// Its owner's starter ship.
    pub starter: bool,
    /// Ore in its hold.
    pub hold: u32,
    /// Until when (game clock) its laser is drawn on the asteroid.
    pub laser_until: f64,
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
    asked: Option<u64>,
    velocity: Vec3,
    since_report: f32,
    last_sent: Option<ShipPlace>,
    /// A line said to the player for a moment: what, and until when.
    said: Option<(String, f64)>,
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
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl Helm {
    /// The controls of a ship asked for (as F does).
    pub fn ask(&mut self, connection: &Connection, ship: u64) {
        self.asked = Some(ship);
        connection.send(ClientMessage::Pilot { ship: Some(ship) });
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

pub fn place_of(transform: &Transform) -> ShipPlace {
    ShipPlace {
        position: transform.translation.to_array(),
        rotation: transform.rotation.normalize().to_array(),
        frame: mmo_protocol::nav::Frame::Station,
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
    stations: Query<Entity, With<Station>>,
    insides: Query<&VoxelBody, With<Insides>>,
) {
    let (Ok(station), Ok(insides)) = (stations.single(), insides.single()) else {
        return;
    };
    let mut template = insides.grid.empty_like();
    let core = template.paint(CORE_COLOR, Finish::Glow);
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
    for ship in &session.welcome.ships {
        spawn_ship(&mut commands, station, &paints, ship);
    }
    commands.insert_resource(paints);
    commands.insert_resource(Helm::default());
}

fn spawn_ship(
    commands: &mut Commands,
    station: Entity,
    paints: &ShipGrid,
    ship: &mmo_protocol::Ship,
) {
    let mut grid = paints.new_grid();
    let starter = ship.starter.then(mmo_protocol::starter::starter_ship);
    for &(at, voxel) in starter.as_ref().unwrap_or(&ship.voxels) {
        if (voxel as usize) < paints.core as usize && voxel != 0 {
            grid.set(IVec3::from_array(at), voxel);
        }
    }
    commands.spawn((
        InGame,
        Ship {
            id: ship.id,
            name: ship.name.clone(),
            owner: ship.owner.clone(),
            pilot: ship.pilot.clone(),
            target: None,
            probes: Vec::new(),
            extent: 0.0,
            count: 1,
            starter: ship.starter,
            hold: ship.hold,
            laser_until: 0.0,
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
    time: Res<Time>,
    stations: Query<Entity, With<Station>>,
    mut ships: Query<(Entity, &mut Ship, &Transform)>,
) {
    let (Some(paints), Ok(station)) = (paints, stations.single()) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    for message in news.0.drain(..) {
        let find = |id: u64| ships.iter().find(|(_, s, _)| s.id == id).map(|(e, _, _)| e);
        match message {
            ServerMessage::ShipAdded { ship } => {
                if find(ship.id).is_none() {
                    if ship.owner == session.name {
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
                    && let Ok((_, mut s, _)) = ships.get_mut(entity)
                {
                    s.target = Some(transform_of(&place));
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
                    at = Some(t.translation);
                }
                if mine && helm.asked == Some(ship) {
                    helm.asked = None;
                    helm.ship = Some(entity);
                    helm.velocity = Vec3::ZERO;
                    helm.last_sent = None;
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
    }
}

/// Whether a ship, put there, would have a voxel inside one of the station's.
fn collides(at: &Transform, probes: &[Vec3], station: &Grid) -> bool {
    probes
        .iter()
        .any(|p| station.at_point(at.transform_point(*p)) != crate::voxel::AIR)
}

/// F on foot near a core: the controls asked for. F at the controls: they are left, the player
/// standing on the ship, if it is over the deck.
#[allow(clippy::too_many_arguments)]
fn take_or_leave(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    connection: Option<Res<Connection>>,
    session: Res<Session>,
    deck: Res<Deck>,
    mut helm: ResMut<Helm>,
    mut rig: ResMut<crate::player::CameraRig>,
    compas: Option<Res<crate::compas::Compas>>,
    mut players: Query<(&mut Player, &mut Transform, &mut Visibility)>,
    ships: Query<(Entity, &Ship, &Transform, &VoxelBody), Without<Player>>,
    insides: Query<&VoxelBody, (With<Insides>, Without<Ship>)>,
) {
    let now = time.elapsed_secs_f64();
    if !keys.just_pressed(KeyCode::KeyF) || compas.is_some_and(|c| c.active) {
        return;
    }
    let (Ok((mut player, mut body, mut seen)), Ok(insides)) =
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
        // On the ship's top, straight over its core: the first place the body fits.
        let others: Vec<(&Grid, &Transform)> =
            ships.iter().map(|(_, _, t, b)| (&b.grid, t)).collect();
        let core = at.translation;
        let out = (0..400)
            .map(|k| core + Vec3::Y * (k as f32 * 0.25 - 0.5))
            .find(|p| !blocked(*p, &insides.grid, &others));
        match out.filter(|p| deck.on_deck(p.x, p.z, 0.35) && p.y > -2.0) {
            Some(p) => {
                send(ClientMessage::ShipMoved {
                    ship: ship.id,
                    place: place_of(at),
                });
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
    let near = ships
        .iter()
        .filter(|(_, s, _, _)| !s.starter || s.owner == session.name)
        .map(|(_, s, t, _)| (s, t.translation.distance(body.translation)))
        .filter(|(_, d)| *d < REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((ship, _)) = near {
        helm.asked = Some(ship.id);
        send(ClientMessage::Pilot {
            ship: Some(ship.id),
        });
    }
}

/// At the controls: the ship pushed and turned, stopped by the station's voxels, its place told
/// to the server.
#[allow(clippy::too_many_arguments)]
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    input: Res<HelmInput>,
    windows: Query<&CursorOptions, With<PrimaryWindow>>,
    connection: Option<Res<Connection>>,
    mut helm: ResMut<Helm>,
    mut ships: Query<(&Ship, &mut Transform)>,
    insides: Query<&VoxelBody, With<Insides>>,
    mut players: Query<&mut Visibility, With<Player>>,
) {
    // The body is in the seat: out of sight; back when the controls are left, however.
    if let Ok(mut seen) = players.single_mut() {
        seen.set_if_neq(if helm.ship.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    let Some(entity) = helm.ship else {
        return;
    };
    let (Ok((ship, mut at)), Ok(insides)) = (ships.get_mut(entity), insides.single()) else {
        helm.ship = None;
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let now = time.elapsed_secs_f64();
    helm.mining = false;
    if let Some(put) = helm.teleport.take() {
        *at = put;
        helm.velocity = Vec3::ZERO;
    }

    // Launching: the ship flies itself out of the hangar, its nose turning to the mouth.
    if let Some(&next) = helm.launch.first() {
        let rising = helm.launch.len() == 3;
        let top = if rising { RISE } else { LAUNCH_SPEED };
        let speed = (helm.velocity.length() + 25.0 * dt).min(top);
        let to = next - at.translation;
        let step = speed * dt;
        if to.length() <= step.max(0.05) {
            at.translation = next;
            helm.launch.remove(0);
        } else {
            at.translation += to.normalize() * step;
        }
        helm.velocity = to.normalize_or_zero() * speed;
        at.rotation = at.rotation.slerp(Quat::IDENTITY, (2.0 * dt).min(1.0));
        report(&mut helm, &connection, ship.id, &at, dt);
        return;
    }

    let (wish, turn, full) = match input.0 {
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
                turn.x = -motion.delta.y * MOUSE / dt;
                turn.y = -motion.delta.x * MOUSE / dt;
            }
            // A and E on AZERTY (Q and E on QWERTY).
            turn.z = axis(&[KeyCode::KeyQ], &[KeyCode::KeyE]) * ROLL;
            let full = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            (wish, turn, full)
        }
    };
    let rotation = (at.rotation
        * Quat::from_rotation_y(turn.y * dt)
        * Quat::from_rotation_x(turn.x * dt)
        * Quat::from_rotation_z(turn.z * dt))
    .normalize();
    let top = if full { FULL } else { CRUISE };
    let wanted = rotation * wish.clamp(Vec3::splat(-1.0), Vec3::ONE) * top;
    // Quicker to gather speed at full thrust, in proportion.
    let assist = ASSIST * (1.0 + wanted.length() / CRUISE).sqrt();
    helm.velocity = helm.velocity.lerp(wanted, (assist * dt).min(1.0));
    let mut position = at.translation + helm.velocity * dt;
    let limit = MAX_SHIP_DISTANCE * 0.99;
    if position.length() > limit {
        position = position.normalize() * limit;
        helm.velocity = Vec3::ZERO;
    }
    // Stopped short of the asteroid's highest ground, sliding along it.
    let rock = Vec3::from_array(ASTEROID_CENTER);
    let clear = ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF) + ship.extent;
    let off = position - rock;
    if off.length() < clear {
        let out = off.normalize_or(Vec3::Y);
        position = rock + out * clear;
        let inward = helm.velocity.dot(out).min(0.0);
        helm.velocity -= out * inward;
    }

    // The laser, held on the asteroid within range; the hold, unloaded in the hangar.
    let held = buttons.pressed(MouseButton::Left) || helm.fire;
    let send = |message| {
        if let Some(connection) = &connection {
            connection.send(message);
        }
    };
    if held && rules::within_mining_range(position.to_array()) && ship.hold < rules::HOLD {
        helm.mining = true;
        helm.since_mine += dt;
        if helm.since_mine >= rules::MINING_TICK {
            helm.since_mine = 0.0;
            send(ClientMessage::Mine { ship: ship.id });
        }
    } else {
        helm.since_mine = rules::MINING_TICK;
    }
    if ship.hold > 0 && rules::in_hangar(position.to_array()) && now > helm.unload_after {
        helm.unload_after = now + 2.0;
        send(ClientMessage::Unload { ship: ship.id });
    }

    // Stopped by the station's voxels; a ship already in them (something was built through it)
    // flies out freely.
    let grid = &insides.grid;
    let probes = &ship.probes;
    let here = *at;
    let try_at = |translation: Vec3, rotation: Quat| Transform {
        translation,
        rotation,
        scale: Vec3::ONE,
    };
    let (translation, rotation) =
        if collides(&here, probes, grid) || !collides(&try_at(position, rotation), probes, grid) {
            (position, rotation)
        } else if !collides(&try_at(position, here.rotation), probes, grid) {
            (position, here.rotation)
        } else {
            // Along whichever axes are free, so it slides on what it touches.
            let mut slid = here.translation;
            for axis in 0..3 {
                let mut moved = slid;
                moved[axis] = position[axis];
                if collides(&try_at(moved, here.rotation), probes, grid) {
                    helm.velocity[axis] = 0.0;
                } else {
                    slid = moved;
                }
            }
            let turned = if collides(&try_at(slid, rotation), probes, grid) {
                here.rotation
            } else {
                rotation
            };
            (slid, turned)
        };
    at.translation = translation;
    at.rotation = rotation;
    report(&mut helm, &connection, ship.id, &at, dt);
}

/// Where the ship is, told to the server a few times a second while it moves.
fn report(
    helm: &mut Helm,
    connection: &Option<Res<Connection>>,
    ship: u64,
    at: &Transform,
    dt: f32,
) {
    helm.since_report += dt;
    if helm.since_report < REPORT_EVERY {
        return;
    }
    helm.since_report = 0.0;
    let place = place_of(at);
    if helm.last_sent == Some(place) {
        return;
    }
    helm.last_sent = Some(place);
    if let Some(connection) = connection {
        connection.send(ClientMessage::ShipMoved { ship, place });
    }
}

/// Ships flown by others, gliding to where their pilots say they are.
fn glide(time: Res<Time>, helm: Res<Helm>, mut ships: Query<(Entity, &Ship, &mut Transform)>) {
    let k = (GLIDE * time.delta_secs()).min(1.0);
    for (entity, ship, mut at) in &mut ships {
        if helm.ship == Some(entity) {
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
    let rock = Vec3::from_array(ASTEROID_CENTER);
    for (entity, ship, at, children) in &ships {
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
            let length = (to.length() - ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF * 0.3)).max(1.0);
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

/// Within the reach of a ship's voxels to place them: the bounds a ship may grow to.
pub fn within_reach(cell: IVec3) -> bool {
    cell.abs().max_element() <= MAX_SHIP_REACH
}

#[derive(Component)]
struct HelmHud;
#[derive(Component)]
struct HelmText;
#[derive(Component)]
struct Prompt;

fn spawn_hud(mut commands: Commands) {
    let style = |size: f32| {
        (
            TextFont::from_font_size(size),
            TextColor(Color::srgb(0.95, 0.9, 0.8)),
            TextShadow::default(),
        )
    };
    commands.spawn((
        InGame,
        HelmHud,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Px(96.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(6.0),
            ..default()
        },
        children![
            (HelmText, Text::new(""), style(18.0)),
            (
                Text::new(
                    t(
                        "WASD thrust   ·   Space up   ·   C down   ·   mouse heading and pitch   ·   Q / E roll   ·   Shift full thrust   ·   left button mining laser   ·   F leave the helm",
                        "ZQSD poussée   ·   Espace monter   ·   C descendre   ·   souris cap et tangage   ·   A / E roulis   ·   Maj pleine poussée   ·   clic gauche laser minier   ·   F quitter les commandes",
                    )
                ),
                style(12.0),
            ),
        ],
    ));
    commands.spawn((
        InGame,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            bottom: Val::Percent(22.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(Prompt, Text::new(""), style(16.0))],
    ));
}

/// At the controls: the ship's name and speed. On foot near a core: what F does. And what was
/// said to the player, for a moment.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show_hud(
    time: Res<Time>,
    session: Res<Session>,
    helm: Res<Helm>,
    compas: Option<Res<crate::compas::Compas>>,
    players: Query<&Transform, With<Player>>,
    ships: Query<(&Ship, &Transform), Without<Player>>,
    mut hud: Query<&mut Visibility, With<HelmHud>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<HelmText>>,
        Query<&mut Text, With<Prompt>>,
    )>,
) {
    let now = time.elapsed_secs_f64();
    let flying = helm.ship.and_then(|e| ships.get(e).ok());
    for mut seen in &mut hud {
        seen.set_if_neq(if flying.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if let Some((ship, at)) = flying
        && let Ok(mut text) = texts.p0().single_mut()
    {
        let speed = helm.velocity.length();
        let rock = (at.translation - Vec3::from_array(ASTEROID_CENTER)).length()
            - ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF);
        let state = if !helm.launch.is_empty() {
            t("Leaving the hangar…", "Sortie du hangar…").to_string()
        } else if ship.hold >= rules::HOLD {
            t(
                "Hold full: back to the hangar",
                "Soute pleine : retour au hangar",
            )
            .to_string()
        } else if helm.mining {
            t("Mining…", "Minage…").to_string()
        } else if rules::within_mining_range(at.translation.to_array()) {
            t("Left button: mining laser", "Clic gauche : laser minier").to_string()
        } else {
            format!(
                "{} {:.1} km",
                t("Asteroid", "Astéroïde"),
                rock.max(0.0) / 1000.0
            )
        };
        let line = format!(
            "{}  ·  {:.0} m/s  ·  {} {}/{}  ·  {state}",
            ship.name,
            speed,
            t("Hold", "Soute"),
            ship.hold,
            rules::HOLD,
        );
        if text.0 != line {
            text.0 = line;
        }
    }
    let building = compas.is_some_and(|c| c.active);
    let mut prompt = String::new();
    if let Some((said, until)) = &helm.said
        && now < *until
    {
        prompt.clone_from(said);
    } else if flying.is_none()
        && !building
        && let Ok(body) = players.single()
    {
        let near = ships
            .iter()
            .filter(|(s, _)| !s.starter || s.owner == session.name)
            .map(|(s, t)| (s, t.translation.distance(body.translation)))
            .filter(|(_, d)| *d < REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((ship, _)) = near {
            prompt = match &ship.pilot {
                Some(pilot) => format!(
                    "{}  ·  {} {pilot}",
                    ship.name,
                    t("at the helm:", "aux commandes :")
                ),
                None if helm.asked == Some(ship.id) => format!("{}  ·  …", ship.name),
                None => format!(
                    "F   {}  ·  {}",
                    t("take the helm", "prendre les commandes"),
                    ship.name
                ),
            };
        }
    }
    if let Ok(mut text) = texts.p1().single_mut()
        && text.0 != prompt
    {
        text.0 = prompt;
    }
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
    fn the_view_is_behind_and_above() {
        let at = Transform::from_xyz(0.0, 10.0, 0.0);
        let view = pilot_view(&at, 4.0);
        assert!(view.translation.z > 8.0 && view.translation.y > 11.0);
        // Looking along the ship's forward, a little down.
        let look = view.rotation * Vec3::NEG_Z;
        assert!(look.z < -0.95 && look.y < 0.0);
    }
}
