//! The rarer things of the sky: pulsars alone or in pairs, black holes, what is left of dead stars,
//! a supernova under way, magnetars. The famous ones are the real ones, where astronomers put them
//! (ATNF pulsar catalogue, Gaia DR3 and DR4, GRAVITY; the figures rounded); a few more are made up,
//! about as many, against each other, as there really are: some ten pulsars for a black hole, one
//! pulsar in ten in a pair, one supernova at most.
//!
//! They come after every other system and beacon: keep their order, and add new ones at the end
//! (saved places name systems and beacons by number).

use crate::nav::{LIGHT_YEAR, sky_direction};
use crate::orbit::{AU, G, SOLAR_MASS, SOLAR_RADIUS};
use crate::stars::blackbody;
use crate::{Cloud, CloudKind, Companion, Orbit, Source, Star, StarKind, StarSystem};
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// A thing of the sky one can go to, and its system.
pub struct Exotic {
    pub en: &'static str,
    pub fr: &'static str,
    /// Light years from the Sun, in the game's frame.
    pub position: [f64; 3],
    pub system: StarSystem,
}

pub fn exotics() -> &'static [Exotic] {
    static ALL: OnceLock<Vec<Exotic>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = known();
        all.extend(made());
        all
    })
}

/// How fast a supernova's shell flies out, metres a second.
pub const EJECTA_SPEED: f64 = 1.0e7;

/// A neutron star's radius, metres.
const NEUTRON: f64 = 12_000.0;

fn neutron(mass: f64, period: f64) -> Star {
    Star {
        radius: NEUTRON,
        mass: mass * SOLAR_MASS,
        color: [0.62, 0.78, 1.0],
        kind: StarKind::Pulsar { period },
    }
}

fn hole(mass: f64, feeding: bool) -> Star {
    Star {
        radius: horizon(mass * SOLAR_MASS),
        mass: mass * SOLAR_MASS,
        color: [1.0, 0.72, 0.42],
        kind: StarKind::BlackHole { feeding },
    }
}

fn shining(mass: f64, radius: f64, kelvin: f64) -> Star {
    Star {
        radius: radius * SOLAR_RADIUS,
        mass: mass * SOLAR_MASS,
        color: blackbody(kelvin),
        kind: StarKind::Shining,
    }
}

fn white_dwarf(mass: f64, kelvin: f64) -> Star {
    Star {
        kind: StarKind::WhiteDwarf,
        ..shining(mass, 0.0125, kelvin)
    }
}

/// How long a real neutron star takes to turn when nobody has measured it, seconds: only for its
/// drawing, told as unknown.
pub const UNKNOWN_TURN: f64 = 9.0;

/// The horizon of a black hole of that mass (kilograms), metres.
pub fn horizon(mass: f64) -> f64 {
    2.0 * G * mass / (299_792_458.0f64 * 299_792_458.0)
}

/// A companion going round in so many days.
fn companion(name: &str, star: Star, around: f64, days: f64, eccentricity: f64) -> Companion {
    let mu = G * (star.mass + around * SOLAR_MASS);
    Companion {
        name: name.to_string(),
        star,
        made: false,
        orbit: Orbit {
            a: (mu * (days * 86_400.0 / TAU).powi(2)).cbrt(),
            eccentricity,
            inclination: 0.3,
            node: 0.4,
            periapsis: 1.1,
            anomaly: 0.7,
        },
    }
}

fn cloud(kind: CloudKind, light_years: f64, color: [f32; 3]) -> Option<Cloud> {
    Some(Cloud {
        kind,
        radius: light_years * LIGHT_YEAR,
        color,
    })
}

#[allow(clippy::too_many_arguments)]
fn at(
    en: &'static str,
    fr: &'static str,
    (ra, dec, light_years): (f64, f64, f64),
    star: Star,
    companions: Vec<Companion>,
    cloud: Option<Cloud>,
    source: Source,
) -> Exotic {
    let position = sky_direction(ra, dec).map(|c| c * light_years);
    Exotic {
        en,
        fr,
        position,
        system: StarSystem {
            // (Its number is given where the systems are listed.)
            index: 0,
            name: en.to_string(),
            galactic_position: crate::milkyway::game_to_galactocentric(position),
            star,
            planets: Vec::new(),
            companions,
            cloud,
            source,
        },
    }
}

fn known() -> Vec<Exotic> {
    const BLUE: [f32; 3] = [0.35, 0.55, 1.0];
    const RED: [f32; 3] = [1.0, 0.32, 0.2];
    const GREEN: [f32; 3] = [0.3, 0.9, 0.75];
    let real = |en, fr, place, star, companions, cloud| {
        at(en, fr, place, star, companions, cloud, Source::Real)
    };
    vec![
        real(
            "Sagittarius A*",
            "Sagittarius A*",
            (266.4168, -29.0078, 26_670.0),
            hole(4.297e6, true),
            vec![],
            None,
        ),
        real(
            "Cygnus X-1",
            "Cygnus X-1",
            (299.5903, 35.2016, 7_240.0),
            hole(21.2, true),
            vec![companion(
                "HDE 226868",
                shining(40.6, 22.3, 31_000.0),
                21.2,
                5.599_8,
                0.019,
            )],
            None,
        ),
        real(
            "Gaia BH1",
            "Gaia BH1",
            (262.1712, -0.5811, 1_560.0),
            hole(9.62, false),
            vec![companion(
                "Gaia BH1 B",
                shining(0.93, 0.99, 5_850.0),
                9.62,
                185.6,
                0.451,
            )],
            None,
        ),
        real(
            "Gaia BH3",
            "Gaia BH3",
            (294.8279, 14.9309, 1_926.0),
            hole(32.7, false),
            vec![companion(
                "Gaia BH3 B",
                shining(0.76, 4.94, 5_212.0),
                32.7,
                4_253.0,
                0.729,
            )],
            None,
        ),
        real(
            "V404 Cygni",
            "V404 Cygni",
            (306.0159, 33.8673, 7_800.0),
            hole(9.0, true),
            vec![companion(
                "V404 Cygni B",
                shining(0.7, 6.0, 4_800.0),
                9.0,
                6.471,
                0.0,
            )],
            None,
        ),
        real(
            "Crab Pulsar",
            "Pulsar du Crabe",
            (83.6331, 22.0145, 6_500.0),
            neutron(1.4, 0.0334),
            vec![],
            cloud(CloudKind::Pulsar, 5.5, BLUE),
        ),
        real(
            "Vela Pulsar",
            "Pulsar de Vela",
            (128.8359, -45.1764, 936.0),
            neutron(1.4, 0.0893),
            vec![],
            cloud(CloudKind::Remnant, 48.0, GREEN),
        ),
        real(
            "Geminga",
            "Geminga",
            (98.4756, 17.7703, 815.0),
            neutron(1.4, 0.2371),
            vec![],
            None,
        ),
        real(
            "PSR B1919+21, the first pulsar",
            "PSR B1919+21, le premier pulsar",
            (290.4367, 21.8840, 1_000.0),
            neutron(1.4, 1.3373),
            vec![],
            None,
        ),
        real(
            "RX J1856.5−3754",
            "RX J1856.5−3754",
            (284.1463, -37.9086, 400.0),
            neutron(1.4, 7.055),
            vec![],
            None,
        ),
        real(
            "PSR J0737−3039, the double pulsar",
            "PSR J0737−3039, le pulsar double",
            (114.4636, -30.6613, 2_400.0),
            neutron(1.338, 0.0227),
            vec![companion(
                "PSR J0737−3039 B",
                neutron(1.249, 2.7735),
                1.338,
                0.102_25,
                0.088,
            )],
            None,
        ),
        real(
            "PSR B1913+16, Hulse and Taylor's",
            "PSR B1913+16, de Hulse et Taylor",
            (288.8667, 16.1076, 21_000.0),
            neutron(1.438, 0.0590),
            vec![companion(
                "PSR B1913+16 B",
                neutron(1.39, UNKNOWN_TURN),
                1.438,
                0.322_997,
                0.617,
            )],
            None,
        ),
        real(
            "SGR 1806−20, a magnetar",
            "SGR 1806−20, un magnétar",
            (272.1640, -20.4110, 28_000.0),
            neutron(1.4, 7.547),
            vec![],
            None,
        ),
        real(
            "Cassiopeia A",
            "Cassiopée A",
            (350.8665, 58.8117, 11_100.0),
            // (Quiet: no beam of it has ever been seen.)
            neutron(1.4, UNKNOWN_TURN),
            vec![],
            cloud(CloudKind::Remnant, 8.5, RED),
        ),
        real(
            "Ring Nebula",
            "Nébuleuse de la Lyre",
            (283.3963, 33.0291, 2_570.0),
            white_dwarf(0.61, 100_000.0),
            vec![],
            cloud(CloudKind::Planetary, 1.3, GREEN),
        ),
        real(
            "Helix Nebula",
            "Nébuleuse de l'Hélice",
            (337.4108, -20.8372, 655.0),
            white_dwarf(0.65, 104_000.0),
            vec![],
            cloud(CloudKind::Planetary, 1.45, RED),
        ),
        real(
            "Van Maanen's Star",
            "Étoile de Van Maanen",
            (12.2915, 5.3886, 14.07),
            white_dwarf(0.67, 6_220.0),
            vec![],
            None,
        ),
    ]
}

/// The ones made up: a supernova under way, black holes and pulsars nobody has seen from the Earth.
fn made() -> Vec<Exotic> {
    let mut all = vec![at(
        "Supernova 2144A",
        "Supernova 2144A",
        (201.0, -58.0, 3_100.0),
        Star {
            radius: 4.0e4 * 1_000.0,
            mass: 1.6 * SOLAR_MASS,
            color: [0.8, 0.9, 1.0],
            // Eleven days before the universe's clock began.
            kind: StarKind::Supernova { since: -950_000.0 },
        },
        vec![],
        None,
        Source::Made,
    )];
    let mut seed = 0x51AB_u64;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    for k in 0..22 {
        // Along the plane of the Milky Way, more of them farther off.
        let ra = next() * 360.0;
        let far = 350.0 + 4_600.0 * next().sqrt();
        let aside = (next() - 0.5) * 30.0;
        // (The plane, near enough: its poles at a right ascension of 192.86 and a declination of 27.13.)
        let dec = (-(ra - 192.86).to_radians().cos() / 27.13f64.to_radians().tan())
            .atan()
            .to_degrees()
            + aside;
        let place = (ra, dec.clamp(-89.0, 89.0), far);
        let number = format!("{:04}{:+03}", (ra / 15.0 * 100.0) as u32, dec as i32);
        let name = |kind: &str| -> &'static str {
            Box::leak(format!("{kind} J{number}").into_boxed_str())
        };
        let put =
            |name, star, companions| at(name, name, place, star, companions, None, Source::Made);
        all.push(match k {
            // One black hole alone, one with a star it feeds on.
            0 => put(name("BH"), hole(7.0 + next() * 9.0, false), vec![]),
            1 => {
                let mass = 6.0 + next() * 8.0;
                let star = shining(0.8, 0.9, 5_000.0);
                let name = name("BH");
                put(
                    name,
                    hole(mass, true),
                    vec![companion(&format!("{name} B"), star, mass, 0.9, 0.0)],
                )
            }
            // Two pulsars in twenty in a pair: with a white dwarf, with another pulsar.
            2 => {
                let name = name("PSR");
                let other = white_dwarf(0.3, 9_000.0);
                put(
                    name,
                    neutron(1.5, 0.0042),
                    vec![companion(&format!("{name} B"), other, 1.5, 1.7, 0.0)],
                )
            }
            3 => {
                let name = name("PSR");
                let other = neutron(1.3, 1.9);
                put(
                    name,
                    neutron(1.4, 0.031),
                    vec![companion(&format!("{name} B"), other, 1.4, 0.21, 0.15)],
                )
            }
            _ => {
                // Most turn in half a second, from a tenth to a few seconds.
                let period = 0.08 * 40f64.powf(next());
                put(name("PSR"), neutron(1.25 + next() * 0.4, period), vec![])
            }
        });
    }
    all
}

/// What the real companions of a few near stars are, by the proper name of the star.
pub fn known_companions(name: &str) -> Vec<Companion> {
    match name {
        "Sirius" => vec![companion(
            "Sirius B",
            white_dwarf(1.018, 25_000.0),
            2.06,
            18_295.0,
            0.591,
        )],
        "Procyon" => vec![companion(
            "Procyon B",
            white_dwarf(0.592, 7_740.0),
            1.48,
            14_910.0,
            0.398,
        )],
        _ => Vec::new(),
    }
}

/// A companion made up for a star nobody knows one of, as often as stars of its mass have some
/// (`draw`, `draws`: numbers from 0 to 1 of its own); beyond `clear` (metres), where its planets
/// are left in peace.
pub fn made_companion(name: &str, star: &Star, clear: f64, draws: [f64; 6]) -> Option<Companion> {
    let suns = star.mass / SOLAR_MASS;
    let often = match suns {
        m if m < 0.5 => 0.26,
        m if m < 1.4 => 0.44,
        m if m < 3.0 => 0.55,
        _ => 0.75,
    };
    if draws[0] >= often {
        return None;
    }
    // What the bigger of the two has become, now and then: a white dwarf, seldom a neutron star,
    // hardly ever a black hole.
    let other = match draws[1] {
        d if d < 0.000_4 => hole(8.0, false),
        d if d < 0.003 => neutron(1.4, 0.6),
        d if d < 0.09 => white_dwarf(0.6, 9_000.0 + draws[2] * 9_000.0),
        _ => {
            let mass = (suns * (0.15 + draws[2] * 0.8)).max(0.08);
            // Along the main sequence.
            let kelvin = (5_772.0 * mass.powf(0.55)).clamp(2_600.0, 35_000.0);
            shining(mass, mass.powf(0.85), kelvin)
        }
    };
    let far = (clear * 5.0).max(star.radius * 60.0).max(2.0 * AU);
    let a = far * 30f64.powf(draws[3]);
    let eccentricity = draws[4] * 0.45;
    Some(Companion {
        name: format!("{name} B"),
        star: other,
        made: true,
        orbit: Orbit {
            a: a / (1.0 - eccentricity),
            eccentricity,
            inclination: (draws[5] - 0.5) * 1.2,
            node: draws[2] * TAU,
            periapsis: draws[3] * TAU,
            anomaly: draws[4] * TAU,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exotic_ones_are_as_they_should_be() {
        for (id, b) in crate::nav::beacons().iter().enumerate() {
            if b.system >= crate::nav::first_exotic() {
                println!("{id} {}", b.en);
            }
        }
        let all = exotics();
        let find = |en: &str| &all.iter().find(|e| e.en.starts_with(en)).unwrap().system;
        // The horizon of the galaxy's middle: about a dozen million kilometres.
        let middle = find("Sagittarius").star.radius;
        assert!((1.2e10..1.3e10).contains(&middle), "{middle}");
        // The double pulsar's orbit: nearly nine hundred thousand kilometres.
        let pair = &find("PSR J0737").companions[0];
        assert!((8.0e8..9.5e8).contains(&pair.orbit.a), "{}", pair.orbit.a);
        assert!(matches!(pair.star.kind, StarKind::Pulsar { .. }));
        // Every companion stays clear of its star.
        for e in all {
            for c in &e.system.companions {
                let near = c.orbit.a * (1.0 - c.orbit.eccentricity);
                assert!(
                    near > (e.system.star.radius + c.star.radius) * 1.3,
                    "{}",
                    e.en
                );
            }
        }
        let names: std::collections::HashSet<_> = all.iter().map(|e| e.en).collect();
        assert_eq!(names.len(), all.len());
        let made = |f: fn(&StarKind) -> bool| {
            (all.iter())
                .filter(|e| e.system.source == Source::Made && f(&e.system.star.kind))
                .count()
        };
        assert_eq!(made(|k| matches!(k, StarKind::Supernova { .. })), 1);
        assert!(
            made(|k| matches!(k, StarKind::Pulsar { .. }))
                > 5 * made(|k| matches!(k, StarKind::BlackHole { .. }))
        );
    }
}
