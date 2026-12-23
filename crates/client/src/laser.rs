//! The pulling and the pushing lasers ([`mmo_protocol::laser`]) in the game: where the beam of
//! each one that is on goes and what stops it, and the beams drawn. The ship the player flies is
//! moved by those that meet it ([`crate::ship`]); the server moves the ships nobody flies. The
//! light of the drills on the asteroid and the flames of the thrusters are drawn here too.

use bevy::prelude::*;
use mmo_protocol::laser::{self, RANGE};
use mmo_protocol::logic::{Cell, Kind, is_lit, way_of};
use mmo_protocol::nav::Frame;

use crate::compas::Bodies;
use crate::device::{ScreenMaterial, beam_color};
use crate::logic::{COLORS, Wiring};
use crate::voxel::{AIR, Faces, Grid};
use crate::{InGame, Screen};

/// How thick a beam is drawn (its radius, metres), and round how many sides.
const RADIUS: f32 = 0.11;
const SIDES: usize = 16;
/// A thruster's flame: how thick at its start, how long.
const FLAME: (f32, f32) = (0.1, 1.5);

/// What shines, a mesh for each.
const SHINING: [Kind; 4] = [Kind::Pull, Kind::Push, Kind::Drill, Kind::Thruster];

/// A laser that is on (or a drill, or a thruster).
struct Beam {
    laser: (Option<u64>, Cell),
    /// What it stands on.
    body: Entity,
    kind: Kind,
    /// From where, which way (in its body's frame) and how far.
    from: Vec3,
    way: Vec3,
    length: f32,
    /// The ship it meets, and the way it goes in that ship's own frame of reference (the
    /// station's, a beacon's).
    met: Option<(Entity, Vec3)>,
}

/// The beams there are now.
#[derive(Resource, Default)]
pub struct Fired(Vec<Beam>);

impl Fired {
    /// The speed the lasers want a ship to have, on top of its own.
    pub fn on(&self, ship: Entity) -> Option<Vec3> {
        let mut found = None;
        for beam in &self.0 {
            if let Some((_, way)) = beam.met.filter(|(met, _)| *met == ship) {
                let speed = laser::wanted(way.to_array(), beam.kind == Kind::Pull, beam.length);
                *found.get_or_insert(Vec3::ZERO) += Vec3::from_array(speed);
            }
        }
        found
    }
}

/// A beam drawn, a child of the body its laser is on.
#[derive(Component)]
struct Drawn((Option<u64>, Cell));

/// What beams are drawn with: a mesh for each of [`SHINING`], a metre long along z.
#[derive(Resource)]
struct Look {
    meshes: [Handle<Mesh>; 4],
    material: Handle<ScreenMaterial>,
}

pub struct LaserPlugin;

impl Plugin for LaserPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Fired>()
            .add_systems(Startup, look)
            .add_systems(
                Update,
                (aim, show).chain().run_if(in_state(Screen::Playing)),
            );
    }
}

fn tube(kind: Kind) -> Mesh {
    let [r, g, b] = COLORS[kind.index()];
    let color = beam_color([r, g, b, 1.0], kind);
    // (A flame ends in a point, nearly.)
    let tip = if kind == Kind::Thruster { 0.25 } else { 1.0 };
    let mut faces = Faces::default();
    let round = |k: usize| {
        let (s, c) = (k as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
        Vec3::new(c, s, 0.0)
    };
    for k in 0..SIDES {
        let (a, b) = (round(k), round(k + 1));
        faces.smooth(
            [a, b, b * tip + Vec3::Z, a * tip + Vec3::Z],
            [a, b, b, a],
            color,
            [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y],
        );
    }
    faces.build()
}

fn look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ScreenMaterial>>,
) {
    commands.insert_resource(Look {
        meshes: SHINING.map(|kind| meshes.add(tube(kind))),
        material: materials.add(ScreenMaterial {
            added: true,
            ..default()
        }),
    });
}

/// How far a ray goes in a grid before a voxel, in the grid's frame.
fn cast(grid: &Grid, from: Vec3, way: Vec3, reach: f32) -> Option<f32> {
    let from = from - grid.origin - Vec3::splat(grid.scale / 2.0);
    laser::meets(from.to_array(), way.to_array(), reach, grid.scale, |c| {
        grid.get(IVec3::from_array(c)) != AIR
    })
    .map(|(_, far)| far)
}

/// Where every beam goes now.
fn aim(wiring: Res<Wiring>, bodies: Bodies, mut fired: ResMut<Fired>) {
    if fired.0.is_empty() && wiring.firing.is_empty() {
        return;
    }
    fired.0.clear();
    for &(grid, cell) in &wiring.firing {
        let Some((body, voxels, at, ship)) = bodies.iter().find(|b| b.3.map(|s| s.id) == grid)
        else {
            continue;
        };
        // (Taken off since, or turned off.)
        let voxel = voxels.grid.get(IVec3::from_array(cell));
        let (Some(kind), Some(way)) = (Kind::of(voxel), way_of(voxel).filter(|_| is_lit(voxel)))
        else {
            continue;
        };
        if ship.is_some_and(|s| s.warp.is_some()) {
            continue;
        }
        // (At a ship's controls, its own drives rest.)
        if !kind.is_laser() && ship.is_none_or(|s| s.pilot.is_some() || s.base.is_some()) {
            continue;
        }
        let way = IVec3::from_array(way).as_vec3();
        let from = voxels.grid.center(IVec3::from_array(cell)) + way * voxels.grid.scale * 0.51;
        let mut beam = Beam {
            laser: (grid, cell),
            body,
            kind,
            from,
            way,
            length: FLAME.1,
            met: None,
        };
        if kind == Kind::Thruster {
            fired.0.push(beam);
            continue;
        }
        if kind == Kind::Drill {
            // Seen only on the asteroid.
            let start = at.transform_point(from).to_array();
            let along = (at.rotation * way).to_array();
            let rock = mmo_protocol::drive::meets_rock(start, along)
                .filter(|far| *far <= mmo_protocol::drive::DRILL);
            if let Some(far) = rock
                && ship.is_some_and(|s| s.frame == Frame::Station)
                && cast(&voxels.grid, from, way, far).is_none()
            {
                beam.length = far;
                fired.0.push(beam);
            }
            continue;
        }
        let mut length = cast(&voxels.grid, from, way, RANGE).unwrap_or(RANGE);
        // The rest in the frame it is in.
        let frame = ship.map_or(Frame::Station, |s| s.frame);
        let (start, along) = (at.transform_point(from), at.rotation * way);
        let mut met = None;
        for (other, theirs, there, s) in bodies.iter() {
            if other == body
                || s.map_or(Frame::Station, |s| s.frame) != frame
                || s.is_some_and(|s| s.warp.is_some())
            {
                continue;
            }
            if let Some(s) = s {
                let to = there.translation - start;
                let near = along * to.dot(along).clamp(0.0, length);
                if to.distance(near) > s.extent + 0.5 {
                    continue;
                }
            }
            let back = there.rotation.inverse();
            let from = back * (start - there.translation);
            if let Some(far) = cast(&theirs.grid, from, back * along, length) {
                length = far;
                met = s.filter(|s| s.base.is_none()).map(|_| (other, along));
            }
        }
        beam.length = length;
        beam.met = met;
        fired.0.push(beam);
    }
}

/// The beams drawn, each kept while its laser is on.
fn show(
    mut commands: Commands,
    look: Res<Look>,
    fired: Res<Fired>,
    mut drawn: Query<(Entity, &Drawn, &mut Transform)>,
) {
    let place = |beam: &Beam| {
        let radius = if beam.kind == Kind::Thruster {
            FLAME.0
        } else {
            RADIUS
        };
        Transform::from_translation(beam.from)
            .with_rotation(Quat::from_rotation_arc(Vec3::Z, beam.way))
            .with_scale(Vec3::new(radius, radius, beam.length.max(0.01)))
    };
    let mut kept = Vec::new();
    for (entity, of, mut at) in &mut drawn {
        match fired.0.iter().find(|b| b.laser == of.0) {
            Some(beam) => {
                at.set_if_neq(place(beam));
                kept.push(of.0);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for beam in fired.0.iter().filter(|b| !kept.contains(&b.laser)) {
        commands.spawn((
            InGame,
            Drawn(beam.laser),
            ChildOf(beam.body),
            Mesh3d(look.meshes[SHINING.iter().position(|k| *k == beam.kind).unwrap_or(0)].clone()),
            MeshMaterial3d(look.material.clone()),
            place(beam),
            bevy::light::NotShadowCaster,
        ));
    }
}
