//! The others aboard: everyone else connected to the galaxy, drawn as the player is (the same
//! figure, its limbs swung as it walks and runs), their name floating over their head.
//!
//! Bots (players that play by themselves) carry a small cyan « bot » after their name. Whoever is
//! at a ship's controls is in its seat: their body is not drawn.
//!
//! The server tells who is there on arrival, then who comes, where each walks (ten times a second
//! while they move) and who goes ([`ServerMessage::Joined`], `Walked`, `Left`). Between two of
//! those a body glides toward where it was last said to stand, so it moves smoothly.

use std::collections::HashMap;

use bevy::prelude::*;
use mmo_protocol::nav::Frame;
use mmo_protocol::{Place, ServerMessage};

use crate::avatar::{Gait, Stride, spawn_avatar};
use crate::player::Footing;
use crate::sky::MainCamera;
use crate::station::{ARRIVAL, ARRIVAL_HEADING, Deck, Station};
use crate::{InGame, Screen};

/// How quickly a body closes on where it was last said to stand (per second): about the time
/// between two places, so it never stops between them.
const FOLLOW: f32 = 12.0;
/// Farther than this, a body jumps to where it is said to be instead of gliding (a fall brought
/// back, a reconnection).
const TELEPORT: f32 = 15.0;
/// How high over the feet the name floats.
const NAME_HEIGHT: f32 = 2.15;

pub struct OthersPlugin;

impl Plugin for OthersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OthersNews>()
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (hear, glide)
                    .chain()
                    .before(crate::avatar::animate)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                place_names
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// Those who appear in one frame, at most.
const COMING_EACH_FRAME: usize = 2;

/// What the server said of the others, waiting to be applied (it may arrive with the welcome,
/// before the station is there).
#[derive(Resource, Default)]
pub struct OthersNews(pub Vec<ServerMessage>);

/// Someone else aboard: the body's root, child of the station.
#[derive(Component)]
pub struct Other {
    presence: u64,
    pub name: String,
    pub bot: bool,
    /// Where they were last said to stand, and to face.
    target: Vec3,
    heading: f32,
    /// How fast they seem to go along the deck, smoothed (for their gait).
    speed: f32,
}

/// The turned part of another's body (its limbs hang from it).
#[derive(Component)]
struct OtherModel;

/// The name over another's head, on the screen.
#[derive(Component)]
struct NameTag(Entity);

fn forget(mut news: ResMut<OthersNews>) {
    news.0.clear();
}

#[allow(clippy::too_many_arguments)]
fn hear(
    mut commands: Commands,
    mut news: ResMut<OthersNews>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
    mut others: Query<(Entity, &mut Other, &mut Transform, &mut Footing)>,
    tags: Query<(Entity, &NameTag)>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    if news.0.is_empty() {
        return;
    }
    let mut known: HashMap<u64, Entity> = others.iter().map(|(e, o, ..)| (o.presence, e)).collect();
    // So many come in each frame at most: on coming aboard, everyone there is told at once.
    let mut come = 0;
    let now = news
        .0
        .iter()
        .position(|m| {
            come += usize::from(matches!(m, ServerMessage::Joined { .. }));
            come > COMING_EACH_FRAME
        })
        .unwrap_or(news.0.len());
    for message in news.0.drain(..now) {
        match message {
            ServerMessage::Joined {
                presence,
                name,
                place,
                bot,
            } => {
                if known.contains_key(&presence) {
                    continue;
                }
                let place = place.unwrap_or(Place {
                    position: ARRIVAL.to_array(),
                    heading: ARRIVAL_HEADING,
                    frame: Frame::Station,
                });
                let at = Vec3::from_array(place.position);
                let body = commands
                    .spawn((
                        InGame,
                        Other {
                            presence,
                            name: name.clone(),
                            bot,
                            target: at,
                            heading: place.heading,
                            speed: 0.0,
                        },
                        Footing::new(place.frame),
                        Transform::from_translation(at),
                        Visibility::default(),
                    ))
                    .with_children(|body| {
                        body.spawn((
                            OtherModel,
                            Gait::Idle,
                            Stride::default(),
                            Transform::from_rotation(Quat::from_rotation_y(place.heading)),
                            Visibility::default(),
                        ))
                        .with_children(|model| {
                            spawn_avatar(
                                model,
                                &mut meshes,
                                &mut materials,
                                false,
                                crate::avatar::Style::of_name(&name),
                            )
                        });
                    })
                    .id();
                commands.entity(station).add_child(body);
                commands
                    .spawn((
                        InGame,
                        NameTag(body),
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        Text::new(name),
                        TextFont::from_font_size(14.0).with_font_weight(FontWeight(600)),
                        TextColor(Color::srgba(0.88, 0.93, 1.0, 0.95)),
                        TextShadow {
                            offset: Vec2::splat(1.5),
                            color: Color::srgba(0.0, 0.0, 0.0, 0.8),
                        },
                        Visibility::Hidden,
                    ))
                    .with_children(|tag| {
                        if bot {
                            tag.spawn((
                                TextSpan::new("  BOT"),
                                TextFont::from_font_size(10.0).with_font_weight(FontWeight(800)),
                                TextColor(crate::ui::ACCENT),
                            ));
                        }
                    });
                known.insert(presence, body);
            }
            ServerMessage::Walked { presence, place } => {
                if let Some(&entity) = known.get(&presence)
                    && let Ok((_, mut other, mut transform, mut footing)) = others.get_mut(entity)
                {
                    other.target = Vec3::from_array(place.position);
                    other.heading = place.heading;
                    let elsewhere = footing.frame != place.frame;
                    if elsewhere {
                        *footing = Footing::new(place.frame);
                    }
                    if elsewhere || transform.translation.distance(other.target) > TELEPORT {
                        transform.translation = other.target;
                    }
                }
            }
            ServerMessage::Left { presence } => {
                if let Some(entity) = known.remove(&presence) {
                    commands.entity(entity).despawn();
                    for (tag, of) in &tags {
                        if of.0 == entity {
                            commands.entity(tag).despawn();
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::type_complexity)]
/// Each body glides toward where it was said to stand, turns toward where it faces, and walks or
/// runs as fast as it seems to go.
fn glide(
    time: Res<Time>,
    ships: Query<&crate::ship::Ship>,
    mut others: Query<(
        &mut Other,
        &mut Transform,
        &mut Visibility,
        &Footing,
        &Children,
    )>,
    mut models: Query<(&mut Transform, &mut Gait), (With<OtherModel>, Without<Other>)>,
) {
    let dt = time.delta_secs().min(0.1);
    if dt <= 0.0 {
        return;
    }
    let share = 1.0 - (-FOLLOW * dt).exp();
    for (mut other, mut transform, mut seen, footing, children) in &mut others {
        let seated = ships
            .iter()
            .any(|s| s.pilot.as_deref() == Some(other.name.as_str()));
        seen.set_if_neq(if seated || !footing.there {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        let before = transform.translation;
        transform.translation = before.lerp(other.target, share);
        let moved = (transform.translation - before).with_y(0.0).length() / dt;
        other.speed += (moved - other.speed) * (8.0 * dt).min(1.0);
        for child in children.iter() {
            if let Ok((mut model, mut gait)) = models.get_mut(child) {
                let (current, _, _) = model.rotation.to_euler(EulerRot::YXZ);
                let heading = turn_toward(current, other.heading, (10.0 * dt).min(1.0));
                model.rotation = Quat::from_rotation_y(heading);
                *gait = if other.speed > 0.4 {
                    Gait::Moving(other.speed)
                } else {
                    Gait::Idle
                };
            }
        }
    }
}

/// A heading turned `share` of the way toward `wanted`, the short way round.
fn turn_toward(current: f32, wanted: f32, share: f32) -> f32 {
    let mut turn = (wanted - current).rem_euclid(std::f32::consts::TAU);
    if turn > std::f32::consts::PI {
        turn -= std::f32::consts::TAU;
    }
    current + turn * share
}

/// The names over the heads, near enough, in front of the view and not behind a wall.
#[allow(clippy::type_complexity)]
fn place_names(
    deck: Res<Deck>,
    graphics: Res<crate::graphics::Graphics>,
    stations: Query<&GlobalTransform, With<Station>>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    bodies: Query<(&GlobalTransform, &Transform, &Visibility), With<Other>>,
    mut tags: Query<(&NameTag, &mut Node, &mut Visibility, &ComputedNode), Without<Other>>,
) {
    let (Ok((camera, eye)), Ok(station)) = (camera.single(), stations.single()) else {
        return;
    };
    let from = station
        .affine()
        .inverse()
        .transform_point3(eye.translation());
    let aboard = deck
        .room_at(from.x, from.z)
        .is_some_and(|r| from.y < r.ceiling);
    for (tag, mut node, mut visibility, computed) in &mut tags {
        let Ok((body, at, seen)) = bodies.get(tag.0) else {
            *visibility = Visibility::Hidden;
            continue;
        };
        let hidden = aboard && !deck.sees([from.x, from.z], [at.translation.x, at.translation.z]);
        if hidden || *seen == Visibility::Hidden {
            *visibility = Visibility::Hidden;
            continue;
        }
        let head = body.transform_point(Vec3::Y * NAME_HEIGHT);
        let ahead = eye.forward().dot(head - eye.translation()) > 0.0;
        let near = head.distance(eye.translation()) < graphics.names();
        match camera.world_to_viewport(eye, head) {
            Ok(at) if ahead && near => {
                // Centred over the head (the node's size is in physical pixels).
                let size = computed.size() * computed.inverse_scale_factor();
                node.left = Val::Px(at.x - size.x / 2.0);
                node.top = Val::Px(at.y - size.y);
                *visibility = Visibility::Inherited;
            }
            _ => *visibility = Visibility::Hidden,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_turns_the_short_way_round() {
        // From just left of behind to just right of it: across behind, not all the way round.
        let turned = turn_toward(3.0, -3.0, 0.5);
        assert!((turned - (3.0 + (std::f32::consts::TAU - 6.0) / 2.0)).abs() < 1e-5);
        assert!((turn_toward(0.5, 1.5, 1.0) - 1.5).abs() < 1e-6);
        assert_eq!(turn_toward(1.0, 1.0, 0.3), 1.0);
    }
}
