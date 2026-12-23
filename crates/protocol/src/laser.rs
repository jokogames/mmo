//! The pulling and the pushing lasers: blocks of a station, a ship or a base ([`crate::logic`])
//! that, while they are on, send a beam straight ahead of them. The first thing it meets stops it;
//! when that is a ship, the ship is drawn along the beam to the laser, or driven away from it.
//! Nothing else is moved.
//!
//! A ship flown is moved by its pilot's game, on top of its own speed: engines are stronger than a
//! beam. A ship nobody flies is moved by the server. One landed on a world stays where it is.

use crate::logic::{self, Kind};

/// How far a beam goes, metres.
pub const RANGE: f32 = 150.0;
/// How fast it moves a ship at most, and how quickly it gets there, metres a second (squared).
pub const SPEED: f32 = 16.0;
pub const ACCELERATION: f32 = 10.0;
/// A ship drawn in is held this far from the laser, metres.
pub const HOLD: f32 = 2.0;

pub type V3 = [f32; 3];

/// A laser's beam, in the frame of what it stands on: the way it goes, and whether it pulls.
/// `None` for any other voxel. (Whether it is on is the circuit's to say.)
pub fn beam(paint: u8) -> Option<(V3, bool)> {
    let kind = Kind::of(paint).filter(|k| k.is_laser())?;
    let way = logic::way_of(paint)?;
    Some((way.map(|c| c as f32), kind == Kind::Pull))
}

/// The speed a beam wants a ship to have, whose hull it meets `far` metres off.
pub fn wanted(way: V3, pulls: bool, far: f32) -> V3 {
    let speed = if pulls {
        // No faster than it can still stop at its hold, and let out again if it is nearer.
        let left = far - HOLD;
        let stopping = (1.4 * ACCELERATION * left.max(0.0)).sqrt();
        -stopping.min(2.0 * left).clamp(-2.0, SPEED)
    } else {
        SPEED
    };
    way.map(|c| c * speed)
}

/// A speed brought toward the one wanted, for `dt` seconds.
pub fn eased(speed: V3, wanted: V3, dt: f32) -> V3 {
    let gap = [0, 1, 2].map(|i| wanted[i] - speed[i]);
    let far = gap.iter().map(|g| g * g).sum::<f32>().sqrt();
    let step = ACCELERATION * dt;
    if far <= step {
        return wanted;
    }
    [0, 1, 2].map(|i| speed[i] + gap[i] / far * step)
}

/// The first voxel a ray meets within `reach`, and how far: voxels `scale` metres a side, one
/// centred on the origin; `from` and `way` (of length one) in their frame.
pub fn meets(
    from: V3,
    way: V3,
    reach: f32,
    scale: f32,
    solid: impl Fn([i32; 3]) -> bool,
) -> Option<([i32; 3], f32)> {
    let o = from.map(|c| c / scale + 0.5);
    let mut cell = o.map(|c| c.floor() as i32);
    let mut next = [f32::INFINITY; 3];
    for i in 0..3 {
        if way[i] > 0.0 {
            next[i] = (cell[i] as f32 + 1.0 - o[i]) / way[i];
        } else if way[i] < 0.0 {
            next[i] = (cell[i] as f32 - o[i]) / way[i];
        }
    }
    let mut far = 0.0;
    while far * scale <= reach {
        if solid(cell) {
            return Some((cell, far * scale));
        }
        let i = (0..3).min_by(|a, b| next[*a].total_cmp(&next[*b]))?;
        far = next[i];
        cell[i] += way[i].signum() as i32;
        next[i] += way[i].abs().recip();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_the_voxel_ahead() {
        let wall = |c: [i32; 3]| c[0] == 8;
        let (cell, far) = meets([0.0; 3], [1.0, 0.0, 0.0], 10.0, 0.25, wall).unwrap();
        assert_eq!(cell, [8, 0, 0]);
        assert!((far - (2.0 - 0.125)).abs() < 1e-4, "{far}");
        assert!(meets([0.0; 3], [1.0, 0.0, 0.0], 1.5, 0.25, wall).is_none());
        assert!(meets([0.0; 3], [-1.0, 0.0, 0.0], 10.0, 0.25, wall).is_none());
        let slant = [0.6, 0.8, 0.0];
        assert_eq!(meets([0.0; 3], slant, 10.0, 0.25, wall).unwrap().0[0], 8);
    }

    #[test]
    fn a_beam_draws_a_ship_in_and_holds_it() {
        let (way, pulls) = beam(Kind::Pull.paint()).unwrap();
        assert!(pulls && beam(Kind::Push.paint()) == Some((way, false)));
        assert_eq!(beam(Kind::Or.paint()), None);
        let (mut far, mut speed) = (60.0, [0.0; 3]);
        for _ in 0..600 {
            speed = eased(speed, wanted(way, true, far), 0.1);
            far += speed[1] * 0.1;
        }
        assert!((HOLD - 1.0..HOLD + 1.0).contains(&far), "{far}");
        assert_eq!(wanted(way, false, 5.0)[1], SPEED);
    }
}
