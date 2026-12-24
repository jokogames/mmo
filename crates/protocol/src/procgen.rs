//! Procedural generation: the same seed gives the same galaxy, on any machine.

use crate::orbit::{self, AU, SOLAR_MASS, SOLAR_RADIUS, State};
use crate::{GalaxyInfo, Orbit, Planet, PlanetKind, Source, Star, StarKind, StarSystem};

/// SplitMix64: small, fast, and stable forever, which is what a seed needs.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// In `[0, 1)`.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// In `[low, high)`, in double precision.
    pub fn range64(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * ((self.next_u64() >> 11) as f64 / (1u64 << 53) as f64)
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next_u64() % items.len() as u64) as usize]
    }
}

fn mix(a: u64, b: u64) -> u64 {
    Rng::new(a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15)).next_u64()
}

/// Home systems lie on the galaxy's spiral arms, this many light years apart at the least: far
/// enough that a new probe meets nobody before it is ready to.
pub const HOME_SPACING_LY: f64 = 60.0;

const SYLLABLES: &[&str] = &[
    "ka", "ri", "on", "vel", "tha", "mor", "ae", "lis", "dra", "nox", "sel", "ur", "zan", "ce",
    "pho", "ith", "qua", "rel", "syn", "tor",
];

fn proper_name(rng: &mut Rng, syllables: usize) -> String {
    let mut name: String = (0..syllables).map(|_| *rng.pick(SYLLABLES)).collect();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    name
}

pub fn galaxy_info(id: &str, seed: u64) -> GalaxyInfo {
    let mut rng = Rng::new(seed);
    GalaxyInfo {
        id: id.to_string(),
        name: format!("{} Spiral", proper_name(&mut rng, 3)),
        seed,
    }
}

/// The `index`-th home system of a galaxy: the first ones near the core's edge, the next ones
/// further out along four arms.
pub fn home_system(galaxy_seed: u64, index: u64) -> StarSystem {
    let mut rng = Rng::new(mix(galaxy_seed, index));
    let arm = (index % 4) as f64;
    let along = (index / 4) as f64;
    let radius = 2_000.0 + along * HOME_SPACING_LY * 1.5;
    let angle = arm * std::f64::consts::FRAC_PI_2 + radius / 3_000.0;
    let galactic_position = [
        radius * angle.cos(),
        (rng.unit() as f64 - 0.5) * 40.0,
        radius * angle.sin(),
    ];

    let syllables = 2 + (rng.next_u64() % 2) as usize;
    let name = proper_name(&mut rng, syllables);
    // A star like the Sun, give or take: its size and colour follow its mass.
    let solar_masses = rng.range64(0.75, 1.3);
    let color = if solar_masses < 0.85 {
        [1.0, 0.72, 0.45]
    } else if solar_masses < 1.05 {
        [1.0, 0.9, 0.72]
    } else if solar_masses < 1.2 {
        [1.0, 0.97, 0.9]
    } else {
        [0.85, 0.9, 1.0]
    };
    let star = Star {
        radius: SOLAR_RADIUS * solar_masses.powf(0.8),
        mass: SOLAR_MASS * solar_masses,
        color,
        kind: StarKind::Shining,
    };
    // Where water stays liquid: the star's light grows as about the fourth power of its mass.
    let habitable = AU * solar_masses * solar_masses;

    let count = 4 + (rng.next_u64() % 3) as usize;
    let mut distances = Vec::with_capacity(count);
    let mut a = habitable * rng.range64(0.35, 0.5);
    for _ in 0..count {
        distances.push(a);
        a *= rng.range64(1.55, 2.05);
    }
    // The viable world is the one nearest the habitable distance, placed right on it.
    let viable = distances
        .iter()
        .enumerate()
        .min_by(|x, y| {
            (x.1 / habitable)
                .ln()
                .abs()
                .total_cmp(&(y.1 / habitable).ln().abs())
        })
        .map(|(i, _)| i)
        .unwrap_or(1)
        .max(1);
    distances[viable] = habitable * rng.range64(0.95, 1.05);

    let mut planets = Vec::with_capacity(count);
    for (i, &a) in distances.iter().enumerate() {
        let kind = if i == viable {
            PlanetKind::Viable
        } else if a < habitable * 0.6 {
            PlanetKind::Molten
        } else if a < habitable * 2.4 {
            PlanetKind::Rocky
        } else if rng.unit() < 0.6 {
            PlanetKind::GasGiant
        } else {
            PlanetKind::Ice
        };
        // Radius (m), density (kg/m³), colour, hours in a day.
        let (radius, density, color, day_hours) = match kind {
            PlanetKind::Molten => (
                rng.range64(1.8e6, 4.0e6),
                5_400.0,
                [0.55, 0.18, 0.06],
                rng.range64(30.0, 400.0),
            ),
            PlanetKind::Rocky => (
                rng.range64(2.4e6, 6.2e6),
                5_000.0,
                [0.45, 0.38, 0.32],
                rng.range64(15.0, 60.0),
            ),
            PlanetKind::Viable => (
                rng.range64(5.6e6, 7.0e6),
                5_500.0,
                [0.16, 0.36, 0.55],
                rng.range64(18.0, 32.0),
            ),
            PlanetKind::Ice => (
                rng.range64(2.0e7, 2.6e7),
                1_600.0,
                [0.7, 0.82, 0.9],
                rng.range64(14.0, 20.0),
            ),
            PlanetKind::GasGiant => (
                rng.range64(5.0e7, 7.4e7),
                1_250.0,
                *rng.pick(&[[0.75, 0.55, 0.35], [0.5, 0.6, 0.75], [0.7, 0.65, 0.5]]),
                rng.range64(9.0, 12.0),
            ),
        };
        let mass = density * 4.0 / 3.0 * std::f64::consts::PI * radius * radius * radius;
        planets.push(Planet {
            name: format!("{name} {}", ["I", "II", "III", "IV", "V", "VI", "VII"][i]),
            kind,
            radius,
            mass,
            orbit: Orbit {
                a,
                eccentricity: rng.range64(0.0, 0.06),
                inclination: rng.range64(0.0, 0.05),
                node: rng.range64(0.0, std::f64::consts::TAU),
                periapsis: rng.range64(0.0, std::f64::consts::TAU),
                anomaly: rng.range64(0.0, std::f64::consts::TAU),
            },
            day: day_hours * 3_600.0,
            color,
            has_ring: kind == PlanetKind::GasGiant && rng.unit() < 0.7,
            // Mixed apart from the system's stream, so older systems are drawn as they were.
            seed: mix(mix(galaxy_seed, index), 0x7E44_A1F0 + i as u64),
        });
    }

    StarSystem {
        index,
        name,
        galactic_position,
        star,
        planets,
        companions: Vec::new(),
        cloud: None,
        source: Source::Made,
    }
}

/// Where a probe wakes up in its home system at universe time `time`: on a circular orbit around
/// the star a little beyond the viable world's, a few degrees behind it, going the same way.
pub fn arrival_state(system: &StarSystem, time: f64) -> State {
    let viable = system
        .planets
        .iter()
        .position(|p| p.kind == PlanetKind::Viable)
        .unwrap_or(0);
    let planet = system.planet_state(viable, time);
    let r = orbit::length(planet.position) * 1.06;
    let toward = orbit::scale(planet.position, 1.0 / orbit::length(planet.position));
    let normal = orbit::cross(planet.position, planet.velocity);
    let normal = orbit::scale(normal, 1.0 / orbit::length(normal));
    // A few degrees back along the orbit: the world ahead, small, findable.
    let back = -0.02f64;
    let ahead = orbit::cross(normal, toward);
    let direction = orbit::add(
        orbit::scale(toward, back.cos()),
        orbit::scale(ahead, back.sin()),
    );
    let position = orbit::scale(direction, r);
    let along = orbit::cross(normal, direction);
    State {
        position,
        velocity: orbit::scale(along, orbit::circular_speed(system.star.mu(), r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_system() {
        assert_eq!(home_system(42, 3), home_system(42, 3));
        assert_ne!(home_system(42, 3), home_system(42, 4));
    }

    #[test]
    fn every_home_has_one_viable_world() {
        for index in 0..50 {
            let system = home_system(7, index);
            let viable = system
                .planets
                .iter()
                .filter(|p| p.kind == PlanetKind::Viable)
                .count();
            assert_eq!(viable, 1, "system {index}");
        }
    }

    #[test]
    fn systems_are_at_real_scale() {
        for index in 0..30 {
            let system = home_system(11, index);
            assert!(system.star.radius > 4.0e8 && system.star.radius < 1.0e9);
            let viable = system
                .planets
                .iter()
                .find(|p| p.kind == PlanetKind::Viable)
                .unwrap();
            let year = orbit::period(
                &viable.orbit.elements().state(system.star.mu()),
                system.star.mu(),
            )
            .unwrap()
                / 86_400.0;
            assert!(year > 100.0 && year < 1_000.0, "{year} days");
            for (i, planet) in system.planets.iter().enumerate() {
                // A planet's own sphere of influence holds it with room to orbit.
                assert!(
                    system.sphere_of_influence(i) > planet.radius * 20.0,
                    "{}",
                    planet.name
                );
            }
        }
    }

    #[test]
    fn a_probe_arrives_on_a_circular_orbit_near_the_viable_world() {
        let system = home_system(5, 2);
        let state = arrival_state(&system, 1_000.0);
        let r = orbit::length(state.position);
        let v = orbit::length(state.velocity);
        assert!((v - orbit::circular_speed(system.star.mu(), r)).abs() < 1e-6 * v);
        assert_eq!(system.dominant(state.position, 1_000.0), None);
        // A day later it has gone round the star a little, still at the same distance.
        let later = system.coast(&state, 1_000.0, 87_400.0);
        assert!((orbit::length(later.position) - r).abs() < 1e-6 * r);
    }

    #[test]
    fn homes_are_far_apart() {
        let systems: Vec<_> = (0..40)
            .map(|i| home_system(1, i).galactic_position)
            .collect();
        for (i, a) in systems.iter().enumerate() {
            for b in &systems[i + 1..] {
                let d =
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                assert!(d >= HOME_SPACING_LY, "{d}");
            }
        }
    }
}
