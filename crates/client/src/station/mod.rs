//! Everlasting Encounter (Éternelle Rencontre): humanity's first giant station, near the Sun–Earth
//! L2 point, where every player first arrives. Its walkable deck ([`deck`]): the hangar, where the
//! player's ship waits on its pad, and behind its gate a maze of corridors, lounges, laboratories,
//! workshops and cabins. Built from the plan everyone shares ([`build`], [`furniture`]), lived in
//! ([`life`]) and seen from inside against the rest of the giant station ([`outside`]).
//!
//! The deck faces away from the Sun: above it is always the night side, the Milky Way overhead.
//! Artificial gravity holds everyone to the deck (along the station's -y), so nobody floats.
//!
//! The station is on rails ([`Rails::Station`]): its place comes from the universe clock, the same
//! for everyone. Everything aboard lives in its frame: metres from its origin, the deck at y = 0.

mod build;
pub mod deck;
mod furniture;
pub(crate) mod futurist;
pub mod halls;
pub(crate) mod life;
pub mod lift;
mod outside;

use bevy::math::DVec3;
use bevy::prelude::*;

pub use deck::{ARRIVAL, ARRIVAL_HEADING, Deck};

use crate::space::{Focus, Rails, Step, WorldPos, WorldVel, dvec};
use crate::voxel::{MeshQueue, VoxelBody};
use crate::{InGame, Screen, Session};
use deck::{HANGAR, bounds, rooms};

pub use life::{LIGHTS, Person, room_here};
pub use outside::Outside;

pub struct StationPlugin;

impl Plugin for StationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Deck>()
            .init_resource::<life::Sight>()
            .init_resource::<halls::Halls>()
            .init_resource::<lift::Lift>()
            .add_systems(OnExit(Screen::Playing), (halls::forget, lift::forget))
            .add_systems(
                Update,
                (
                    lift::call,
                    lift::click,
                    lift::arrive,
                    halls::settle,
                    lift::veil,
                    lift::build,
                )
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                OnEnter(Screen::Playing),
                (spawn_station, life::spawn_door_names),
            )
            .add_systems(
                Update,
                (
                    turn_from_sun.in_set(Step::Late),
                    outside::spin,
                    (
                        life::look_round,
                        (
                            life::people,
                            life::near_lights,
                            life::hide_unseen,
                            life::hide_outside,
                        ),
                    )
                        .chain(),
                    life::door_names,
                )
                    .run_if(in_state(Screen::Playing)),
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
    let port = &rooms()[HANGAR];
    let (port_min, port_max) = bounds(port);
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

        life::spawn_lights(aboard);
        life::spawn_people(aboard, &deck.npcs, &mut meshes, &mut materials);

        outside::spawn_outside(aboard, &mut queue);
    });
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
}
