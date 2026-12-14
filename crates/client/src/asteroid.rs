//! The great asteroid: the first thing mined, kilometres off the hangar's mouth, floating above
//! the causeway (`mmo_protocol::rules::ASTEROID_CENTER`). A lumpy, cratered rock 640 m across,
//! dark, studded with crystals of ore glowing cyan, magenta and amber, which the lasers take.
//!
//! It hangs from the station, in its frame, as everything else that players reach for now. Ships
//! stop short of its highest ground (`ship.rs`); a laser reaches it from `MINING_RANGE` beyond.

use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use mmo_protocol::procgen::Rng;
use mmo_protocol::rules::{ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF};

use crate::Screen;
use crate::station::Station;

pub struct AsteroidPlugin;

impl Plugin for AsteroidPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(Screen::Playing),
            spawn_asteroid.after(crate::station::spawn_station),
        )
        .add_systems(Update, turn.run_if(in_state(Screen::Playing)));
    }
}

/// The asteroid, turning slowly on itself.
#[derive(Component)]
pub struct Asteroid;

/// How far out its ground is, as a share of the mean radius, along a direction from its middle:
/// rolling lumps, a few craters, between `1 - relief / 2` and `1 + relief`.
pub fn ground(dir: Vec3) -> f32 {
    let waves = [
        (Vec3::new(0.8, 0.3, -0.5), 2.1, 0.3),
        (Vec3::new(-0.2, 0.9, 0.4), 3.3, 1.7),
        (Vec3::new(0.5, -0.4, 0.75), 5.2, 4.1),
        (Vec3::new(-0.7, -0.1, -0.7), 8.9, 2.6),
        (Vec3::new(0.1, -0.85, 0.5), 13.0, 0.9),
    ];
    let mut n = 0.0;
    let mut total = 0.0;
    for (k, &(axis, frequency, phase)) in waves.iter().enumerate() {
        let weight = 1.0 / (k as f32 + 1.0);
        n += weight * (dir.dot(axis.normalize()) * frequency + phase).sin();
        total += weight;
    }
    // From -1 to 1, then to the relief's range.
    let mut h = 0.25 + 0.75 * (n / total);
    for crater in craters() {
        let d = dir.angle_between(crater.0);
        if d < crater.1 {
            let t = d / crater.1;
            // A bowl, its rim raised.
            h -= 0.9 * (1.0 - t * t) - 0.5 * (t * 4.0 - 3.0).max(0.0);
        }
    }
    1.0 + ASTEROID_RELIEF * h.clamp(-0.5, 1.0)
}

fn craters() -> [(Vec3, f32); 5] {
    [
        (Vec3::new(0.2, -0.7, 0.68).normalize(), 0.35),
        (Vec3::new(-0.6, -0.3, 0.74).normalize(), 0.22),
        (Vec3::new(0.7, 0.2, 0.68).normalize(), 0.18),
        (Vec3::new(-0.1, 0.95, -0.3).normalize(), 0.4),
        (Vec3::new(0.4, -0.2, -0.9).normalize(), 0.27),
    ]
}

fn spawn_asteroid(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    let Ok(station) = stations.single() else {
        return;
    };
    let rock = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        reflectance: 0.2,
        // Its night side not quite black.
        emissive: LinearRgba::rgb(0.006, 0.007, 0.01),
        ..default()
    });
    let glows = [
        Color::srgb(0.2, 1.8, 2.6),
        Color::srgb(2.4, 0.3, 2.0),
        Color::srgb(2.6, 1.2, 0.2),
    ]
    .map(|c| {
        materials.add(StandardMaterial {
            base_color: c,
            emissive: LinearRgba::from(c) * 3.0,
            unlit: true,
            ..default()
        })
    });
    let crystal = meshes.add(Cuboid::new(1.0, 1.0, 1.0));

    let center = Vec3::from_array(ASTEROID_CENTER);
    let mut rng = Rng::new(0xA57E);
    commands.entity(station).with_children(|aboard| {
        // The mining field's floodlight, from the station's side, cold white: the face the miners
        // work stands out, its relief and craters in light and shadow.
        let toward = (Vec3::new(6.0, 0.0, -240.0) - center).normalize();
        let side = toward.cross(Vec3::Y).normalize();
        aboard.spawn((
            PointLight {
                color: Color::srgb(0.85, 0.92, 1.0),
                intensity: 6.0e10,
                range: 4_000.0,
                radius: 30.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(center + (toward + side * 0.6) * 1_500.0),
        ));
        aboard
            .spawn((
                Asteroid,
                Mesh3d(meshes.add(rock_mesh())),
                MeshMaterial3d(rock),
                Transform::from_translation(center),
                Visibility::default(),
            ))
            .with_children(|rock| {
                // Crystals of ore, clustered, standing out of the ground.
                for _ in 0..70 {
                    let seed = random_dir(&mut rng);
                    let material = glows[(rng.next_u64() % 3) as usize].clone();
                    for _ in 0..4 {
                        let dir = (seed + random_dir(&mut rng) * 0.06).normalize();
                        let r = ASTEROID_RADIUS * ground(dir);
                        let size = rng.range(4.0, 11.0);
                        let tilt = Quat::from_rotation_arc(Vec3::Y, dir)
                            * Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU))
                            * Quat::from_rotation_x(rng.range(-0.4, 0.4));
                        rock.spawn((
                            Mesh3d(crystal.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(dir * (r + size * 0.3))
                                .with_rotation(tilt)
                                .with_scale(Vec3::new(size * 0.35, size * 1.6, size * 0.35)),
                        ));
                    }
                }
            });
    });
}

fn random_dir(rng: &mut Rng) -> Vec3 {
    loop {
        let v = Vec3::new(
            rng.range(-1.0, 1.0),
            rng.range(-1.0, 1.0),
            rng.range(-1.0, 1.0),
        );
        let l = v.length();
        if l > 0.05 && l <= 1.0 {
            return v / l;
        }
    }
}

/// The rock: a sphere of the mean radius, its ground pushed in and out, coloured by height (dark
/// in the hollows, greyer on the heights, rust here and there).
fn rock_mesh() -> Mesh {
    let mut mesh = Sphere::new(1.0)
        .mesh()
        .ico(6)
        .expect("a sphere this fine exists");
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION).cloned()
    else {
        return mesh;
    };
    let mut moved = Vec::with_capacity(positions.len());
    let mut colors = Vec::with_capacity(positions.len());
    for p in positions {
        let dir = Vec3::from_array(p).normalize();
        let h = ground(dir);
        moved.push((dir * ASTEROID_RADIUS * h).to_array());
        let t = ((h - 1.0) / ASTEROID_RELIEF + 0.5).clamp(0.0, 1.5) / 1.5;
        let rust = ((dir.x * 7.0).sin() * (dir.z * 5.0 + dir.y * 3.0).cos()).max(0.0) * 0.06;
        let grey = 0.12 + 0.18 * t;
        colors.push([grey + rust, grey * 0.95 + rust * 0.4, grey * 0.92, 1.0]);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, moved);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    if let Some(Indices::U32(_)) | Some(Indices::U16(_)) = mesh.indices() {
        mesh.compute_smooth_normals();
    }
    mesh
}

/// A turn in about twenty minutes.
fn turn(time: Res<Time>, mut rocks: Query<&mut Transform, With<Asteroid>>) {
    for mut at in &mut rocks {
        at.rotate_local_y(time.delta_secs() * std::f32::consts::TAU / 1200.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_ground_stays_within_the_relief() {
        let mut rng = Rng::new(3);
        for _ in 0..5_000 {
            let h = ground(random_dir(&mut rng));
            assert!(
                (1.0 - ASTEROID_RELIEF * 0.5 - 1e-4..=1.0 + ASTEROID_RELIEF + 1e-4).contains(&h),
                "{h}"
            );
        }
    }
}
