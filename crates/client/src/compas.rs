//! Build mode. Every character carries the Compas on their back, in its holder: a small building
//! module. With B it flies out and the player *is* the Compas: seen from it, flying freely
//! (through walls too, to make building easy), they aim at a voxel and take it off or set one
//! against it. B again and the Compas is back in its holder.
//!
//! On a world's ground too: what one sets there begins a base, which stays for everyone.
//!
//! Stations, ships and bases are only changed by players this way. Each change is sent to the server,
//! kept there and passed on to everyone aboard ([`RemoteEdits`]). The Compas aims at whatever is
//! nearest, the station or a ship, and changes that. N starts a new ship: its piloting post,
//! where the place box is, turned the way the Compas looks ([`crate::ship`]).

use crate::lang::t;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::{ClientMessage, MAX_BASE_REACH, VoxelEdit};

use crate::ship::{Ship, ShipGrid, place_of, within_reach};
use mmo_protocol::nav::{Frame, Site};

use crate::avatar::{COMPAS_DOCK, DockedCompas, HIP};
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player, Underfoot};
use crate::station::{Insides, Station};
use crate::voxel::{AIR, Voxel, VoxelBody};
use crate::{InGame, Screen};

/// Metres a second, and holding Shift.
const SPEED: f32 = 5.0;
const FAST: f32 = 20.0;
/// How far the Compas reaches to place or take off a voxel, in metres.
const REACH: f32 = 10.0;
/// How far it may fly from the body.
const LEASH: f32 = 600.0;
/// How many changes can be undone.
const UNDO: usize = 1000;

pub struct CompasPlugin;

impl Plugin for CompasPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RemoteEdits>()
            .add_systems(
                OnEnter(Screen::Playing),
                (
                    start,
                    spawn_hud,
                    spawn_cursor.after(crate::station::spawn_station),
                ),
            )
            .add_systems(
                Update,
                (
                    toggle.run_if(crate::loading::loaded),
                    fly,
                    aim,
                    act,
                    new_ship,
                    apply_remote,
                    show_hud,
                    show_cursor,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The Compas: in its holder or flying, where, and what it holds.
#[derive(Resource)]
pub struct Compas {
    pub active: bool,
    /// Where it flies, in the frame the player stands in (the station's, or a world's ground).
    pub at: Vec3,
    /// The paint it sets.
    paint: Voxel,
    /// What is aimed at.
    target: Option<Aim>,
    /// The ground aimed at, where nothing is built yet: a point of it.
    ground: Option<Vec3>,
    /// When a base was last begun: one at a time, until the server answers.
    begun: f64,
    /// The changes made, to undo them: to which body, where, and what was there.
    undo: Vec<(Entity, Option<u64>, IVec3, Voxel)>,
}

/// A voxel aimed at: of which body (the station's insides, or a ship by id), which voxel, and
/// the face of it the aim meets.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub body: Entity,
    pub ship: Option<u64>,
    pub cell: IVec3,
    pub normal: IVec3,
}

/// The bodies the Compas changes: the station's insides, the ships and the bases, where they are (in
/// their frames).
pub type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut VoxelBody,
        &'static Transform,
        Option<&'static Ship>,
    ),
    Or<(With<Insides>, With<Ship>)>,
>;

impl Compas {
    /// The voxel aimed at: its body, its grid (`None` for the station's) and where.
    pub fn aimed(&self) -> Option<(Entity, Option<u64>, IVec3)> {
        self.target.map(|a| (a.body, a.ship, a.cell))
    }

    /// The paint it sets now.
    pub fn paint(&self) -> Option<Voxel> {
        self.active.then_some(self.paint)
    }

    /// Out of the holder, at once, there (for the capture scenarios).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn fly_out(&mut self, at: Vec3) {
        self.active = true;
        self.at = at;
    }
}

/// Changes to the station made by others, waiting to be applied.
#[derive(Resource, Default)]
pub struct RemoteEdits(pub Vec<VoxelEdit>);

/// Whether the player is the Compas now.
pub fn building(compas: Option<Res<Compas>>) -> bool {
    compas.is_some_and(|c| c.active)
}

fn start(mut commands: Commands) {
    commands.insert_resource(Compas {
        active: false,
        at: Vec3::ZERO,
        paint: 1,
        target: None,
        ground: None,
        begun: f64::NEG_INFINITY,
        undo: Vec::new(),
    });
}

fn look_of(rig: &CameraRig) -> Quat {
    Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch)
}

/// B: out of the holder, or back into it.
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut compas: ResMut<Compas>,
    players: Query<(&Player, &Transform, &crate::player::Footing)>,
    mut docked: Query<&mut Visibility, With<DockedCompas>>,
    helm: Option<Res<crate::ship::Helm>>,
) {
    if !keys.just_pressed(KeyCode::KeyB) || helm.is_some_and(|h| h.ship.is_some()) {
        return;
    }
    let Ok((player, body, footing)) = players.single() else {
        return;
    };
    // Aboard the station, or on the ground of a world.
    if !matches!(footing.frame, Frame::Station | Frame::Ground { .. }) {
        return;
    }
    compas.active = !compas.active;
    if compas.active {
        compas.at =
            body.translation + Vec3::Y * HIP + Quat::from_rotation_y(player.heading) * COMPAS_DOCK;
    }
    compas.target = None;
    compas.ground = None;
    for mut visibility in &mut docked {
        *visibility = if compas.active {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
}

/// Flying: ZQSD along the view, Space up, Ctrl or C down, Shift faster.
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    mut compas: ResMut<Compas>,
    underfoot: Res<Underfoot>,
    players: Query<&Transform, With<Player>>,
) {
    if !compas.active {
        return;
    }
    let look = look_of(&rig);
    let mut wish = Vec3::ZERO;
    if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        wish += look * Vec3::NEG_Z;
    }
    if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        wish -= look * Vec3::NEG_Z;
    }
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        wish -= look * Vec3::X;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        wish += look * Vec3::X;
    }
    if keys.pressed(KeyCode::Space) {
        wish += Vec3::Y;
    }
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::KeyC]) {
        wish -= Vec3::Y;
    }
    let speed = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        FAST
    } else {
        SPEED
    };
    let mut at = compas.at + wish.normalize_or_zero() * speed * time.delta_secs().min(0.05);
    if let Ok(body) = players.single() {
        let from = body.translation + Vec3::Y * HIP;
        let off = at - from;
        if off.length() > LEASH {
            at = from + off.normalize() * LEASH;
        }
    }
    // (Not into the ground of a world.)
    if let Some(site) = &underfoot.0 {
        at.y = at.y.max(site.height(at.x, at.z) + 0.3);
    }
    compas.at = at;
}

/// Where a look meets a world's ground, within reach.
fn meet_ground(site: &Site, from: Vec3, look: Vec3, reach: f32) -> Option<f32> {
    let step = 0.06;
    (1..=(reach / step) as i32)
        .map(|k| k as f32 * step)
        .find(|d| {
            let p = from + look * *d;
            p.y <= site.height(p.x, p.z)
        })
}

/// What the Compas aims at: straight ahead of it, the nearest voxel of the station, a ship or a base,
/// or the ground of the world it is on.
fn aim(
    rig: Res<CameraRig>,
    mut compas: ResMut<Compas>,
    underfoot: Res<Underfoot>,
    feet: Query<&Footing, With<Player>>,
    bodies: Bodies,
) {
    if !compas.active {
        return;
    }
    let look = look_of(&rig) * Vec3::NEG_Z;
    let from = compas.at;
    let here = feet.single().map_or(Frame::Station, |f| f.frame);
    let met = meet_with_distance(&bodies, from, look, REACH, here);
    let ground = underfoot
        .0
        .as_ref()
        .and_then(|site| meet_ground(site, from, look, REACH))
        .filter(|d| met.is_none_or(|(_, voxel)| *d < voxel));
    compas.ground = ground.map(|d| from + look * d);
    compas.target = met.filter(|_| ground.is_none()).map(|(aim, _)| aim);
}

/// The first voxel a ray meets among the bodies of the frame one is in, within `reach` metres.
pub fn meet(bodies: &Bodies, from: Vec3, look: Vec3, reach: f32, here: Frame) -> Option<Aim> {
    meet_with_distance(bodies, from, look, reach, here).map(|(aim, _)| aim)
}

fn meet_with_distance(
    bodies: &Bodies,
    from: Vec3,
    look: Vec3,
    reach: f32,
    here: Frame,
) -> Option<(Aim, f32)> {
    bodies
        .iter()
        // (The station's insides are no ship.)
        .filter(|(_, _, _, ship)| match ship {
            Some(ship) => ship.frame == here && ship.warp.is_none(),
            None => here == Frame::Station,
        })
        .filter_map(|(entity, body, at, ship)| {
            let inverse = at.compute_affine().inverse();
            let local = inverse.transform_point3(from);
            let (cell, normal) =
                body.grid
                    .raycast(local, inverse.transform_vector3(look), reach)?;
            let distance = body.grid.center(cell).distance(local);
            let aim = Aim {
                body: entity,
                ship: ship.map(|s| s.id),
                cell,
                normal,
            };
            Some((aim, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The base a voxel set on the ground there would go to, and which of its voxels: the nearest with
/// room there.
fn base_for<'a>(
    point: Vec3,
    here: Frame,
    bodies: impl Iterator<Item = (Entity, &'a VoxelBody, &'a Transform, &'a Ship)>,
) -> Option<(Entity, u64, IVec3)> {
    bodies
        .filter(|(_, _, _, ship)| ship.base.is_some() && ship.frame == here)
        .filter_map(|(entity, body, at, ship)| {
            let local = at.compute_affine().inverse().transform_point3(point);
            let cell = ((local - body.grid.origin) / body.grid.scale)
                .floor()
                .as_ivec3();
            let far = cell.abs().max_element();
            (far <= MAX_BASE_REACH).then_some((far, (entity, ship.id, cell)))
        })
        .min_by_key(|(far, _)| *far)
        .map(|(_, found)| found)
}

/// Just over the ground aimed at: in the voxel that would stand on it.
fn over(point: Vec3) -> Vec3 {
    point + Vec3::Y * 0.1
}

/// Left click takes the voxel aimed at off, right click sets one against it, the middle button
/// takes its paint, the wheel goes through the paints, Backspace undoes. A ship's core is taken
/// off only when nothing else of it is left: the ship is gone then.
#[allow(clippy::too_many_arguments)]
fn act(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    windows: Query<&CursorOptions, With<PrimaryWindow>>,
    connection: Option<Res<Connection>>,
    ships: Option<Res<ShipGrid>>,
    mut compas: ResMut<Compas>,
    mut bodies: Bodies,
    (time, underfoot, feet): (Res<Time>, Res<Underfoot>, Query<&Footing, With<Player>>),
    mut was_held: Local<bool>,
) {
    let held = windows
        .single()
        .is_ok_and(|c| c.grab_mode == CursorGrabMode::Locked);
    // The click that takes the mouse is only that.
    let ready = held && *was_held;
    *was_held = held;
    if !compas.active {
        return;
    }
    // The station's paints and the logic's: a ship's core's is not among them.
    let choices = bodies
        .iter()
        .find(|(_, _, _, ship)| ship.is_none())
        .map(|(_, b, _, _)| crate::logic::choices(&b.grid))
        .unwrap_or_else(|| (1..ships.as_ref().map_or(2, |s| s.core)).collect());
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if lines.abs() > 0.01 && !choices.is_empty() {
        let step = -lines.signum() as i32;
        let here = choices.iter().position(|v| *v == compas.paint).unwrap_or(0) as i32;
        let next = (here + step).rem_euclid(choices.len() as i32);
        compas.paint = choices[next as usize];
    }
    if !ready {
        return;
    }
    let send = |at: IVec3, voxel: Voxel, ship: Option<u64>| {
        if let Some(connection) = &connection {
            connection.send(ClientMessage::Edit {
                edit: VoxelEdit {
                    at: at.to_array(),
                    voxel,
                    ship,
                },
            });
        }
    };
    // The base the ground aimed at is of.
    let standing = compas.ground.and_then(|point| {
        let here = feet.single().map_or(Frame::Station, |f| f.frame);
        let ships = bodies.iter().filter_map(|(e, b, t, s)| Some((e, b, t, s?)));
        base_for(over(point), here, ships)
    });
    let mut change = |compas: &mut Compas,
                      body: Entity,
                      ship: Option<u64>,
                      at: IVec3,
                      voxel: Voxel,
                      undoing: bool| {
        let Ok((_, mut target, _, of)) = bodies.get_mut(body) else {
            return;
        };
        let base = of.is_some_and(|s| s.base.is_some());
        let before = target.grid.get(at);
        if before == voxel {
            return;
        }
        if base {
            if at.abs().max_element() > MAX_BASE_REACH {
                return;
            }
        } else if ship.is_some() {
            // The core: only the last of a ship, and taken off by the server.
            if at == IVec3::ZERO {
                if voxel == AIR && target.grid.voxels().nth(1).is_none() {
                    send(at, voxel, ship);
                }
                return;
            }
            if !within_reach(at) {
                return;
            }
        }
        target.set(at, voxel);
        if !undoing {
            compas.undo.push((body, ship, at, before));
            if compas.undo.len() > UNDO {
                compas.undo.remove(0);
            }
        }
        send(at, voxel, ship);
    };
    if keys.just_pressed(KeyCode::Backspace)
        && let Some((body, ship, at, voxel)) = compas.undo.pop()
    {
        change(&mut compas, body, ship, at, voxel, true);
    }
    if let (Some(point), Some(site)) = (compas.ground, &underfoot.0)
        && buttons.just_pressed(MouseButton::Right)
    {
        // On the ground: in the base that is there, or the first voxel of a new one.
        let paint = compas.paint;
        let now = time.elapsed_secs_f64();
        if let Some((body, id, cell)) = standing {
            change(&mut compas, body, Some(id), cell, paint, false);
        } else if now - compas.begun > 2.0
            && let Some(connection) = &connection
        {
            compas.begun = now;
            connection.send(ClientMessage::Found {
                frame: site.frame_under(point.x, point.z),
                voxel: paint,
            });
        }
        return;
    }
    let Some(aim) = compas.target else {
        return;
    };
    if buttons.just_pressed(MouseButton::Left) {
        change(&mut compas, aim.body, aim.ship, aim.cell, AIR, false);
    } else if buttons.just_pressed(MouseButton::Right) && aim.normal != IVec3::ZERO {
        let paint = compas.paint;
        change(
            &mut compas,
            aim.body,
            aim.ship,
            aim.cell + aim.normal,
            paint,
            false,
        );
    }
    if buttons.just_pressed(MouseButton::Middle)
        && let Ok((_, body, _, _)) = bodies.get(aim.body)
    {
        let paint = mmo_protocol::logic::unlit(body.grid.get(aim.cell));
        if choices.contains(&paint) {
            compas.paint = paint;
        }
    }
}

/// N: a new ship, its core where the place box is (or just ahead when nothing is aimed at), its
/// nose the way the Compas looks, by quarter turns, so its voxels line up with the station's.
fn new_ship(
    keys: Res<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    connection: Option<Res<Connection>>,
    compas: Res<Compas>,
    feet: Query<&Footing, With<Player>>,
    bodies: Bodies,
) {
    // (Ships are built at the station.)
    let aboard = feet.single().is_ok_and(|f| f.frame == Frame::Station);
    if !compas.active || !aboard || !keys.just_pressed(KeyCode::KeyN) {
        return;
    }
    let quarter = std::f32::consts::FRAC_PI_2;
    let turn = Quat::from_rotation_y((rig.yaw / quarter).round() * quarter);
    let ahead = compas.at + look_of(&rig) * Vec3::NEG_Z * 2.0;
    let at = compas
        .target
        .filter(|aim| aim.normal != IVec3::ZERO)
        .and_then(|aim| {
            let (_, body, at, _) = bodies.get(aim.body).ok()?;
            Some(at.transform_point(body.grid.center(aim.cell + aim.normal)))
        })
        .unwrap_or(ahead);
    if let Some(connection) = &connection {
        connection.send(ClientMessage::NewShip {
            place: place_of(&Transform::from_translation(at).with_rotation(turn)),
        });
    }
}

/// Others' changes, as the server passes them on.
pub fn apply_remote(
    mut remote: ResMut<RemoteEdits>,
    ships: Option<Res<ShipGrid>>,
    mut bodies: Bodies,
) {
    let Some(ships) = ships else {
        return;
    };
    for edit in remote.0.drain(..) {
        let at = IVec3::from_array(edit.at);
        if edit.voxel >= ships.core {
            continue;
        }
        if let Some((_, mut body, _, ship)) = bodies
            .iter_mut()
            .find(|(_, _, _, ship)| ship.map(|s| s.id) == edit.ship)
        {
            // (Not a ship's core.)
            if at == IVec3::ZERO && ship.is_some_and(|s| s.base.is_none()) {
                continue;
            }
            body.set(at, edit.voxel);
        }
    }
}

/// The box round the voxel aimed at, and the one where a new voxel would go.
#[derive(Component)]
struct AimBox;
#[derive(Component)]
struct PlaceBox;

/// The two boxes of the aim, hanging from the station, hidden until there is something to aim at.
fn spawn_cursor(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let glass = |materials: &mut Assets<StandardMaterial>, color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    };
    commands.spawn((
        AimBox,
        Mesh3d(cube.clone()),
        MeshMaterial3d(glass(&mut materials, Color::srgba(1.0, 0.9, 0.6, 0.35))),
        Transform::default(),
        Visibility::Hidden,
        ChildOf(station),
    ));
    commands.spawn((
        PlaceBox,
        Mesh3d(cube),
        MeshMaterial3d(glass(&mut materials, Color::srgba(1.0, 1.0, 1.0, 0.5))),
        Transform::default(),
        Visibility::Hidden,
        ChildOf(station),
    ));
}

/// The voxel aimed at, lit up; where a new one would go, in its paint.
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn show_cursor(
    mut commands: Commands,
    compas: Res<Compas>,
    ships: Option<Res<ShipGrid>>,
    players: Query<(&Footing, &ChildOf), With<Player>>,
    boxes: Query<(Entity, &ChildOf), Or<(With<AimBox>, With<PlaceBox>)>>,
    bodies: Query<
        (Entity, &VoxelBody, &Transform, Option<&Ship>),
        (
            Or<(With<Insides>, With<Ship>)>,
            Without<AimBox>,
            Without<PlaceBox>,
        ),
    >,
    mut aims: Query<(&mut Transform, &mut Visibility), (With<AimBox>, Without<PlaceBox>)>,
    mut places: Query<
        (
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<PlaceBox>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Ok((mut aim, mut aim_seen)), Ok((mut place, mut place_seen, material))) =
        (aims.single_mut(), places.single_mut())
    else {
        return;
    };
    // In the frame the player stands in.
    if compas.active
        && let Ok((_, frame)) = players.single()
    {
        for (entity, parent) in &boxes {
            if parent.parent() != frame.parent() {
                commands.entity(entity).insert(ChildOf(frame.parent()));
            }
        }
    }
    let target = compas
        .target
        .filter(|_| compas.active)
        .and_then(|t| Some((t, bodies.get(t.body).ok()?)));
    if let (None, Some(point), true, Ok((footing, _)), Some(ships)) = (
        &target,
        compas.ground,
        compas.active,
        players.single(),
        &ships,
    ) {
        // On the ground: where the voxel would stand.
        let found = base_for(
            over(point),
            footing.frame,
            bodies.iter().filter_map(|(e, b, t, s)| Some((e, b, t, s?))),
        );
        let size = ships.voxel();
        *place = match found.and_then(|(e, _, cell)| Some((bodies.get(e).ok()?, cell))) {
            Some(((_, body, at, _), cell)) => Transform {
                translation: at.transform_point(body.grid.center(cell)),
                rotation: at.rotation,
                scale: Vec3::splat(size * 0.95),
            },
            None => Transform::from_translation(point + Vec3::Y * size * 0.5)
                .with_scale(Vec3::splat(size * 0.95)),
        };
        place_seen.set_if_neq(Visibility::Inherited);
        aim_seen.set_if_neq(Visibility::Hidden);
        let [r, g, b, _] = ships.color(compas.paint);
        if let Some(mut m) = materials.get_mut(&material.0) {
            m.base_color = Color::linear_rgba(r.min(1.0), g.min(1.0), b.min(1.0), 0.6);
        }
        return;
    }
    match target {
        Some((Aim { cell, normal, .. }, (_, body, at, _))) => {
            let grid = &body.grid;
            let boxed = |c: IVec3, size: f32| Transform {
                translation: at.transform_point(grid.center(c)),
                rotation: at.rotation,
                scale: Vec3::splat(grid.scale * size),
            };
            *aim = boxed(cell, 1.06);
            aim_seen.set_if_neq(Visibility::Inherited);
            if normal != IVec3::ZERO {
                *place = boxed(cell + normal, 0.9);
                place_seen.set_if_neq(Visibility::Inherited);
                let [r, g, b, _] = grid.color(compas.paint);
                if let Some(mut m) = materials.get_mut(&material.0) {
                    m.base_color = Color::linear_rgba(r.min(1.0), g.min(1.0), b.min(1.0), 0.6);
                }
            } else {
                place_seen.set_if_neq(Visibility::Hidden);
            }
        }
        None => {
            aim_seen.set_if_neq(Visibility::Hidden);
            place_seen.set_if_neq(Visibility::Hidden);
        }
    }
}

#[derive(Component)]
struct BuildHud;
#[derive(Component)]
struct Swatch;

fn spawn_hud(mut commands: Commands, icons: Res<crate::ui::Icons>) {
    use crate::ui::{self, BRIGHT, SOFT, WARM};
    // The aim, in the middle: a fine cross, open at its centre.
    commands
        .spawn((
            InGame,
            BuildHud,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                ..default()
            },
        ))
        .with_children(|aim| {
            for (x, y, w, h) in [
                (-13.0, -1.0, 8.0, 2.0),
                (5.0, -1.0, 8.0, 2.0),
                (-1.0, -13.0, 2.0, 8.0),
                (-1.0, 5.0, 2.0, 8.0),
            ] {
                aim.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(x),
                        top: Val::Px(y),
                        width: Val::Px(w),
                        height: Val::Px(h),
                        ..default()
                    },
                    BackgroundColor(BRIGHT),
                ));
            }
        });
    // At the top: the mode, and the paint in hand. (The keys are on the card of the keys.)
    commands.spawn((
        InGame,
        BuildHud,
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Px(16.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(13.0),
                ..ui::panel(UiRect::axes(Val::Px(16.0), Val::Px(9.0)))
            },
            ui::glass(WARM),
            children![
                ui::icon(&icons, ui::Icon::Build, 28.0, WARM),
                (
                    Node {
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    children![
                        ui::kicker(t("BUILDING", "CONSTRUCTION"), WARM),
                        ui::label(t("The Compass", "Le Compas"), 16.0, 700, BRIGHT),
                    ],
                ),
                ui::label(t("material", "matière"), 13.0, 400, SOFT),
                (
                    Swatch,
                    Node {
                        width: Val::Px(34.0),
                        height: Val::Px(34.0),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: ui::corners(9.0),
                        ..default()
                    },
                    BorderColor::all(BRIGHT),
                    BackgroundColor(Color::WHITE),
                ),
            ],
        )],
    ));
}

fn show_hud(
    compas: Res<Compas>,
    bodies: Query<&VoxelBody, With<Insides>>,
    mut huds: Query<&mut Visibility, With<BuildHud>>,
    mut swatches: Query<&mut BackgroundColor, With<Swatch>>,
) {
    let wanted = if compas.active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut huds {
        visibility.set_if_neq(wanted);
    }
    if let (true, Ok(body)) = (compas.active, bodies.single()) {
        let [r, g, b, _] = body.grid.color(compas.paint);
        for mut swatch in &mut swatches {
            swatch.0 = Color::linear_rgb(r.min(1.0), g.min(1.0), b.min(1.0));
        }
    }
}
