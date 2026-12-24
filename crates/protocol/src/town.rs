//! Merrynight ("Nuit-Blanche"), the party city: on the ground of TRAPPIST-1 d, a world that keeps
//! one face to its star, a little past the edge of the night: the sky there never quite goes dark,
//! nor ever light. The ground is levelled for it; the city itself is built by the game
//! (`town.rs` there), the same for everyone.
//!
//! It is a beacon like the others ([`crate::nav::Anchor::Town`]): over the city in space, and ships
//! going down from there land round its edge, all on the ground of the one world.

use std::sync::OnceLock;

use crate::nav::{self, Anchor, Frame};
use crate::orbit::V3;
use crate::powers;
use crate::terrain::Terrain;

pub const EN: &str = "Merrynight, the party city";
pub const FR: &str = "Nuit-Blanche, la ville-fête";
/// Its world, by its place from the star.
pub const PLANET: usize = 2;
/// How far its last houses are from its middle, metres; ships land beyond.
pub const RADIUS: f32 = 150.0;
/// The ground is flat this far, and as it was again this far.
const FLAT: f64 = 330.0;
const RIM: f64 = 900.0;
/// How far from the middle of the day it is, degrees: the night begins at 90.
const FROM_NOON: f64 = 97.0;

pub struct Placed {
    pub system: usize,
    /// The beacon of its world: grounds are named by it.
    pub planet: u32,
    /// The world's seed, by which its ground is known.
    seed: u64,
    /// Its middle, from the world's centre, in the world's own frame.
    pub dir: V3,
    height: f64,
    /// The ground's frame at its middle.
    pub frame: Frame,
}

fn unit(v: V3) -> V3 {
    let l = crate::orbit::length(v);
    v.map(|c| c / l)
}

pub fn placed() -> &'static Placed {
    static AT: OnceLock<Placed> = OnceLock::new();
    AT.get_or_init(|| {
        let system = powers::merry();
        let here = &crate::reach::reachable()[system - crate::reach::FIRST].system;
        let planet = nav::beacons()
            .iter()
            .position(|b| b.system == system && b.anchor == Anchor::Planet(PLANET))
            .expect("its world is there") as u32;
        let terrain = Terrain::of(&here.planets[PLANET]);
        // The star as the world sees it (it hardly moves in its sky), then round to the night.
        let noon = unit(here.planet_state(PLANET, 0.0).position.map(|c| -c));
        let across = unit(crate::orbit::cross([0.0, 1.0, 0.0], noon));
        let (s, c) = FROM_NOON.to_radians().sin_cos();
        let about = unit([0, 1, 2].map(|k| noon[k] * c + across[k] * s + [0.0, 0.16, 0.0][k]));
        let up = unit(crate::orbit::cross(about, across));
        let side = crate::orbit::cross(up, about);
        // The flattest ground about there, out of the sea.
        let near = |x: f64, y: f64| {
            unit([0, 1, 2].map(|k| about[k] + (side[k] * x + up[k] * y) / terrain.radius))
        };
        let mut best: Option<(f64, V3, f64)> = None;
        for k in 0..260 {
            let (a, far) = (f64::from(k) * 2.399_963, 2_600.0 * f64::from(k).sqrt());
            let (x, y) = (far * a.cos(), far * a.sin());
            let here = terrain.bare_elevation(near(x, y));
            if terrain.ocean && here < 25.0 {
                continue;
            }
            let uneven = (0..8)
                .map(|i| {
                    let a = f64::from(i) * std::f64::consts::FRAC_PI_4;
                    let at = near(x + a.cos() * 420.0, y + a.sin() * 420.0);
                    (terrain.bare_elevation(at) - here).abs()
                })
                .fold(0.0, f64::max);
            if best.is_none_or(|(least, ..)| uneven < least) {
                best = Some((uneven, near(x, y), here));
            }
        }
        let (_, dir, height) = best.unwrap_or((0.0, about, terrain.bare_elevation(about)));
        // (To the block, for the paving to lie on it.)
        let height = (height / crate::terrain::BLOCK).round() * crate::terrain::BLOCK;
        let (face, cell) = terrain.cell_of(dir);
        Placed {
            system,
            planet,
            seed: terrain.seed,
            dir,
            height,
            frame: Frame::Ground {
                body: planet,
                face,
                cell,
            },
        }
    })
}

/// How far a direction is from the city's middle along the ground, on its world; none elsewhere.
pub fn away(terrain: &Terrain, dir: V3) -> Option<f64> {
    // (Asked for each column of every world: first what costs nothing.)
    static SEED: OnceLock<(u64, f64)> = OnceLock::new();
    let (seed, radius) = *SEED.get_or_init(|| {
        let here = &crate::reach::reachable()[powers::merry() - crate::reach::FIRST].system;
        let planet = &here.planets[PLANET];
        (planet.seed, planet.radius)
    });
    if terrain.seed != seed || terrain.radius != radius {
        return None;
    }
    let at = placed().dir;
    let off = [0, 1, 2].map(|k| dir[k] - at[k]);
    Some(crate::orbit::length(off) * terrain.radius)
}

/// The height of the ground there once levelled for the city.
pub fn level(terrain: &Terrain, dir: V3, bare: f64) -> f64 {
    match away(terrain, dir) {
        Some(far) if far < RIM => {
            let t = ((far - FLAT) / (RIM - FLAT)).clamp(0.0, 1.0);
            let k = t * t * (3.0 - 2.0 * t);
            placed().height * (1.0 - k) + bare * k
        }
        _ => bare,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{Leg, Nav};

    #[test]
    fn the_city_stands_on_flat_ground_in_the_dusk() {
        let nav = Nav::new();
        let at = placed();
        let (system, body, terrain) = nav.body(at.planet).unwrap();
        assert!(system == at.system && terrain.landable());
        println!("{:?}, {} m high", terrain.kind, at.height);
        for r in [0.0, 60.0, 149.0, 260.0f32] {
            for a in 0..8 {
                let (s, c) = (a as f32 * 0.785).sin_cos();
                let high = nav.ground_height(at.frame, r * c, r * s).unwrap();
                assert!(high.abs() < 0.3, "{high} at {r}");
            }
        }
        // Always a little past the evening's edge, all year long.
        for t in [0.0, 1.0e5, 2.0e5, 3.0e5, 5.0e7] {
            let up = nav::rotate(nav.body_spin(system, body, t), at.dir);
            let star = unit(nav.body_position(system, body, t).map(|c| -c));
            let height = crate::orbit::dot(up, star).asin().to_degrees();
            assert!((-16.0..-1.0).contains(&height), "{height}");
        }
    }

    #[test]
    fn ships_go_down_beside_the_city() {
        let nav = Nav::new();
        let town = (0u32..)
            .zip(&nav.beacons)
            .find(|(_, b)| b.anchor == Anchor::Town)
            .map(|(id, _)| id)
            .unwrap();
        assert!(nav.landable(town));
        let legs = nav.route_down(Frame::Station, town);
        assert_eq!(legs.last(), Some(&Leg::Land(town)));
        let over = nav.beacon_world(town, 0.0);
        let mut taken = Vec::new();
        for _ in 0..12 {
            let site = nav.landing_site(town, over, 0.0, &taken).unwrap();
            let Frame::Ground { body, .. } = site else {
                panic!();
            };
            assert_eq!(body, placed().planet);
            let (_, _, terrain) = nav.body(body).unwrap();
            let far = away(&terrain, nav::Site::new(terrain, site).up()).unwrap();
            assert!((f64::from(RADIUS)..500.0).contains(&far), "{far}");
            taken.push((site, 12.0));
            // There already: nowhere to go.
            assert!(nav.route_down(site, town).is_empty());
        }
        // From elsewhere on that world, up and down again.
        let far = nav.landing_at(placed().planet, [1.0, 0.0, 0.2], &[]);
        let legs = nav.route_down(far.unwrap(), town);
        assert_eq!(legs.last(), Some(&Leg::Land(town)), "{legs:?}");
    }
}
