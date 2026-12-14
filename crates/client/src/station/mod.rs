//! Everlasting Encounter (Éternelle Rencontre): humanity's first giant station, near the Sun–Earth
//! L2 point, where every player first arrives. Its walkable deck ([`deck`]): a cabin, a corridor,
//! the promenade under the stars, the boarding gallery, the spaceport, where the player's ship
//! will wait on its pad. Built from the layout ([`build`]) and seen from inside against
//! the rest of the giant station ([`outside`]).
//!
//! The deck faces away from the Sun: above it is always the night side, the Milky Way overhead.
//! Artificial gravity holds everyone to the deck (along the station's -y), so nobody floats.
//!
//! The station is on rails ([`Rails::Station`]): its place comes from the universe clock, the same
//! for everyone. Everything aboard lives in its frame: metres from its origin, the deck at y = 0.

mod build;
pub mod deck;
mod futurist;
mod outside;

use bevy::math::DVec3;
use bevy::prelude::*;

pub use deck::{ARRIVAL, ARRIVAL_HEADING, Deck};

use crate::space::{Focus, Rails, Step, WorldPos, WorldVel, dvec};
use crate::voxel::{MeshQueue, VoxelBody};
use crate::{InGame, Screen, Session};
use deck::{ROOMS, Style};

pub struct StationPlugin;

impl Plugin for StationPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Deck::layout())
            .add_systems(OnEnter(Screen::Playing), spawn_station)
            .add_systems(
                Update,
                (turn_from_sun.in_set(Step::Late), outside::spin).run_if(in_state(Screen::Playing)),
            );
    }
}

/// The station itself: the entity everything aboard hangs from.
#[derive(Component)]
pub struct Station;

/// The station's insides: the voxel body players change in build mode.
#[derive(Component)]
pub struct Insides;

#[allow(clippy::too_many_arguments)]
pub fn spawn_station(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    deck: Res<Deck>,
    mut queue: ResMut<MeshQueue>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut focus: ResMut<Focus>,
) {
    let now = session.universe_time(&time);
    let state = mmo_protocol::sol::station_state(&session.welcome.system, now);
    let mut insides = build::station(&deck);
    // As the players have changed it.
    for edit in &session.welcome.station_edits {
        if (edit.voxel as usize) < insides.paint_count() {
            insides.set(IVec3::from_array(edit.at), edit.voxel);
        }
    }

    // The force field across the spaceport's mouth.
    let port = &ROOMS[4];
    let (port_min, port_max) = port.bounds();
    let field_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.3, 0.7, 1.0, 0.06),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        cull_mode: None,
        ..default()
    });

    let station = commands
        .spawn((
            InGame,
            Station,
            Rails::Station,
            WorldPos(dvec(state.position)),
            WorldVel(dvec(state.velocity)),
            Transform::from_rotation(facing_away_from(dvec(state.position))),
            Visibility::default(),
        ))
        .id();
    focus.0 = Some(station);
    commands.entity(station).with_children(|aboard| {
        aboard.spawn((
            Insides,
            VoxelBody::new(insides),
            Transform::default(),
            Visibility::default(),
        ));
        aboard.spawn((
            Mesh3d(meshes.add(Rectangle::new(port_max.x - port_min.x, port.ceiling))),
            MeshMaterial3d(field_material),
            Transform::from_xyz(
                (port_min.x + port_max.x) / 2.0,
                port.ceiling / 2.0,
                port_min.y,
            ),
        ));

        for light in lights() {
            aboard.spawn((
                PointLight {
                    color: light.color,
                    intensity: light.intensity,
                    range: light.range,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(light.at),
            ));
        }

        outside::spawn_outside(aboard, &mut queue);
    });
}

/// A light hung aboard.
struct Light {
    at: Vec3,
    color: Color,
    intensity: f32,
    range: f32,
}

/// The lights: in every room, spread over its floor, warmer in the cabin and the promenade.
fn lights() -> Vec<Light> {
    let mut lights = Vec::new();
    for room in &ROOMS {
        let (min, max) = room.bounds();
        let (spacing, color, strength) = match room.style {
            Style::Cabin => (12.0, Color::srgb(0.8, 0.9, 1.0), 0.6),
            Style::Corridor => (10.0, Color::srgb(0.7, 0.88, 1.0), 0.8),
            Style::Promenade => (20.0, Color::srgb(0.85, 0.85, 1.0), 2.5),
            Style::Hangar => (40.0, Color::srgb(0.85, 0.93, 1.0), 8.0),
        };
        let count = ((max - min) / spacing).ceil().max(Vec2::ONE);
        for i in 0..count.x as i32 {
            for j in 0..count.y as i32 {
                // Off the glass roofs' beams (every 6 m), so no beam glows like a tube.
                let p = min
                    + (max - min) * (Vec2::new(i as f32, j as f32) + 0.5) / count
                    + Vec2::splat(1.5);
                lights.push(Light {
                    at: Vec3::new(p.x, room.ceiling * 0.65, p.y),
                    color,
                    intensity: 180_000.0 * strength,
                    range: room.ceiling.max(8.0) * 2.5 + spacing,
                });
            }
        }
    }
    lights
}

/// The station's turning: its up (the deck's normal) points away from the Sun, so the deck is
/// always on the night side; its -z (toward the spaceport) points as near the ecliptic's north as
/// that allows.
pub fn facing_away_from(position: DVec3) -> Quat {
    crate::space::dquat(mmo_protocol::nav::station_rotation(position.to_array()))
}

/// The station turns from the Sun; out of sight while the player is in another star system.
fn turn_from_sun(
    cosmos: Res<crate::space::Cosmos>,
    mut stations: Query<(&WorldPos, &mut Transform, &mut Visibility), With<Station>>,
) {
    for (position, mut transform, mut seen) in &mut stations {
        transform.rotation = facing_away_from(position.0);
        seen.set_if_neq(if cosmos.shown == mmo_protocol::nav::SOL {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deck_faces_away_from_the_sun() {
        let at = DVec3::new(1.5e11, 7.0e8, -3.0e10);
        let turn = facing_away_from(at);
        let up = turn * Vec3::Y;
        assert!(up.dot(at.normalize().as_vec3()) > 0.999);
    }

    #[test]
    fn every_light_fits_the_browsers_clusters() {
        // Even if every light reached every cluster, WebGL2's index lists would hold them all.
        assert!(lights().len() * crate::sky::WEB_CLUSTERS as usize <= 16_384);
    }
}
