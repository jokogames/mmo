//! Build mode. Every character carries the Compas on their back, in its holder: a small building
//! module. With B it flies out and the player *is* the Compas: seen from it, flying freely
//! (through walls too, to make building easy), they aim at a voxel and take it off or set one
//! against it. B again and the Compas is back in its holder.
//!
//! Stations and ships are only changed by players this way. Each change is sent to the server,
//! kept there and passed on to everyone aboard ([`RemoteEdits`]). The Compas aims at whatever is
//! nearest, the station or a ship, and changes that. N starts a new ship: its piloting post,
//! where the place box is, turned the way the Compas looks ([`crate::ship`]).

use crate::lang::t;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use mmo_protocol::{ClientMessage, VoxelEdit};

use crate::ship::{Ship, ShipGrid, place_of, within_reach};

use crate::avatar::{COMPAS_DOCK, DockedCompas, HIP};
use crate::net::Connection;
use crate::player::{CameraRig, Player};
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
    /// Where it flies, in the station's frame.
    pub at: Vec3,
    /// The paint it sets.
    paint: Voxel,
    /// What is aimed at.
    target: Option<Aim>,
    /// The changes made, to undo them: to which body, where, and what was there.
    undo: Vec<(Entity, Option<u64>, IVec3, Voxel)>,
}

/// A voxel aimed at: of which body (the station's insides, or a ship by id), which voxel, and
/// the face of it the aim meets.
#[derive(Clone, Copy, Debug)]
struct Aim {
    body: Entity,
    ship: Option<u64>,
    cell: IVec3,
    normal: IVec3,
}

/// The bodies the Compas changes: the station's insides and the ships, where they are (in the
/// station's frame).
type Bodies<'w, 's> = Query<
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
    // (Only aboard the station for now.)
    if footing.frame != mmo_protocol::nav::Frame::Station {
        return;
    }
    compas.active = !compas.active;
    if compas.active {
        compas.at =
            body.translation + Vec3::Y * HIP + Quat::from_rotation_y(player.heading) * COMPAS_DOCK;
    }
    compas.target = None;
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
    compas.at = at;
}

/// What the Compas aims at: straight ahead of it, the nearest voxel of the station or a ship.
fn aim(rig: Res<CameraRig>, mut compas: ResMut<Compas>, bodies: Bodies) {
    if !compas.active {
        return;
    }
    let look = look_of(&rig) * Vec3::NEG_Z;
    let from = compas.at;
    compas.target = bodies
        .iter()
        .filter_map(|(entity, body, at, ship)| {
            let inverse = at.compute_affine().inverse();
            let local = inverse.transform_point3(from);
            let (cell, normal) =
                body.grid
                    .raycast(local, inverse.transform_vector3(look), REACH)?;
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
        .map(|(aim, _)| aim);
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
    // The station's paints: a ship's core's is not among them.
    let paints = match &ships {
        Some(ships) => ships.core as i32,
        None => bodies
            .iter()
            .find(|(_, _, _, ship)| ship.is_none())
            .map_or(1, |(_, b, _, _)| b.grid.paint_count() as i32),
    };
    let count = paints - 1;
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if lines.abs() > 0.01 && count > 0 {
        let step = -lines.signum() as i32;
        compas.paint = ((compas.paint as i32 - 1 + step).rem_euclid(count) + 1) as Voxel;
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
    let mut change = |compas: &mut Compas,
                      body: Entity,
                      ship: Option<u64>,
                      at: IVec3,
                      voxel: Voxel,
                      undoing: bool| {
        let Ok((_, mut target, _, _)) = bodies.get_mut(body) else {
            return;
        };
        let before = target.grid.get(at);
        if before == voxel {
            return;
        }
        if ship.is_some() {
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
        let paint = body.grid.get(aim.cell);
        if paint != AIR && (paint as i32) < paints {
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
    bodies: Bodies,
) {
    if !compas.active || !keys.just_pressed(KeyCode::KeyN) {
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
        if edit.voxel >= ships.core || (edit.ship.is_some() && at == IVec3::ZERO) {
            continue;
        }
        if let Some((_, mut body, _, _)) = bodies
            .iter_mut()
            .find(|(_, _, _, ship)| ship.map(|s| s.id) == edit.ship)
        {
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
fn show_cursor(
    compas: Res<Compas>,
    bodies: Query<
        (&VoxelBody, &Transform),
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
    let target = compas
        .target
        .filter(|_| compas.active)
        .and_then(|t| Some((t, bodies.get(t.body).ok()?)));
    match target {
        Some((Aim { cell, normal, .. }, (body, at))) => {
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
