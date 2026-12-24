//! Our own solar system, as it is: the Sun, its eight planets and the dwarf worlds that have moons at their real sizes, masses and
//! days, on their real orbits (J2000 mean elements, JPL's approximate positions of the major
//! planets), and Everlasting Encounter, the station every player starts from, near the Sun–Earth L2 point where
//! JWST flew.
//!
//! The universe clock reads zero at the start of the year 2144; planets are placed for that date
//! from their J2000 elements, then follow their Kepler orbits.

use crate::orbit::{self, AU, SOLAR_MASS, SOLAR_RADIUS, State};
use crate::{Orbit, Planet, PlanetKind, Source, Star, StarKind, StarSystem};

/// Years from J2000 (2000-01-01 12:00) to universe time zero.
pub const YEARS_FROM_J2000: f64 = 144.0;
const JULIAN_YEAR: f64 = 365.25 * 86_400.0;

/// The station's name.
/// Everlasting Encounter (in French, Éternelle Rencontre): humanity's first giant station, this
/// far out, where every explorer sent to save it arrives and leaves from, for a long time to come.
pub const STATION_NAME: &str = "Everlasting Encounter";

/// How far Everlasting Encounter stands off the Sun–Earth line, toward the ecliptic's north, metres: like JWST on
/// its halo orbit, it is never in the Earth's shadow, so the Sun is never hidden.
const HALO_OFFSET: f64 = 7.0e8;

struct Body {
    name: &'static str,
    kind: PlanetKind,
    /// Semi-major axis (AU), eccentricity, inclination, mean longitude, longitude of
    /// perihelion, longitude of the ascending node (degrees), at J2000.
    elements: [f64; 6],
    radius: f64,
    mass: f64,
    /// Sidereal day, hours; negative when it turns backwards.
    day: f64,
    color: [f32; 3],
    ring: bool,
}

const BODIES: [Body; 12] = [
    Body {
        name: "Mercury",
        kind: PlanetKind::Rocky,
        elements: [
            0.387_099_27,
            0.205_635_93,
            7.004_979_02,
            252.250_323_5,
            77.457_796_28,
            48.330_765_93,
        ],
        radius: 2.4397e6,
        mass: 3.3011e23,
        day: 1_407.6,
        color: [0.35, 0.33, 0.31],
        ring: false,
    },
    Body {
        name: "Venus",
        kind: PlanetKind::Molten,
        elements: [
            0.723_335_66,
            0.006_776_72,
            3.394_676_05,
            181.979_099_5,
            131.602_467_18,
            76.679_842_55,
        ],
        radius: 6.0518e6,
        mass: 4.8675e24,
        day: -5_832.5,
        color: [0.85, 0.75, 0.55],
        ring: false,
    },
    Body {
        name: "Earth",
        kind: PlanetKind::Viable,
        elements: [
            1.000_002_61,
            0.016_711_23,
            -0.000_015_31,
            100.464_571_66,
            102.937_681_93,
            0.0,
        ],
        radius: 6.371e6,
        mass: 5.9722e24,
        day: 23.9345,
        color: [0.16, 0.36, 0.55],
        ring: false,
    },
    Body {
        name: "Mars",
        kind: PlanetKind::Rocky,
        elements: [
            1.523_710_34,
            0.093_394_1,
            1.849_691_42,
            -4.553_432_05,
            -23.943_629_59,
            49.559_538_91,
        ],
        radius: 3.3895e6,
        mass: 6.4171e23,
        day: 24.6229,
        color: [0.6, 0.28, 0.14],
        ring: false,
    },
    Body {
        name: "Jupiter",
        kind: PlanetKind::GasGiant,
        elements: [
            5.202_887,
            0.048_386_24,
            1.304_396_95,
            34.396_440_51,
            14.728_479_83,
            100.473_909_09,
        ],
        radius: 6.9911e7,
        mass: 1.8982e27,
        day: 9.925,
        color: [0.75, 0.62, 0.48],
        ring: false,
    },
    Body {
        name: "Saturn",
        kind: PlanetKind::GasGiant,
        elements: [
            9.536_675_94,
            0.053_861_79,
            2.485_991_87,
            49.954_244_23,
            92.598_878_31,
            113.662_424_48,
        ],
        radius: 5.8232e7,
        mass: 5.6834e26,
        day: 10.656,
        color: [0.8, 0.72, 0.55],
        ring: true,
    },
    Body {
        name: "Uranus",
        kind: PlanetKind::GasGiant,
        elements: [
            19.189_164_64,
            0.047_257_44,
            0.772_637_83,
            313.238_104_51,
            170.954_276_3,
            74.016_925_03,
        ],
        radius: 2.5362e7,
        mass: 8.681e25,
        day: -17.24,
        color: [0.6, 0.8, 0.85],
        ring: false,
    },
    Body {
        name: "Neptune",
        kind: PlanetKind::GasGiant,
        elements: [
            30.069_922_76,
            0.008_590_48,
            1.770_043_47,
            -55.120_029_69,
            44.964_762_27,
            131.784_225_74,
        ],
        radius: 2.4622e7,
        mass: 1.024_13e26,
        day: 16.11,
        color: [0.3, 0.45, 0.85],
        ring: false,
    },
    // The dwarf worlds that have moons: Pluto from the same table, the others from their orbits
    // about 2020 brought back to J2000.
    Body {
        name: "Pluto",
        kind: PlanetKind::Ice,
        elements: [
            39.482_116_75,
            0.248_827_3,
            17.140_012_06,
            238.929_038_33,
            224.068_916_29,
            110.303_936_84,
        ],
        radius: 1.1883e6,
        mass: 1.303e22,
        day: -153.293,
        color: [0.74, 0.62, 0.5],
        ring: false,
    },
    Body {
        name: "Haumea",
        kind: PlanetKind::Ice,
        elements: [43.12, 0.1958, 28.21, 194.2, 1.2, 122.16],
        radius: 7.8e5,
        mass: 4.006e21,
        day: 3.9155,
        color: [0.8, 0.8, 0.82],
        ring: true,
    },
    Body {
        name: "Makemake",
        kind: PlanetKind::Ice,
        elements: [45.43, 0.161, 28.98, 156.4, 14.4, 79.62],
        radius: 7.15e5,
        mass: 3.1e21,
        day: 22.83,
        color: [0.72, 0.52, 0.4],
        ring: false,
    },
    Body {
        name: "Eris",
        kind: PlanetKind::Ice,
        elements: [67.86, 0.436, 44.04, 20.6, 187.55, 35.95],
        radius: 1.163e6,
        mass: 1.66e22,
        day: 378.9,
        color: [0.86, 0.86, 0.85],
        ring: false,
    },
];

/// The true anomaly for a mean anomaly `m` (radians) on an ellipse of eccentricity `e`.
fn true_anomaly(m: f64, e: f64) -> f64 {
    let mut ea = if e < 0.8 { m } else { std::f64::consts::PI };
    for _ in 0..30 {
        let step = (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
        ea -= step;
        if step.abs() < 1e-14 {
            break;
        }
    }
    2.0 * ((1.0 + e).sqrt() * (ea / 2.0).sin()).atan2((1.0 - e).sqrt() * (ea / 2.0).cos())
}

/// The solar system at universe time zero's date.
pub fn sol() -> StarSystem {
    let star = Star {
        radius: SOLAR_RADIUS,
        mass: SOLAR_MASS,
        color: [1.0, 0.95, 0.88],
        kind: StarKind::Shining,
    };
    let mu = star.mu();
    let planets = BODIES
        .iter()
        .enumerate()
        .map(|(i, body)| {
            let [a, e, inclination, longitude, perihelion, node] = body.elements;
            let a = a * AU;
            // Carried from J2000 to the start of the universe clock at its mean motion.
            let motion = (mu / (a * a * a)).sqrt();
            let mean =
                (longitude - perihelion).to_radians() + motion * YEARS_FROM_J2000 * JULIAN_YEAR;
            let mean = mean.rem_euclid(std::f64::consts::TAU);
            Planet {
                name: body.name.to_string(),
                kind: body.kind,
                radius: body.radius,
                mass: body.mass,
                orbit: Orbit {
                    a,
                    eccentricity: e,
                    inclination: inclination.to_radians(),
                    node: node.to_radians(),
                    periapsis: (perihelion - node).to_radians(),
                    anomaly: true_anomaly(mean, e),
                },
                day: body.day * 3_600.0,
                color: body.color,
                has_ring: body.ring,
                seed: 0x501_0000 + i as u64,
            }
        })
        .collect();
    StarSystem {
        index: 0,
        name: "Sol".to_string(),
        galactic_position: [8_178.0 * 3.2616, 20.0, 0.0],
        star,
        planets,
        companions: Vec::new(),
        cloud: None,
        source: Source::Real,
    }
}

/// The Earth's index among the planets of [`sol`].
pub const EARTH: usize = 2;

/// Where Everlasting Encounter is around the Sun at universe time `time`: on the Sun–Earth line beyond the Earth,
/// at the L2 point (where the pull of both and the turning of the line balance), a little off it.
/// It goes round the Sun with the Earth, once a year.
pub fn station_state(system: &StarSystem, time: f64) -> State {
    let earth = system.planet_state(EARTH, time);
    let hill = system.planets[EARTH].mu() / (3.0 * system.star.mu());
    let beyond = 1.0 + hill.cbrt();
    let mut position = orbit::scale(earth.position, beyond);
    position[1] += HALO_OFFSET;
    State {
        position,
        velocity: orbit::scale(earth.velocity, beyond),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_planets_are_where_they_should_be() {
        let system = sol();
        assert_eq!(system.planets.len(), 12);
        assert_eq!(system.planets[EARTH].name, "Earth");
        let year = orbit::period(
            &system.planets[EARTH]
                .orbit
                .elements()
                .state(system.star.mu()),
            system.star.mu(),
        )
        .unwrap();
        assert!(
            (year / 86_400.0 - 365.25).abs() < 0.5,
            "{}",
            year / 86_400.0
        );
        // Every planet stays between its perihelion and aphelion.
        for planet in &system.planets {
            let state = planet.orbit.elements().state(system.star.mu());
            let r = orbit::length(state.position);
            let o = &planet.orbit;
            assert!(
                r >= o.a * (1.0 - o.eccentricity) * 0.999
                    && r <= o.a * (1.0 + o.eccentricity) * 1.001
            );
        }
    }

    #[test]
    fn the_earth_on_its_j2000_date() {
        // Checked against the J2000 date itself: on 2000-01-01 the Earth was at about 100° of
        // heliocentric longitude (the Sun seen from it at about 280°).
        let [_, e, _, longitude, perihelion, _] = BODIES[EARTH].elements;
        let nu = true_anomaly((longitude - perihelion).to_radians(), e);
        let heliocentric = (nu.to_degrees() + perihelion).rem_euclid(360.0);
        assert!((heliocentric - 100.4).abs() < 2.5, "{heliocentric}");
    }

    #[test]
    fn station_is_beyond_the_earth_at_about_one_and_a_half_million_km() {
        let system = sol();
        for t in [0.0, 1.0e6, 1.5e7] {
            let earth = system.planet_state(EARTH, t);
            let station = station_state(&system, t);
            let gap = orbit::sub(station.position, earth.position);
            let d = orbit::length(gap);
            assert!((1.5e9..1.8e9).contains(&d), "{d}");
            // Away from the Sun: further from it than the Earth.
            assert!(orbit::length(station.position) > orbit::length(earth.position));
        }
    }
}
