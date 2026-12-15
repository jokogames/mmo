//! The way back to the player's ship, drawn on the ground: a lane of green light along the
//! quickest way, from wherever they are in the station, chevrons running along it, and a target
//! where it ends. It is there while something is followed in the journal.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mmo_protocol::deck::Guide;
use mmo_protocol::nav::Frame;
use mmo_protocol::rules;

use crate::journal::Journal;
use crate::player::Player;
use crate::ship::{Helm, Ship};
use crate::station::{Deck, Station};
use crate::travel::Autopilot;
use crate::{InGame, Screen, Session};

pub struct TrailPlugin;

impl Plugin for TrailPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Trail>()
            .add_systems(
                OnEnter(Screen::Playing),
                spawn_lane.after(crate::station::spawn_station),
            )
            .add_systems(
                Update,
                (find_way, draw_lane)
                    .chain()
                    .before(crate::travel::walk_to_ship)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The way to the player's ship.
#[derive(Resource, Default)]
pub struct Trail {
    /// Where it leads, and the ways there from everywhere.
    to: Option<([f32; 2], Guide)>,
    /// The way ahead of the player, smoothed: points, each with how far is still to walk.
    pub way: Vec<(Vec2, f32)>,
    /// The same by the cells' middles, the next few: nothing stands in between.
    pub steps: Vec<Vec2>,
    /// How far there is to walk, metres.
    pub left: Option<f32>,
}

/// How far ahead the lane is drawn, in steps of a cell (2 m).
const AHEAD: usize = 34;
/// Over the deck, clear of its inlays.
const HEIGHT: f32 = 0.05;
const HALF_WIDTH: f32 = 0.55;
/// The chevrons: how far apart, how fast they run.
const EVERY: f32 = 3.0;
const PACE: f32 = 3.2;
/// The colour of the lane, a little over white so that it glows.
const LIGHT: [f32; 3] = [0.16, 1.35, 0.5];

#[derive(Component)]
struct Lane;

fn empty() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 3])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2]))
}

fn spawn_lane(
    mut commands: Commands,
    mut trail: ResMut<Trail>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    stations: Query<Entity, With<Station>>,
) {
    *trail = Trail::default();
    let Ok(station) = stations.single() else {
        return;
    };
    commands.spawn((
        InGame,
        Lane,
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
        ChildOf(station),
    ));
}

/// Where one stands to board a ship over the deck: beside it, on its pad's lane if it is on one.
fn beside(ship: Vec3) -> [f32; 2] {
    let spot = rules::boarding_spot(ship.to_array());
    [spot[0], spot[2]]
}

/// On one of the pads, under a ship or where one may come down.
fn on_a_pad(p: [f32; 2]) -> bool {
    let near = |all: &[f32], v: f32, r: f32| all.iter().any(|at| (at - v).abs() < r);
    near(&rules::PAD_COLUMNS, p[0], 4.6) && near(&rules::PAD_ROWS, p[1], 6.0)
}

#[allow(clippy::too_many_arguments)]
fn find_way(
    deck: Res<Deck>,
    session: Res<Session>,
    journal: Option<Res<Journal>>,
    helm: Option<Res<Helm>>,
    autopilot: Res<Autopilot>,
    mut trail: ResMut<Trail>,
    players: Query<&Transform, With<Player>>,
    ships: Query<(&Ship, &Transform), Without<Player>>,
) {
    let on_foot = helm.is_none_or(|h| h.ship.is_none());
    let followed = journal.is_some_and(|j| j.followed.is_some()) || autopilot.on_foot();
    let ship = ships
        .iter()
        .find(|(ship, _)| ship.waits_for(&session.name) && ship.frame == Frame::Station)
        .map(|(_, at)| beside(at.translation))
        .filter(|p| deck.on_deck(p[0], p[1], 0.35));
    let (Some(goal), Ok(player), true, true) = (ship, players.single(), on_foot, followed) else {
        if trail.left.is_some() || !trail.way.is_empty() {
            trail.left = None;
            trail.way.clear();
            trail.steps.clear();
        }
        return;
    };
    let moved = trail
        .to
        .as_ref()
        .is_none_or(|(to, _)| (to[0] - goal[0]).hypot(to[1] - goal[1]) > 1.0);
    if moved {
        trail.to = Some((goal, deck.guide(goal, on_a_pad)));
    }
    let Some((_, guide)) = &trail.to else {
        return;
    };
    let from = [player.translation.x, player.translation.z];
    let cells = deck.ahead(guide, from, AHEAD);
    let steps = cells.iter().take(3).map(|c| Vec2::from(c.0)).collect();
    let mut way = smooth(&cells);
    // To the very spot, not only its cell.
    if let Some(last) = way.last_mut().filter(|l| l.1 < 0.1) {
        last.0 = Vec2::from(goal);
    }
    let here = Vec2::from(from);
    let left = way.first().map(|(at, left)| {
        if *left < 4.0 {
            here.distance(Vec2::from(goal))
        } else {
            left + here.distance(*at)
        }
    });
    trail.left = left;
    trail.way = way;
    trail.steps = steps;
}

/// The cells' middles as a curve: a point every half metre, each the mean of those about it. (It
/// does not depend on where the player stands: it stays still as they walk along it.)
fn smooth(cells: &[([f32; 2], f32)]) -> Vec<(Vec2, f32)> {
    let mut fine: Vec<(Vec2, f32)> = Vec::new();
    for pair in cells.windows(2) {
        let (a, b) = (Vec2::from(pair[0].0), Vec2::from(pair[1].0));
        for k in 0..4 {
            let t = k as f32 / 4.0;
            fine.push((a.lerp(b, t), pair[0].1 + (pair[1].1 - pair[0].1) * t));
        }
    }
    fine.extend(cells.last().map(|(p, left)| (Vec2::from(*p), *left)));
    let n = fine.len();
    (0..n)
        .map(|i| {
            let r = 5.min(i).min(n - 1 - i);
            let about = &fine[i - r..=i + r];
            let sum: Vec2 = about.iter().map(|p| p.0).sum();
            (sum / about.len() as f32, fine[i].1)
        })
        .collect()
}

/// What is drawn, gathered: flat shapes on the deck, a strength to each of their corners.
#[derive(Default)]
struct Shapes {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Shapes {
    fn quad(&mut self, corners: [Vec2; 4], alpha: [f32; 4], height: f32) {
        let first = self.positions.len() as u32;
        for (p, a) in corners.into_iter().zip(alpha) {
            self.positions.push([p.x, height, p.y]);
            self.colors.push([LIGHT[0], LIGHT[1], LIGHT[2], a]);
        }
        self.indices
            .extend([0, 1, 2, 0, 2, 3].map(|k: u32| first + k));
    }
}

/// How bright the lane is there: not under the player's feet, fading far ahead.
fn strength(from_player: f32) -> f32 {
    let near = ((from_player - 0.9) / 1.6).clamp(0.0, 1.0);
    near * far(from_player)
}

fn far(from_player: f32) -> f32 {
    (1.0 - (from_player - 26.0) / 26.0).clamp(0.0, 1.0)
}

fn shapes(way: &[(Vec2, f32)], player: Vec2, now: f32) -> Shapes {
    let mut out = Shapes::default();
    let last = way.len().saturating_sub(1);
    let along = |i: usize| {
        let (a, b) = (way[i.saturating_sub(1)].0, way[(i + 1).min(last)].0);
        (b - a).normalize_or(Vec2::NEG_Y)
    };
    for i in 1..way.len() {
        let (a, b) = (way[i - 1].0, way[i].0);
        let (sa, sb) = (along(i - 1).perp(), along(i).perp());
        let (ka, kb) = (strength(a.distance(player)), strength(b.distance(player)));
        // A soft band, and a fine line along each edge of it.
        for (from, to, alpha) in [
            (-HALF_WIDTH, HALF_WIDTH, 0.13),
            (-HALF_WIDTH - 0.07, -HALF_WIDTH, 0.8),
            (HALF_WIDTH, HALF_WIDTH + 0.07, 0.8),
        ] {
            out.quad(
                [a + sa * from, a + sa * to, b + sb * to, b + sb * from],
                [ka * alpha, ka * alpha, kb * alpha, kb * alpha],
                HEIGHT,
            );
        }
        // The chevrons, at fixed lengths from the end, running toward it.
        let (from, to) = (
            (way[i - 1].1 + now * PACE) / EVERY,
            (way[i].1 + now * PACE) / EVERY,
        );
        if from.floor() <= to.floor() {
            continue;
        }
        let t = (from - from.floor()) / (from - to);
        let at = a.lerp(b, t.clamp(0.0, 1.0));
        let ahead = along(i);
        let k = strength(at.distance(player)) * 0.95;
        let tip = at + ahead * 0.34;
        let back = ahead * -0.24;
        for side in [-1.0, 1.0] {
            let wing = at + ahead.perp() * side * 0.36 - ahead * 0.06;
            out.quad(
                [tip, wing, wing + back, tip + back],
                [k, k * 0.75, k * 0.75, k],
                HEIGHT + 0.015,
            );
        }
    }
    // Where it ends: a ring, and another closing on it.
    if let Some((end, left)) = way.last()
        && *left < 0.1
    {
        const PARTS: usize = 40;
        let k = far(end.distance(player));
        let beat = (now * 0.8).fract();
        for (radius, width, alpha) in [
            (0.85, 0.09, 0.9),
            (0.85 + 0.9 * (1.0 - beat), 0.06, 0.8 * beat),
        ] {
            let at = |i: usize, r: f32| {
                *end + Vec2::from_angle(i as f32 / PARTS as f32 * std::f32::consts::TAU) * r
            };
            for i in 0..PARTS {
                out.quad(
                    [
                        at(i, radius),
                        at(i + 1, radius),
                        at(i + 1, radius + width),
                        at(i, radius + width),
                    ],
                    [k * alpha; 4],
                    HEIGHT + 0.02,
                );
            }
        }
    }
    out
}

fn draw_lane(
    time: Res<Time>,
    trail: Res<Trail>,
    players: Query<&Transform, With<Player>>,
    mut lanes: Query<(&Mesh3d, &mut Visibility), With<Lane>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Ok(player), Ok((mesh, mut seen))) = (players.single(), lanes.single_mut()) else {
        return;
    };
    let some = trail.way.len() > 1;
    seen.set_if_neq(crate::ui::shown(some));
    if !some {
        return;
    }
    let drawn = shapes(
        &trail.way,
        Vec2::new(player.translation.x, player.translation.z),
        // (Wrapped at a whole number of chevrons and of beats, not to lose precision in time.)
        (time.elapsed_secs_f64() % 3_000.0) as f32,
    );
    if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
        let up = vec![[0.0f32, 1.0, 0.0]; drawn.positions.len()];
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, drawn.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, up);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, drawn.colors);
        mesh.insert_indices(Indices::U32(drawn.indices));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lane_runs_to_the_ship_without_a_kink() {
        let deck = mmo_protocol::deck::deck();
        let goal = beside(Vec3::from_array(rules::pads()[10]));
        assert!(!on_a_pad(goal));
        let guide = deck.guide(goal, on_a_pad);
        // From the promenade, beyond the gate.
        let from = [6.0, -36.0];
        let way = smooth(&deck.ahead(&guide, from, 1_000));
        assert!(way.len() > 50 && way.last().unwrap().1 == 0.0);
        for w in way.windows(3) {
            let (a, b) = (w[1].0 - w[0].0, w[2].0 - w[1].0);
            assert!(a.length() < 0.9);
            assert!(a.angle_to(b).abs() < 0.5, "{a} {b}");
        }
        let drawn = shapes(&way, Vec2::from(from), 1.0);
        assert_eq!(drawn.positions.len(), drawn.colors.len());
        let count = drawn.positions.len();
        assert!(drawn.indices.iter().all(|i| (*i as usize) < count));
    }
}
