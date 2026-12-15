//! What makes the station lived in, and easy to find one's way in: its people (the NPCs of the
//! plan, who stay where they are for now), the lights of the rooms near the view, and the names of
//! the rooms over their doors.
//!
//! Its people are many: each is one mesh, its colours in its vertices, shared by everyone who looks
//! the same, all drawn with one material. They sway a little; they are hidden when far.

use std::collections::HashMap;

use bevy::prelude::*;
use mmo_protocol::deck::{Npc, Pose, Role};

use super::deck::{self, CELL, Cell, Deck, HANGAR, Roof, Style, bounds, rooms};
use super::{Insides, Station};
use crate::InGame;
use crate::player::Player;
use crate::ship::Helm;
use crate::sky::MainCamera;

/// How far someone is drawn from the view, in metres.
const SEEN: f32 = 110.0;
/// Lights on at once: the nearest rooms' (WebGL2 holds no more, see [`crate::sky::WEB_CLUSTERS`]).
pub const LIGHTS: usize = 56;
/// A room's name is shown over its door nearer than this, in metres, and this high.
const NAME_RANGE: f32 = 15.0;
const NAME_HEIGHT: f32 = 2.75;
/// Names over doors at once.
const NAMES: usize = 6;

/// Someone who lives aboard.
#[derive(Component)]
pub struct Person {
    heading: f32,
    /// So they do not all sway together.
    phase: f32,
}

/// A light of a room (an index into [`rooms`]).
#[derive(Component)]
pub struct RoomLight(usize);

/// A room's name over its door.
#[derive(Component)]
pub struct DoorName(usize);

/// The colours of someone's clothes: coat, trim, legs.
fn clothes(role: Role) -> [[f32; 3]; 3] {
    match role {
        Role::Explorer => [[0.03, 0.06, 0.2], [0.75, 0.5, 0.15], [0.12, 0.12, 0.14]],
        Role::Scientist => [[0.8, 0.82, 0.86], [0.1, 0.6, 0.85], [0.08, 0.1, 0.16]],
        Role::Technician => [[0.7, 0.24, 0.03], [0.06, 0.06, 0.07], [0.1, 0.1, 0.11]],
        Role::Medic => [[0.75, 0.82, 0.78], [0.05, 0.6, 0.25], [0.4, 0.55, 0.48]],
        Role::Steward => [[0.22, 0.02, 0.2], [0.8, 0.1, 0.65], [0.03, 0.03, 0.04]],
        Role::Resident => [[0.05, 0.28, 0.27], [0.6, 0.52, 0.38], [0.2, 0.17, 0.13]],
    }
}

/// Four looks: skin, hair.
const LOOKS: [[[f32; 3]; 2]; 4] = [
    [[0.6, 0.32, 0.2], [0.05, 0.03, 0.02]],
    [[0.28, 0.13, 0.07], [0.012, 0.01, 0.01]],
    [[0.72, 0.45, 0.32], [0.4, 0.2, 0.06]],
    [[0.45, 0.22, 0.11], [0.35, 0.35, 0.37]],
];

/// Someone's body, standing on y = 0 and facing -z, all in one mesh.
fn body(role: Role, pose: Pose, look: usize) -> Option<Mesh> {
    let [coat, trim, legs] = clothes(role);
    let [skin, hair] = LOOKS[look % LOOKS.len()];
    let boots = [0.02, 0.02, 0.025];
    let mut whole: Option<Mesh> = None;
    let mut add = |mesh: Mesh, color: [f32; 3], at: Transform| {
        let count = mesh.count_vertices();
        let mesh = mesh.transformed_by(at).with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[color[0], color[1], color[2], 1.0]; count],
        );
        match &mut whole {
            None => whole = Some(mesh),
            Some(whole) => {
                // (Every piece has the same attributes: nothing to refuse.)
                whole.merge(&mesh).ok();
            }
        }
    };
    let capsule = |radius: f32, length: f32| {
        Capsule3d::new(radius, length)
            .mesh()
            .longitudes(10)
            .latitudes(6)
            .build()
    };
    let ball = |radius: f32| Sphere::new(radius).mesh().uv(12, 8);
    let at = Transform::from_xyz;
    // A limb from a joint to its end.
    let limb = |from: Vec3, to: Vec3| {
        Transform::from_translation((from + to) / 2.0)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, (to - from).normalize()))
    };

    let sitting = pose == Pose::Sitting;
    let hip = if sitting { 0.62 } else { 0.81 };
    for x in [-0.1, 0.1] {
        let joint = Vec3::new(x, hip, 0.0);
        let (knee, foot) = if sitting {
            let knee = Vec3::new(x, hip, -0.45);
            (knee, knee.with_y(0.12))
        } else {
            (joint.with_y(0.45), joint.with_y(0.12))
        };
        add(capsule(0.08, joint.distance(knee)), legs, limb(joint, knee));
        add(capsule(0.085, knee.distance(foot)), boots, limb(knee, foot));
        add(
            ball(0.085),
            boots,
            at(x, 0.05, foot.z - 0.06).with_scale(Vec3::new(0.95, 0.55, 1.5)),
        );
    }
    // The coat, its hem, its belt and its collar.
    add(
        capsule(0.19, 0.3),
        coat,
        at(0.0, hip + 0.36, 0.0).with_scale(Vec3::new(1.1, 1.0, 0.8)),
    );
    if !sitting {
        let skirt = ConicalFrustum {
            radius_top: 0.2,
            radius_bottom: 0.27,
            height: 0.34,
        };
        add(
            skirt.mesh().resolution(12).build(),
            coat,
            at(0.0, hip - 0.1, 0.0).with_scale(Vec3::new(1.0, 1.0, 0.85)),
        );
    }
    let ring = |radius: f32, tube: f32| {
        Torus {
            minor_radius: tube,
            major_radius: radius,
        }
        .mesh()
        .minor_resolution(6)
        .major_resolution(14)
        .build()
    };
    add(
        ring(0.2, 0.03),
        trim,
        at(0.0, hip + 0.1, 0.0).with_scale(Vec3::new(1.0, 1.5, 0.82)),
    );
    add(ring(0.085, 0.035), trim, at(0.0, hip + 0.61, 0.0));
    // The head, its hair, its eyes.
    let face = hip + 0.83;
    add(capsule(0.05, 0.08), skin, at(0.0, hip + 0.66, 0.0));
    add(ball(0.135), skin, at(0.0, face, 0.0));
    add(ball(0.145), hair, at(0.0, face + 0.035, 0.03));
    for x in [-0.045, 0.045] {
        add(ball(0.018), boots, at(x, face + 0.01, -0.126));
    }
    // The arms, as they hold them: shoulder, elbow, hand.
    for side in [-1.0f32, 1.0] {
        let shoulder = Vec3::new(0.27 * side, hip + 0.53, 0.0);
        let (elbow, hand) = match pose {
            Pose::Talking if side > 0.0 => (
                shoulder + Vec3::new(0.07, -0.26, -0.06),
                shoulder + Vec3::new(0.06, -0.06, -0.3),
            ),
            Pose::Working => (
                shoulder + Vec3::new(0.05 * side, -0.27, -0.06),
                shoulder + Vec3::new(-0.06 * side, -0.26, -0.38),
            ),
            Pose::Sitting => (
                shoulder + Vec3::new(0.04 * side, -0.27, -0.03),
                shoulder + Vec3::new(-0.1 * side, -0.42, -0.3),
            ),
            _ => (
                shoulder + Vec3::new(0.04 * side, -0.3, 0.02),
                shoulder + Vec3::new(0.02 * side, -0.58, -0.03),
            ),
        };
        add(
            capsule(0.062, shoulder.distance(elbow)),
            coat,
            limb(shoulder, elbow),
        );
        add(
            capsule(0.055, elbow.distance(hand)),
            coat,
            limb(elbow, hand),
        );
        add(ball(0.06), skin, Transform::from_translation(hand));
        add(
            ball(0.08),
            trim,
            Transform::from_translation(shoulder).with_scale(Vec3::new(1.2, 0.6, 1.05)),
        );
    }
    whole
}

/// The station's people, each where the plan puts them.
pub fn spawn_people(
    aboard: &mut ChildSpawnerCommands,
    npcs: &[Npc],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let material = materials.add(StandardMaterial {
        perceptual_roughness: 0.7,
        ..default()
    });
    let mut bodies: HashMap<(Role, Pose, usize), Handle<Mesh>> = HashMap::new();
    for (i, npc) in npcs.iter().enumerate() {
        // Any order will do, as long as neighbours differ.
        let look = (i * 7 + i / 3) % LOOKS.len();
        let key = (npc.role, npc.pose, look);
        let mesh = bodies.entry(key).or_insert_with(|| {
            meshes.add(body(npc.role, npc.pose, look).unwrap_or_else(|| Sphere::new(0.2).into()))
        });
        // Not all of a size.
        let tall = 0.95 + (i * 5 % 11) as f32 * 0.01;
        aboard.spawn((
            Person {
                heading: npc.heading,
                phase: i as f32 * 1.7,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(npc.at[0], 0.0, npc.at[1])
                .with_rotation(Quat::from_rotation_y(npc.heading))
                .with_scale(Vec3::splat(tall)),
            bevy::light::NotShadowCaster,
        ));
    }
}

/// Where the view is, in the station's frame.
fn view_aboard(station: &GlobalTransform, eye: &GlobalTransform) -> Vec3 {
    station
        .affine()
        .inverse()
        .transform_point3(eye.translation())
}

/// The station's people sway a little as they stand; those far off or behind walls are not drawn.
pub fn people(
    time: Res<Time>,
    sight: Res<Sight>,
    stations: Query<&GlobalTransform, With<Station>>,
    eyes: Query<&GlobalTransform, With<MainCamera>>,
    mut people: Query<(&Person, &mut Transform, &mut Visibility)>,
) {
    let (Ok(station), Ok(eye)) = (stations.single(), eyes.single()) else {
        return;
    };
    let eye = view_aboard(station, eye);
    let t = time.elapsed_secs();
    for (person, mut at, mut seen) in &mut people {
        let near = at.translation.distance_squared(eye) < SEEN * SEEN
            && sight.at(at.translation.x, at.translation.z);
        seen.set_if_neq(if near {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if near {
            let sway = 0.07 * (t * 0.5 + person.phase).sin();
            let lean = 0.012 * (t * 0.9 + person.phase * 1.3).sin();
            at.rotation =
                Quat::from_rotation_y(person.heading + sway) * Quat::from_rotation_z(lean);
        }
    }
}

/// A light hung aboard.
pub struct Light {
    room: usize,
    at: Vec3,
    color: Color,
    intensity: f32,
    range: f32,
}

/// The lights: in every room, spread over its floor, each kind of room in its colour.
pub fn lights() -> Vec<Light> {
    let mut lights = Vec::new();
    for (index, room) in rooms().iter().enumerate() {
        let (min, max) = bounds(room);
        if max.x <= min.x {
            continue;
        }
        let (spacing, color, strength) = match room.style {
            Style::Cabin => (12.0, Color::srgb(0.8, 0.9, 1.0), 0.6),
            Style::Corridor => (12.0, Color::srgb(0.7, 0.88, 1.0), 0.8),
            Style::Promenade => (20.0, Color::srgb(0.85, 0.85, 1.0), 2.5),
            Style::Hangar => (48.0, Color::srgb(0.85, 0.93, 1.0), 12.0),
            Style::Lounge => (13.0, Color::srgb(1.0, 0.72, 0.86), 1.1),
            Style::Lab => (13.0, Color::srgb(0.82, 0.96, 1.0), 1.2),
            Style::Works => (15.0, Color::srgb(1.0, 0.8, 0.58), 1.4),
            Style::Garden => (16.0, Color::srgb(0.86, 1.0, 0.84), 1.9),
        };
        let range = match room.style {
            Style::Hangar => 150.0,
            _ => room.ceiling.max(6.0) * 1.6 + spacing,
        };
        let count = ((max - min) / spacing).ceil().max(Vec2::ONE);
        for i in 0..count.x as i32 {
            for j in 0..count.y as i32 {
                // Off the glass roofs' beams (every 6 m), so no beam glows like a tube.
                let spread = (max - min) / count;
                let off = Vec2::splat(1.5).min(spread * 0.2);
                let p = min + spread * (Vec2::new(i as f32, j as f32) + 0.5) + off;
                lights.push(Light {
                    room: index,
                    at: Vec3::new(p.x, room.ceiling * 0.65, p.y),
                    color,
                    intensity: 180_000.0 * strength,
                    range,
                });
            }
        }
    }
    lights
}

pub fn spawn_lights(aboard: &mut ChildSpawnerCommands) {
    for light in lights() {
        aboard.spawn((
            RoomLight(light.room),
            PointLight {
                color: light.color,
                intensity: light.intensity,
                range: light.range,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(light.at),
            Visibility::Hidden,
        ));
    }
}

/// The lights of the rooms in sight are on, the nearest first: those of the room the view is in,
/// then of those seen through doors; from out in space, the hangar's first.
pub fn near_lights(
    time: Res<Time>,
    sight: Res<Sight>,
    mut wait: Local<f32>,
    stations: Query<&GlobalTransform, With<Station>>,
    eyes: Query<&GlobalTransform, With<MainCamera>>,
    mut lights: Query<(Entity, &RoomLight, &Transform, &mut Visibility)>,
) {
    *wait -= time.delta_secs();
    if *wait > 0.0 && !sight.is_changed() {
        return;
    }
    *wait = 0.15;
    let (Ok(station), Ok(eye)) = (stations.single(), eyes.single()) else {
        return;
    };
    let eye = view_aboard(station, eye);
    let mut order: Vec<(Entity, f32)> = lights
        .iter()
        .filter(|(_, light, _, _)| sight.room(light.0))
        .map(|(entity, light, at, _)| {
            let room = &rooms()[light.0];
            // The room first, then the light itself.
            let mut far = room.distance([eye.x, eye.z]) * 4.0;
            if sight.everything() && light.0 == HANGAR {
                far = 0.0;
            }
            (entity, far + at.translation.distance(eye))
        })
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    let on: std::collections::HashSet<Entity> =
        order.into_iter().take(LIGHTS).map(|(e, _)| e).collect();
    for (entity, _, _, mut seen) in &mut lights {
        seen.set_if_neq(if on.contains(&entity) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub fn spawn_door_names(mut commands: Commands) {
    commands.spawn((
        InGame,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Px(14.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            HereName,
            Text::new(""),
            TextFont::from_font_size(16.0),
            TextColor(Color::srgb(0.75, 0.92, 1.0)),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::srgba(0.0, 0.0, 0.0, 0.8),
            },
        )],
    ));
    for k in 0..NAMES {
        commands.spawn((
            InGame,
            DoorName(k),
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb(0.3, 0.85, 1.0)),
            BackgroundColor(Color::srgba(0.01, 0.02, 0.05, 0.7)),
            Text::new(""),
            TextFont::from_font_size(13.0),
            TextColor(Color::srgb(0.9, 0.95, 1.0)),
            Visibility::Hidden,
        ));
    }
}

/// Over the doors of the room the player is in, where each leads.
#[allow(clippy::type_complexity)]
pub fn door_names(
    deck: Res<Deck>,
    helm: Option<Res<Helm>>,
    stations: Query<&GlobalTransform, With<Station>>,
    eyes: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    players: Query<&Transform, With<Player>>,
    mut names: Query<(
        &DoorName,
        &mut Node,
        &mut Text,
        &mut Visibility,
        &ComputedNode,
    )>,
) {
    let mut shown: Vec<(&'static str, Vec2)> = Vec::new();
    if let (Ok(station), Ok((camera, eye)), Ok(player)) =
        (stations.single(), eyes.single(), players.single())
        && helm.is_none_or(|h| h.ship.is_none())
    {
        let feet = [player.translation.x, player.translation.z];
        let here = deck.room_index(feet[0], feet[1]);
        let mut near: Vec<(f32, usize, Vec3)> = deck
            .doors
            .iter()
            .filter_map(|door| {
                let beyond = match here? as u8 {
                    room if room == door.sides[0] => door.sides[1],
                    room if room == door.sides[1] => door.sides[0],
                    _ => return None,
                };
                let d = (door.at[0] - feet[0]).hypot(door.at[1] - feet[1]);
                let at = Vec3::new(door.at[0], NAME_HEIGHT, door.at[1]);
                (d < NAME_RANGE && deck.sees(feet, door.at)).then_some((d, beyond as usize, at))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, room, at) in near.into_iter().take(NAMES) {
            let at = station.transform_point(at);
            if eye.forward().dot(at - eye.translation()) > 0.3
                && let Ok(p) = camera.world_to_viewport(eye, at)
            {
                shown.push((deck::name(&rooms()[room]), p));
            }
        }
    }
    for (tag, mut node, mut text, mut seen, computed) in &mut names {
        let Some((name, at)) = shown.get(tag.0) else {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        };
        if text.0 != *name {
            text.0 = name.to_string();
        }
        let size = computed.size() * computed.inverse_scale_factor();
        node.left = Val::Px(at.x - size.x / 2.0);
        node.top = Val::Px(at.y - size.y / 2.0);
        seen.set_if_neq(Visibility::Inherited);
    }
}

/// The name of the room the player is in, at the top of the screen.
#[derive(Component)]
pub struct HereName;

pub fn room_name(
    deck: Res<Deck>,
    helm: Option<Res<Helm>>,
    players: Query<&Transform, With<Player>>,
    mut names: Query<(&mut Text, &mut Visibility), With<HereName>>,
) {
    let (Ok(player), Ok((mut text, mut seen))) = (players.single(), names.single_mut()) else {
        return;
    };
    let on_foot = helm.is_none_or(|h| h.ship.is_none());
    seen.set_if_neq(if on_foot {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    // Through a doorway, still the room just left.
    if let Some(room) = deck
        .room_index(player.translation.x, player.translation.z)
        .filter(|r| *r != mmo_protocol::deck::PASSAGE)
    {
        let name = deck::name(&rooms()[room]);
        if text.0 != name {
            text.0 = name.to_string();
        }
    }
}

/// What of the deck can be seen from the view: the walls hide the rest, which is neither drawn nor
/// lit. Everything, from outside or over the roofs.
#[derive(Resource, Default, PartialEq)]
pub struct Sight {
    /// The cells in sight, by the deck's grid, walls met included; none when everything is.
    cells: Option<Vec<bool>>,
    min: [i32; 2],
    width: i32,
    rooms: Vec<bool>,
    /// Under a glass roof, what is tall is seen over the walls.
    glass: bool,
}

/// Directions looked in, all round: a metre apart at the far end of the longest corridor.
const RAYS: usize = 1440;

impl Sight {
    /// What is seen from a point of the deck, under the ceiling of its room.
    fn from(deck: &Deck, eye: Vec3) -> Self {
        let room = deck
            .room_at(eye.x, eye.z)
            .filter(|r| eye.y < r.ceiling && eye.y > -0.5);
        let Some(room) = room else {
            return Self::default();
        };
        let (min, max) = deck.grid_bounds();
        let width = max[0] - min[0];
        let mut cells = vec![false; (width * (max[1] - min[1])) as usize];
        let mut seen = vec![false; rooms().len()];
        for ray in 0..RAYS {
            let turn = ray as f32 / RAYS as f32 * std::f32::consts::TAU;
            let step = Vec2::from_angle(turn) * 0.5;
            let mut at = Vec2::new(eye.x, eye.z);
            loop {
                let x = (at.x / CELL).floor() as i32;
                let z = (at.y / CELL).floor() as i32;
                if x < min[0] || z < min[1] || x >= max[0] || z >= max[1] {
                    break;
                }
                cells[((z - min[1]) * width + x - min[0]) as usize] = true;
                match deck.cell(x, z) {
                    Cell::Hull => break,
                    Cell::Floor(room) => seen[room as usize] = true,
                    Cell::Field => {}
                }
                at += step;
            }
        }
        Self {
            cells: Some(cells),
            min,
            width,
            rooms: seen,
            glass: room.roof == Roof::Glass,
        }
    }

    fn everything(&self) -> bool {
        self.cells.is_none()
    }

    fn cell(&self, x: i32, z: i32) -> bool {
        let Some(cells) = &self.cells else {
            return true;
        };
        let (i, k) = (x.saturating_sub(self.min[0]), z.saturating_sub(self.min[1]));
        // (Off the grid: the hull's far side, the open space before the mouth.)
        if i < 0 || k < 0 || i >= self.width {
            return true;
        }
        cells
            .get((k * self.width + i) as usize)
            .copied()
            .unwrap_or(true)
    }

    fn at(&self, x: f32, z: f32) -> bool {
        self.cell((x / CELL).floor() as i32, (z / CELL).floor() as i32)
    }

    fn room(&self, index: usize) -> bool {
        self.everything() || self.rooms.get(index).copied().unwrap_or(true)
    }

    /// Whether some of a box may be seen.
    fn touches(&self, min: Vec3, max: Vec3) -> bool {
        // Over the roofs of the rooms between, through a glass one.
        if self.everything() || (self.glass && max.y > 12.0) {
            return true;
        }
        // (A wall's face lies on its cell's edge: a hair more on each side.)
        let cell = |v: f32| (v / CELL).floor() as i32;
        (cell(min.z - 0.1)..=cell(max.z + 0.1))
            .any(|z| (cell(min.x - 0.1)..=cell(max.x + 0.1)).any(|x| self.cell(x, z)))
    }
}

/// What can be seen, again each time the view has moved.
pub fn look_round(
    deck: Res<Deck>,
    mut sight: ResMut<Sight>,
    mut last: Local<Vec3>,
    stations: Query<&GlobalTransform, With<Station>>,
    eyes: Query<&GlobalTransform, With<MainCamera>>,
) {
    let (Ok(station), Ok(eye)) = (stations.single(), eyes.single()) else {
        return;
    };
    let eye = view_aboard(station, eye);
    if eye.distance(*last) > 0.05 {
        *last = eye;
        sight.set_if_neq(Sight::from(&deck, eye));
    }
}

/// The giant station outside is drawn when some of the sky may be seen: through a glass roof or
/// the hangar's mouth.
pub fn hide_outside(
    sight: Res<Sight>,
    mut outside: Query<&mut Visibility, With<super::outside::Outside>>,
) {
    let open = sight.everything()
        || rooms()
            .iter()
            .enumerate()
            .any(|(i, room)| room.roof == Roof::Glass && sight.room(i));
    for mut seen in &mut outside {
        seen.set_if_neq(if open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The voxels of the insides out of sight are not drawn.
pub fn hide_unseen(
    time: Res<Time>,
    sight: Res<Sight>,
    mut wait: Local<f32>,
    insides: Query<&Children, With<Insides>>,
    mut pieces: Query<(&bevy::camera::primitives::Aabb, &mut Visibility)>,
) {
    // (Now and then too: a piece built since has no bounds yet.)
    *wait -= time.delta_secs();
    if *wait > 0.0 && !sight.is_changed() {
        return;
    }
    *wait = 0.25;
    let Ok(children) = insides.single() else {
        return;
    };
    for child in children.iter() {
        if let Ok((bounds, mut seen)) = pieces.get_mut(child) {
            let touched = sight.touches(Vec3::from(bounds.min()), Vec3::from(bounds.max()));
            seen.set_if_neq(if touched {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::deck::{POSES, ROLES};

    #[test]
    fn everyone_has_a_whole_body_on_the_deck() {
        for role in ROLES {
            for pose in POSES {
                let mesh = body(role, pose, 1).unwrap();
                let positions = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|a| a.as_float3())
                    .unwrap();
                let (low, high) = positions
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[1]), h.max(p[1])));
                assert!(low.abs() < 0.03, "{pose:?}: feet at {low}");
                let tall = if pose == Pose::Sitting { 1.6 } else { 1.8 };
                assert!((high - tall).abs() < 0.1, "{pose:?}: {high} m");
                assert_eq!(
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().len(),
                    positions.len()
                );
            }
        }
    }

    #[test]
    fn walls_hide_what_is_behind_them() {
        let deck = Deck::default();
        let find = |fr: &str| rooms().iter().position(|r| r.fr == fr).unwrap();
        // From the entrance: the hangar, not the cabins.
        let sight = Sight::from(&deck, Vec3::new(6.0, 1.8, -78.0));
        assert!(sight.room(HANGAR) && !sight.room(find("Cabine 3")));
        assert!(sight.at(100.0, -190.0) && !sight.at(0.0, 50.0));
        // Whatever one can see in a straight line is in sight.
        let eye = Vec3::new(6.0, 1.8, -38.0);
        let sight = Sight::from(&deck, eye);
        for (x, z, room) in deck.floor_cells() {
            let p = [(x as f32 + 0.5) * CELL, (z as f32 + 0.5) * CELL];
            if deck.sees([eye.x, eye.z], p) {
                assert!(sight.cell(x, z), "{p:?}");
                assert!(sight.room(room as usize));
            }
        }
        // Over the roofs, everything.
        assert!(Sight::from(&deck, Vec3::new(6.0, 60.0, -38.0)).everything());
    }

    #[test]
    fn every_room_is_lit() {
        let lights = lights();
        for (i, room) in rooms().iter().enumerate() {
            let (min, max) = bounds(room);
            assert!(
                max.x <= min.x || lights.iter().any(|l| l.room == i),
                "{} is dark",
                room.fr
            );
        }
    }

    #[test]
    fn every_light_fits_the_browsers_clusters() {
        // Even if every light on reached every cluster, WebGL2's index lists would hold them all.
        assert!(LIGHTS * crate::sky::WEB_CLUSTERS as usize <= 16_384);
        // And the hangar's own all fit.
        let hangar = lights().iter().filter(|l| l.room == HANGAR).count();
        assert!(hangar < LIGHTS / 2, "{hangar}");
    }
}
