//! Coming down through the air of a world: the air in front of a landing ship glows, from a dull
//! red high up to a white heat lower down, a trail of fire behind; the ship shakes a little; then
//! it fades as the ship slows, well before the ground. Nothing of it on worlds without air.

use bevy::prelude::*;
use mmo_protocol::nav::{self, Body, Frame, Way};

use crate::ship::Ship;
use crate::space::Cosmos;
use crate::{Screen, Session};

pub struct EntryPlugin;

impl Plugin for EntryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, glow.run_if(in_state(Screen::Playing)));
    }
}

/// The glows of a ship: shells of fire, each fainter, for the glow to fade at its edge.
#[derive(Component)]
struct Glow(Vec<Entity>);

/// One shell: how wide against the ship, how far ahead of its middle (along its nose: its fall),
/// how drawn out behind, how bright, and its paint.
#[derive(Component)]
struct Flame {
    wide: f32,
    ahead: f32,
    stretch: f32,
    bright: f32,
    paint: Handle<StandardMaterial>,
}

/// The shells: round the bow, then the trail behind.
const SHELLS: [(f32, f32, f32, f32); 7] = [
    (0.6, -0.75, 0.5, 0.35),
    (0.8, -0.7, 0.6, 0.22),
    (1.0, -0.6, 0.7, 0.14),
    (1.25, -0.5, 0.8, 0.08),
    (1.55, -0.4, 0.9, 0.04),
    (0.55, 2.6, 3.2, 0.10),
    (0.8, 3.6, 4.5, 0.05),
];

/// How hot the air is round a ship this high (metres) over a world: none above the air, the most
/// in its middle layers, none again low down, where the ship has slowed.
pub fn heat(altitude: f64) -> f32 {
    let top = nav::AIR_TOP;
    let rise = ((top - altitude) / (top * 0.25)).clamp(0.0, 1.0);
    let fall = ((altitude - top * 0.12) / (top * 0.23)).clamp(0.0, 1.0);
    let s = |x: f64| x * x * (3.0 - 2.0 * x);
    (s(rise) * s(fall)) as f32
}

/// The colour of air this hot: dull red, orange, then near white.
fn fire(heat: f32) -> LinearRgba {
    let g = 0.3 + heat * 0.25;
    let b = 0.08 + heat * heat * 0.12;
    LinearRgba::rgb(1.0, g, b) * (heat * (0.6 + 1.4 * heat))
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn glow(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    ships: Query<(Entity, &Ship, Option<&Glow>)>,
    mut flames: Query<(&Flame, &mut Transform, &mut Visibility)>,
) {
    let universe = session.universe_time(&time);
    for (entity, ship, glow) in &ships {
        let hot = ship
            .warp
            .as_ref()
            .filter(|w| matches!(w.way, Way::Land { .. } | Way::Climb { .. }))
            .and_then(|warp| {
                let (Way::Land { site } | Way::Climb { site }) = warp.way else {
                    return None;
                };
                let Frame::Ground { body, .. } = site else {
                    return None;
                };
                let (system, body, _) = cosmos.nav.body(body)?;
                let Body::Planet(i) = body else {
                    return None;
                };
                crate::atmosphere::air_of(cosmos.nav.systems.get(system)?.planets.get(i)?)?;
                let climbing = matches!(warp.way, Way::Climb { .. });
                // Going up, it is slow through the thick air: a faint glow only.
                let k = if climbing { 0.25 } else { 1.0 };
                Some(heat(cosmos.nav.altitude(warp, universe)?) * k)
            })
            .unwrap_or(0.0);
        let Some(glow) = glow else {
            if hot > 0.0 {
                let ball = meshes.add(Sphere::new(1.0).mesh().uv(24, 12));
                let parts: Vec<Entity> = SHELLS
                    .iter()
                    .map(|&(wide, ahead, stretch, bright)| {
                        let paint = materials.add(StandardMaterial {
                            base_color: Color::BLACK,
                            unlit: true,
                            alpha_mode: AlphaMode::Add,
                            cull_mode: None,
                            ..default()
                        });
                        commands
                            .spawn((
                                Flame {
                                    wide,
                                    ahead,
                                    stretch,
                                    bright,
                                    paint: paint.clone(),
                                },
                                Mesh3d(ball.clone()),
                                MeshMaterial3d(paint),
                                Transform::default(),
                                Visibility::Hidden,
                            ))
                            .id()
                    })
                    .collect();
                commands
                    .entity(entity)
                    .add_children(&parts)
                    .insert(Glow(parts));
            }
            continue;
        };
        let size = ship.extent.max(4.0);
        let t = time.elapsed_secs();
        // It flickers, as fire does.
        let flicker = 1.0 + 0.12 * (t * 23.0).sin() * (t * 7.3).cos();
        for &part in &glow.0 {
            let Ok((flame, mut at, mut seen)) = flames.get_mut(part) else {
                continue;
            };
            *seen = if hot > 0.01 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            let width = size * flame.wide * (0.9 + hot * 0.3) * flicker;
            at.translation = Vec3::new(0.0, 0.0, flame.ahead * size);
            at.scale = Vec3::new(width, width, size * flame.stretch * (0.6 + hot));
            if let Some(mut m) = materials.get_mut(&flame.paint) {
                // Unlit and added: its colour is its light.
                m.base_color = Color::LinearRgba(fire(hot) * (flame.bright * flicker));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_air_glows_in_its_middle_layers_only() {
        assert_eq!(heat(nav::AIR_TOP * 1.2), 0.0);
        assert_eq!(heat(nav::AIR_TOP * 0.05), 0.0);
        assert!(heat(nav::AIR_TOP * 0.5) > 0.9);
        assert!(heat(nav::AIR_TOP * 0.9) > 0.1);
        assert!(heat(nav::AIR_TOP * 0.8) > 0.0);
    }
}
