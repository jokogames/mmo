//! Ways round what stands in the way: on foot, steps found on the ground about the walker; in
//! space, the direction nearest the one wished that is clear.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use bevy::prelude::*;

/// The squares a way on foot is found over, metres.
const CELL: f32 = 0.5;
/// How far about one looks, in cells, and how many of them at most.
const WINDOW: i32 = 44;
const MOST: usize = 2_600;

/// Whether one can go straight from a point to another: `stand` gives the height one would stand
/// at there, coming from a height, if one can stand there.
pub fn straight(from: Vec3, to: Vec3, stand: &impl Fn(Vec2, f32) -> Option<f32>) -> bool {
    let gap = to.xz() - from.xz();
    let steps = (gap.length() / 0.25).ceil().max(1.0) as i32;
    let mut y = from.y;
    (1..=steps).all(|k| {
        let p = from.xz() + gap * (k as f32 / steps as f32);
        match stand(p, y) {
            Some(top) => {
                y = top;
                true
            }
            None => false,
        }
    })
}

/// The way from a point to another round what cannot be stood on: the points to go by, the first
/// one next; as near the end as one gets when it cannot be reached, or is far.
pub fn find(from: Vec3, to: Vec3, stand: &impl Fn(Vec2, f32) -> Option<f32>) -> Vec<Vec3> {
    let here = from.xz();
    let at = |c: IVec2| here + c.as_vec2() * CELL;
    let left = |c: IVec2| at(c).distance(to.xz()) / CELL;
    // (What is left is a little overrated: a way almost the shortest, found much sooner.)
    let rank = |cost: f32, c: IVec2| Reverse(((cost + left(c) * 1.2) * 1_000.0) as u32);
    let mut best: HashMap<IVec2, (f32, IVec2, f32)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    best.insert(IVec2::ZERO, (0.0, IVec2::ZERO, from.y));
    heap.push((rank(0.0, IVec2::ZERO), 0, 0));
    let mut nearest = (left(IVec2::ZERO), IVec2::ZERO);
    let mut seen = 0;
    while let Some((order, x, z)) = heap.pop() {
        let c = IVec2::new(x, z);
        let (cost, _, y) = best[&c];
        if order != rank(cost, c) {
            continue;
        }
        if left(c) < nearest.0 {
            nearest = (left(c), c);
        }
        seen += 1;
        if left(c) < 1.0 || seen > MOST {
            break;
        }
        for (dx, dz) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let n = c + IVec2::new(dx, dz);
            if n.abs().max_element() > WINDOW {
                continue;
            }
            let step = if dx != 0 && dz != 0 { 1.415 } else { 1.0 };
            let known = best.get(&n).map_or(f32::INFINITY, |b| b.0);
            if cost + step >= known {
                continue;
            }
            let Some(top) = stand(at(n), y) else {
                continue;
            };
            // Up and down cost a little, so that one goes round rather than over.
            let total = cost + step + (top - y).abs() * 1.5;
            if total < known {
                best.insert(n, (total, c, top));
                heap.push((rank(total, n), n.x, n.y));
            }
        }
    }
    let mut cells = vec![nearest.1];
    while let Some((_, before, _)) = cells.last().and_then(|c| best.get(c))
        && cells.last() != Some(&IVec2::ZERO)
    {
        cells.push(*before);
    }
    cells.reverse();
    let points: Vec<Vec3> = cells
        .iter()
        .map(|c| at(*c).extend(best[c].2).xzy())
        .collect();
    // Straight wherever one can.
    let mut way = Vec::new();
    let mut i = 0;
    while i + 1 < points.len() {
        let mut j = (i + 24).min(points.len() - 1);
        while j > i + 1 && !straight(points[i], points[j], stand) {
            j -= 1;
        }
        way.push(points[j]);
        i = j;
    }
    way
}

/// How far aside a pilot looks for a way, degrees.
const ASIDE: [f32; 8] = [8.0, 16.0, 26.0, 38.0, 52.0, 70.0, 95.0, 125.0];

/// The way to fly when the one wished is not clear as far as `reach`: the nearest to it that is,
/// or that is clear the farthest. None: the one wished will do. `free` says how far a way is clear.
pub fn dodge(
    wished: Vec3,
    nose: Vec3,
    reach: f32,
    free: &dyn Fn(Vec3, f32) -> f32,
) -> Option<Vec3> {
    let straight = free(wished, reach);
    if straight >= reach {
        return None;
    }
    let (side, up) = wished.any_orthonormal_pair();
    let mut farthest = (straight, wished);
    for angle in ASIDE {
        let (out, along) = angle.to_radians().sin_cos();
        let mut found: Option<(f32, Vec3)> = None;
        for k in 0..12 {
            let turn = Vec2::from_angle(k as f32 / 12.0 * std::f32::consts::TAU);
            let way = wished * along + (side * turn.x + up * turn.y) * out;
            let clear = free(way, reach);
            if clear > farthest.0 {
                farthest = (clear, way);
            }
            // Of those as near, the one that turns the ship least.
            if clear >= reach && found.is_none_or(|(d, _)| way.dot(nose) > d) {
                found = Some((way.dot(nose), way));
            }
        }
        if let Some((_, way)) = found {
            return Some(way);
        }
    }
    Some(farthest.1)
}

/// How far one goes along a way before being in a ball (as far as one likes if never, or if
/// leaving it).
pub fn to_ball(from: Vec3, way: Vec3, center: Vec3, radius: f32) -> f32 {
    let to = center - from;
    let along = to.dot(way);
    if along <= 0.0 {
        return f32::INFINITY;
    }
    let miss = (to - way * along).length_squared();
    let half = radius * radius - miss;
    if half <= 0.0 {
        return f32::INFINITY;
    }
    (along - half.sqrt()).max(0.0)
}

/// Where a way enters a box and leaves it, if it does.
pub fn through_box(from: Vec3, way: Vec3, min: Vec3, max: Vec3) -> Option<(f32, f32)> {
    let (a, b) = ((min - from) / way, (max - from) / way);
    let enter = a.min(b).max_element().max(0.0);
    let leave = a.max(b).min_element();
    (enter < leave).then_some((enter, leave))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_walks_round_a_wall_and_up_steps_but_not_cliffs() {
        // A wall across the way, 12 m long; steps beyond it.
        let stand = |p: Vec2, y: f32| {
            let wall = (p.y - 5.0).abs() < 0.6 && p.x.abs() < 6.0;
            let top = if p.y > 8.0 { 0.5 } else { 0.0 };
            (!wall && top - y < 0.55).then_some(top)
        };
        let to = Vec3::new(0.0, 0.5, 12.0);
        assert!(!straight(Vec3::ZERO, to, &stand));
        let way = find(Vec3::ZERO, to, &stand);
        let mut at = Vec3::ZERO;
        let mut length = 0.0;
        for p in &way {
            assert!(straight(at, *p, &stand), "{at} {p}");
            length += at.xz().distance(p.xz());
            at = *p;
        }
        assert!(at.xz().distance(to.xz()) < 0.8, "{at}");
        assert!(length < 19.0, "{length}");
        // A cliff all across: as near as one gets.
        let cliff = |p: Vec2, y: f32| {
            let top = if p.y > 8.0 { 3.0 } else { 0.0 };
            (top - y < 0.55).then_some(top)
        };
        let end = *find(Vec3::ZERO, to, &cliff).last().unwrap();
        assert!((7.0..=8.0).contains(&end.z), "{end}");
    }

    #[test]
    fn a_ship_goes_round_a_ball_by_the_nearest_side() {
        let ball = (Vec3::new(100.0, 0.0, -1_000.0), 300.0);
        let free = |way: Vec3, _: f32| to_ball(Vec3::ZERO, way, ball.0, ball.1);
        let way = dodge(Vec3::NEG_Z, Vec3::NEG_Z, 2_000.0, &free).unwrap();
        assert!(way.x < 0.0 && way.z < -0.85, "{way}");
        assert!(free(way, 0.0) >= 2_000.0);
        // Nothing before it: straight on.
        assert!(dodge(Vec3::X, Vec3::X, 2_000.0, &free).is_none());
        assert_eq!(
            through_box(
                Vec3::ZERO,
                Vec3::X,
                Vec3::new(2.0, -1.0, -1.0),
                Vec3::new(3.0, 1.0, 1.0)
            ),
            Some((2.0, 3.0))
        );
    }
}
