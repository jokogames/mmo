//! The stars one can go to, beyond the Sun and Proxima: real stars of the catalogue (named, within
//! 60 light years, or with known planets within 100), each made a system the same way for the
//! server, the game and the bots. Their known planets are the real ones (the NASA Exoplanet
//! Archive's orbits, sizes and masses); the others are generated from the star's id.
//!
//! They come after Sol and Proxima, in the order of their distance from the Sun: system
//! `FIRST + k` is `reachable()[k]`. Keep the rule as it is: saved places name systems and
//! beacons by number.

use crate::orbit::{AU, G, SOLAR_MASS, SOLAR_RADIUS};
use crate::stars::{self, CatalogStar};
use crate::{Orbit, Planet, PlanetKind, Star, StarSystem};
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// The first system number of the catalogue's.
pub const FIRST: usize = 2;
/// Named stars nearer than this, light years, can be gone to...
const NEAR: f64 = 60.0;
/// ...and those with known planets, nearer than this.
const WITH_PLANETS: f64 = 100.0;
/// No more than this: a system's number fits in a byte (`Frame::Open`).
const MOST: usize = 250;

/// A star one can go to, and its system.
pub struct Reached {
    pub id: u32,
    pub name: &'static str,
    /// Light years from the Sun, in the game's frame.
    pub position: [f64; 3],
    pub system: StarSystem,
}

/// Every star one can go to, nearest first.
pub fn reachable() -> &'static [Reached] {
    static ALL: OnceLock<Vec<Reached>> = OnceLock::new();
    ALL.get_or_init(build)
}

/// The system of a catalogue star, if one can go there.
pub fn system_of_star(id: u32) -> Option<usize> {
    match id {
        stars::SUN => Some(crate::nav::SOL),
        stars::PROXIMA_CENTAURI => Some(crate::nav::PROXIMA),
        _ => reachable()
            .iter()
            .position(|r| r.id == id)
            .map(|k| FIRST + k),
    }
}

fn build() -> Vec<Reached> {
    let Ok(catalog) = stars::Catalog::parse(stars::BRIGHT) else {
        return Vec::new();
    };
    let names: std::collections::HashMap<u32, &'static str> = stars::NAMES
        .lines()
        .filter_map(|l| {
            let (id, name) = l.split_once('\t')?;
            Some((id.parse().ok()?, name.trim()))
        })
        .collect();
    let mut known: std::collections::HashMap<u32, Vec<Known>> = Default::default();
    for line in stars::PLANETS.lines().filter(|l| !l.starts_with('#')) {
        if let Some((star, planet)) = Known::read(line) {
            known.entry(star).or_default().push(planet);
        }
    }
    let mut chosen: Vec<(f64, CatalogStar, &'static str)> = catalog
        .stars()
        .filter(|s| s.id != stars::SUN && s.id != stars::PROXIMA_CENTAURI)
        .filter_map(|s| {
            let name = *names.get(&s.id)?;
            let d = length(s.position_ly());
            let reach = if known.contains_key(&s.id) {
                WITH_PLANETS
            } else {
                NEAR
            };
            (d <= reach).then_some((d, s, name))
        })
        .collect();
    chosen.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    chosen.truncate(MOST);
    chosen
        .into_iter()
        .enumerate()
        .map(|(k, (_, star, name))| {
            let planets = known.remove(&star.id).unwrap_or_default();
            Reached {
                id: star.id,
                name,
                position: star.position_ly(),
                system: system(FIRST + k, &star, name, planets),
            }
        })
        .collect()
}

/// A planet the archive knows, as it gives it (some of it may be missing).
#[derive(Clone)]
struct Known {
    name: String,
    a_au: Option<f64>,
    eccentricity: Option<f64>,
    inclination_deg: Option<f64>,
    period_days: Option<f64>,
    radius_earths: Option<f64>,
    mass_earths: Option<f64>,
    temperature: Option<f64>,
}

impl Known {
    fn read(line: &str) -> Option<(u32, Known)> {
        let f: Vec<&str> = line.split('\t').collect();
        let num = |i: usize| f.get(i).and_then(|v| v.trim().parse::<f64>().ok());
        Some((
            f.first()?.parse().ok()?,
            Known {
                name: f.get(1)?.trim().to_string(),
                a_au: num(2),
                eccentricity: num(3),
                inclination_deg: num(4),
                period_days: num(5),
                radius_earths: num(6),
                mass_earths: num(7),
                temperature: num(8),
            },
        ))
    }
}

const EARTH_MASS: f64 = 5.972e24;
const EARTH_RADIUS: f64 = 6.371e6;

/// What a star is, from how bright it is and its colour: its temperature from B−V (Ballesteros),
/// its radius from its light and temperature, its mass from its light (on the main sequence).
pub fn star_of(star: &CatalogStar) -> (Star, f64) {
    let light = 10f64.powf(0.4 * (stars::SUN_ABSOLUTE_MAGNITUDE - star.absolute_magnitude()));
    let bv = star.color_index().unwrap_or(0.65);
    let kelvin = 4600.0 * (1.0 / (0.92 * bv + 1.7) + 1.0 / (0.92 * bv + 0.62));
    let radius = light.sqrt() * (5772.0 / kelvin).powi(2);
    let mass = light.powf(1.0 / 3.5).clamp(0.08, 30.0);
    (
        Star {
            radius: radius.clamp(0.008, 900.0) * SOLAR_RADIUS,
            mass: mass * SOLAR_MASS,
            color: star.color(),
        },
        light,
    )
}

fn system(index: usize, at: &CatalogStar, name: &str, known: Vec<Known>) -> StarSystem {
    let (star, light) = star_of(at);
    let mu = G * star.mass;
    let mut planets: Vec<Planet> = known
        .iter()
        .enumerate()
        .filter_map(|(i, k)| real_planet(k, at.id, i, mu, light))
        .collect();
    if planets.is_empty() {
        planets = made_planets(at.id, name, &star, light);
    }
    // Inside out, and never inside the star.
    planets
        .retain(|p| p.orbit.a * (1.0 - p.orbit.eccentricity) > star.radius * 6.0 + p.radius * 5.0);
    planets.sort_by(|a, b| a.orbit.a.total_cmp(&b.orbit.a));
    let p = at.position_ly();
    StarSystem {
        index: index as u64,
        name: name.to_string(),
        galactic_position: crate::milkyway::game_to_galactocentric(p),
        star,
        planets,
    }
}

fn real_planet(k: &Known, star: u32, i: usize, mu: f64, light: f64) -> Option<Planet> {
    let a = match (k.a_au, k.period_days) {
        (Some(a), _) if a > 0.0 => a * AU,
        (_, Some(days)) if days > 0.0 => (mu * (days * 86_400.0 / TAU).powi(2)).cbrt(),
        _ => return None,
    };
    let (radius, mass) = match (k.radius_earths, k.mass_earths) {
        (Some(r), Some(m)) => (r, m),
        (Some(r), None) => (r, mass_from_radius(r)),
        (None, Some(m)) => (radius_from_mass(m), m),
        (None, None) => return None,
    };
    let temperature = k
        .temperature
        .unwrap_or_else(|| 278.0 * light.powf(0.25) / (a / AU).sqrt());
    let seed = mix(u64::from(star) << 8 | i as u64);
    Some(planet(
        k.name.clone(),
        radius,
        mass,
        temperature,
        Orbit {
            a,
            eccentricity: k.eccentricity.unwrap_or(0.0).clamp(0.0, 0.95),
            inclination: k
                .inclination_deg
                .map_or(0.0, |d| (d - 90.0).to_radians() * 0.1),
            node: unit(seed, 1) * TAU,
            periapsis: unit(seed, 2) * TAU,
            anomaly: unit(seed, 3) * TAU,
        },
        mu,
        seed,
    ))
}

/// Planets for a star the archive knows none round: from none to seven, from its id.
fn made_planets(id: u32, name: &str, star: &Star, light: f64) -> Vec<Planet> {
    let seed = mix(u64::from(id));
    let count = (unit(seed, 0) * 8.0) as usize;
    let mu = G * star.mass;
    let mut a = (star.radius * 20.0).max(0.04 * AU * (0.5 + unit(seed, 1)));
    (0..count)
        .map(|i| {
            let s = mix(seed ^ ((i as u64 + 1) * 0x9E37));
            let temperature = 278.0 * light.powf(0.25) / (a / AU).sqrt();
            let giant = temperature < 200.0 && unit(s, 4) < 0.6;
            let radius = if giant {
                3.5 + unit(s, 5) * 9.0
            } else {
                0.4 + unit(s, 5) * 1.6
            };
            let mass = mass_from_radius(radius);
            let letter = char::from(b'b' + i as u8);
            let p = planet(
                format!("{name} {letter}"),
                radius,
                mass,
                temperature,
                Orbit {
                    a,
                    eccentricity: unit(s, 6) * 0.12,
                    inclination: (unit(s, 7) - 0.5) * 0.06,
                    node: unit(s, 8) * TAU,
                    periapsis: unit(s, 9) * TAU,
                    anomaly: unit(s, 10) * TAU,
                },
                mu,
                s,
            );
            a *= 1.5 + unit(s, 11) * 0.9;
            p
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn planet(
    name: String,
    radius_earths: f64,
    mass_earths: f64,
    temperature: f64,
    orbit: Orbit,
    mu: f64,
    seed: u64,
) -> Planet {
    let kind = if radius_earths > 2.5 || mass_earths > 12.0 {
        PlanetKind::GasGiant
    } else if temperature > 600.0 {
        PlanetKind::Molten
    } else if (240.0..330.0).contains(&temperature) {
        PlanetKind::Viable
    } else if temperature < 170.0 {
        PlanetKind::Ice
    } else {
        PlanetKind::Rocky
    };
    let year = TAU * (orbit.a.powi(3) / mu).sqrt();
    // Near its star, it keeps a face to it.
    let day = if orbit.a < 0.1 * AU {
        year
    } else {
        3_600.0 * (8.0 + unit(seed, 12) * 40.0)
    };
    let shade = unit(seed, 13) as f32;
    let color = match kind {
        PlanetKind::Molten => [0.55 + shade * 0.2, 0.22, 0.1],
        PlanetKind::Rocky => [0.42 + shade * 0.2, 0.36 + shade * 0.1, 0.3],
        PlanetKind::Viable => [0.2, 0.36 + shade * 0.1, 0.5],
        PlanetKind::Ice => [0.75, 0.82, 0.88 + shade * 0.1],
        PlanetKind::GasGiant => [0.6 + shade * 0.3, 0.5 + shade * 0.15, 0.38 + shade * 0.4],
    };
    Planet {
        name,
        kind,
        radius: radius_earths.clamp(0.1, 25.0) * EARTH_RADIUS,
        mass: mass_earths.clamp(0.005, 30_000.0) * EARTH_MASS,
        orbit,
        day,
        color,
        has_ring: kind == PlanetKind::GasGiant && unit(seed, 14) < 0.3,
        seed,
    }
}

/// Of rocky worlds and below (Chen & Kipping, roughly), then of gas giants.
fn mass_from_radius(r: f64) -> f64 {
    if r < 1.6 {
        r.powf(3.7)
    } else {
        2.7 * r.powf(1.3) * (r / 4.0).max(1.0)
    }
}

fn radius_from_mass(m: f64) -> f64 {
    if m < 2.0 {
        m.powf(0.27)
    } else if m < 130.0 {
        0.8 * m.powf(0.59)
    } else {
        11.5
    }
}

fn length(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A number in [0, 1) for a seed and a slot.
fn unit(seed: u64, slot: u64) -> f64 {
    (mix(seed ^ slot.wrapping_mul(0xA24B_AED4_963E_E407)) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_near_stars_are_systems_with_their_real_planets() {
        let all = reachable();
        assert!((100..=MOST).contains(&all.len()), "{}", all.len());
        let barnard = all.iter().find(|r| r.name == "Barnard's Star").unwrap();
        assert!(
            barnard
                .system
                .planets
                .iter()
                .any(|p| p.name.contains("Barnard"))
        );
        let trappist = all.iter().find(|r| r.name == "TRAPPIST-1").unwrap();
        assert_eq!(trappist.system.planets.len(), 7);
        assert!(
            trappist
                .system
                .planets
                .iter()
                .any(|p| p.kind == PlanetKind::Viable)
        );
        let sirius = all.iter().find(|r| r.name == "Sirius").unwrap();
        let radius = sirius.system.star.radius / SOLAR_RADIUS;
        assert!((1.2..2.5).contains(&radius), "{radius}");
        // Nearest first, and the same every time.
        assert!(
            all.windows(2)
                .all(|w| length(w[0].position) <= length(w[1].position))
        );
        assert_eq!(
            system_of_star(barnard.id),
            Some(FIRST + all.iter().position(|r| r.id == barnard.id).unwrap())
        );
    }

    #[test]
    fn every_planet_orbits_outside_its_star() {
        for r in reachable() {
            for p in &r.system.planets {
                assert!(p.orbit.a > r.system.star.radius * 6.0, "{}", p.name);
                assert!(p.radius > 0.0 && p.mass > 0.0);
            }
        }
    }
}
