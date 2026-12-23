//! Ships that fly by themselves: what the drives and the sensors among the logic's blocks
//! ([`crate::logic`]) do on a ship nobody pilots, worked out by the server ten times a second.
//!
//! - A thruster pushes the ship away from where it looks: the lighter the ship and the more of
//!   them, the harder. The way nothing pushes, the ship brakes by itself.
//! - A gyroscope turns the ship's nose to where it looks; looking ahead or behind, it rolls it.
//! - The seekers are on while the way to a place goes where they look, and go off in time for the
//!   ship to brake: one behind each thruster makes a ship that goes there. The ways to the great
//!   asteroid and home to the hangar go round the station ([`to_rock`], [`to_hangar`]).
//! - The drill mines at the same rate as a pilot's laser, and holds are the same.
//!
//! At a ship's controls its pilot decides: the sensors still see, its drives do nothing.
//! [`crate::drone`] is a miner made of nothing else.

use crate::laser::V3;
use crate::rules::{
    ASTEROID_CENTER, ASTEROID_RADIUS, ASTEROID_RELIEF, CRUISE_ACCELERATION, HANGAR_X, MOUTH_Z,
    in_hangar,
};

/// What a thruster pushes, in voxels moved at a metre a second squared, and the least a ship
/// weighs, in voxels.
pub const THRUST: f32 = 12_000.0;
pub const LEAST_MASS: usize = 200;
/// How hard a ship brakes the ways nothing pushes it, metres a second squared.
pub const BRAKE: f32 = 40.0;
/// How fast gyroscopes turn a ship, and how quickly they get there, radians a second (squared).
pub const TURN: f32 = 0.6;
pub const TURN_ACCELERATION: f32 = 1.5;
/// How far a rangefinder sees when its ship is still, metres ([`sight`]).
pub const SIGHT: f32 = 30.0;
/// How far a drill reaches, metres.
pub const DRILL: f32 = 250.0;
/// A ship going to a beacon stops this far from it, metres.
pub const BESIDE: f32 = 10.0;

/// The acceleration `count` thrusters looking the same way give a ship of so many voxels.
pub fn acceleration(count: usize, voxels: usize) -> f32 {
    (count as f32 * THRUST / voxels.max(LEAST_MASS) as f32).min(CRUISE_ACCELERATION)
}

/// How far a rangefinder sees on a ship going its way at `speed`: farther, for it to brake.
pub fn sight(speed: f32) -> f32 {
    let speed = speed.max(0.0);
    SIGHT + speed * speed / (2.0 * BRAKE) + speed * 0.3
}

/// How far from the asteroid's middle ships going there stop: clear of its highest ground, near
/// enough for a drill.
const STAND: f32 = ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF) + 70.0;

/// Ships going and coming keep to lanes this far apart, those coming between those going.
const LANE: f32 = 24.0;

fn lane(x: f32, coming: bool) -> f32 {
    let shift = if coming { LANE / 2.0 } else { 0.0 };
    ((x - shift) / LANE).round().clamp(-1.0, 1.0) * LANE + shift
}

/// How high they cross the hangar, going and coming (over the ships on their pads).
const GOING: f32 = 17.0;
const COMING: f32 = 28.0;
/// Where they come down in the hangar: over the esplanade before its entrance, to that height.
const BERTH_Z: f32 = -92.0;
const BERTH: f32 = 2.5;

/// Where to go next on the way to the great asteroid, in the station's frame; none once there.
pub fn to_rock(p: V3) -> Option<V3> {
    if in_hangar(p) {
        return Some(if p[1] < 9.0 {
            [p[0], GOING, p[2]]
        } else if (p[1] - GOING).abs() > 4.0 {
            [lane(p[0], false), GOING, p[2]]
        } else {
            [lane(p[0], false), GOING, MOUTH_Z - 60.0]
        });
    }
    // Out in front of the station, over the arch of the habitat ring, then straight there.
    if p[2] > -420.0 && p[1] < 100.0 {
        return Some([lane(p[0], false), 140.0, -330.0]);
    }
    if p[2] > -1_100.0 && p[1] < 960.0 {
        return Some([lane(p[0], false), 1_050.0, -700.0]);
    }
    let off = [0, 1, 2].map(|i| p[i] - ASTEROID_CENTER[i]);
    let far = off.iter().map(|c| c * c).sum::<f32>().sqrt();
    if far <= STAND + 1.0 {
        return None;
    }
    // To the nearest place off its ground, each ship keeping to its side.
    let aside = off[0].clamp(-STAND * 0.3, STAND * 0.3);
    let left = (STAND * STAND - aside * aside).sqrt();
    let across = off[1].hypot(off[2]).max(1e-3);
    Some([
        ASTEROID_CENTER[0] + aside,
        ASTEROID_CENTER[1] + off[1] / across * left,
        ASTEROID_CENTER[2] + off[2] / across * left,
    ])
}

/// Where to go next on the way home, in the station's frame; none once down in the hangar.
pub fn to_hangar(p: V3) -> Option<V3> {
    let x = lane(p[0], true).clamp(HANGAR_X.0 + 20.0, HANGAR_X.1 - 20.0);
    if in_hangar(p) {
        return if p[1] <= BERTH + 1.2 {
            None
        } else if (p[2] - BERTH_Z).abs() > 4.0 {
            Some([x, COMING, BERTH_Z])
        } else {
            Some([x, BERTH, BERTH_Z])
        };
    }
    if p[2] < -760.0 {
        return Some([x, 1_150.0, -700.0]);
    }
    if (p[1] - COMING).abs() > 6.0 {
        return Some([x, COMING, MOUTH_Z - 80.0]);
    }
    Some([x, COMING, BERTH_Z])
}

/// Whether a seeker looking `way` is on: the place sought is `to` from the ship, whose speed is
/// `speed` (all in one frame). Off in time to brake, and for what is hardly aside.
pub fn seeks(to: V3, way: V3, speed: V3) -> bool {
    let dot = |a: V3, b: V3| (0..3).map(|i| a[i] * b[i]).sum::<f32>();
    let ahead = dot(to, way);
    let going = dot(speed, way).max(0.0);
    ahead > 1.0
        && ahead > 0.1 * dot(to, to).sqrt()
        && ahead > going * going / (2.0 * BRAKE) + going * 0.25
}

/// How far a ray goes before the asteroid, taken as a ball of its mean radius (the station's
/// frame; `way` of length one).
pub fn meets_rock(from: V3, way: V3) -> Option<f32> {
    let off = [0, 1, 2].map(|i| from[i] - ASTEROID_CENTER[i]);
    let along = (0..3).map(|i| off[i] * way[i]).sum::<f32>();
    let square = off.iter().map(|c| c * c).sum::<f32>() - ASTEROID_RADIUS * ASTEROID_RADIUS;
    let under = along * along - square;
    (under >= 0.0 && along < 0.0 && square > 0.0).then(|| -along - under.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::distance;

    /// Follows a way from a place, at an even speed: how it went.
    fn follow(from: V3, next: fn(V3) -> Option<V3>) -> Vec<V3> {
        let mut path = vec![from];
        let mut at = from;
        while let Some(to) = next(at) {
            let far = distance(at, to);
            let step = (6.0f32).min(far.max(0.5)) / far.max(1e-3);
            at = [0, 1, 2].map(|i| at[i] + (to[i] - at[i]) * step.min(1.0));
            path.push(at);
            assert!(path.len() < 5_000, "goes round and round at {at:?}");
        }
        path
    }

    #[test]
    fn the_ways_go_there_and_back_round_the_station() {
        for x in [-80.0, -20.0, 0.0, 12.0, 60.0] {
            let out = follow([x, 1.0, -92.0], to_rock);
            let there = *out.last().unwrap();
            assert!(crate::rules::within_mining_range(there), "{there:?}");
            assert!(meets_rock(there, [0.0, 0.0, -1.0]).is_some_and(|d| d < DRILL));
            let back = follow(there, to_hangar);
            let home = *back.last().unwrap();
            assert!(in_hangar(home) && home[1] < 5.0, "{home:?}");
            for path in [out, back] {
                for pair in path.windows(2) {
                    // In and out by the mouth, over the arch, never through the rock.
                    assert_eq!(
                        in_hangar(pair[0]) != in_hangar(pair[1]),
                        (pair[0][2] < MOUTH_Z) != (pair[1][2] < MOUTH_Z)
                    );
                    if (-960.0..-840.0).contains(&pair[0][2]) {
                        assert!(pair[0][1] > 900.0, "{:?}", pair[0]);
                    }
                    assert!(distance(pair[0], ASTEROID_CENTER) > STAND - 3.0);
                }
            }
        }
    }

    #[test]
    fn a_seeker_goes_off_in_time_to_brake() {
        let ahead = [0.0, 0.0, -1.0];
        assert!(seeks([0.0, 0.0, -50.0], ahead, [0.0; 3]));
        assert!(!seeks([0.0, 0.0, 50.0], ahead, [0.0; 3]));
        assert!(!seeks([50.0, 0.0, -2.0], ahead, [0.0; 3]), "hardly aside");
        assert!(!seeks([0.0, 0.0, -50.0], ahead, [0.0, 0.0, -100.0]));
    }
}
