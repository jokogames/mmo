//! The moons: every one known round the planets, Pluto and the other dwarf worlds (`stars/moons.tsv`,
//! from NASA/JPL's tables), and, round the planets of other stars, where none has been seen yet,
//! moons made up the way they are thought to form: families of big ones in the equator of giants,
//! captured crumbs far out and often backwards, now and then a big one born of an impact; none
//! where the star would tear them away.

use crate::nav::{self, SOL};
use crate::orbit::V3;
use crate::{Planet, PlanetKind, StarSystem};
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// A moon, on its ellipse round its planet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moon {
    pub en: &'static str,
    pub fr: &'static str,
    /// Its planet's index in its system.
    pub planet: usize,
    /// Metres.
    pub radius: f64,
    /// Half its orbit's length, metres.
    pub distance: f64,
    pub eccentricity: f64,
    /// Radians, on the ecliptic or, `equator`, on its planet's. Past a right angle it goes round
    /// backwards.
    inclination: f64,
    node: f64,
    periapsis: f64,
    /// Its mean anomaly at the universe's time zero.
    mean: f64,
    equator: bool,
    /// Days.
    pub period: f64,
    pub color: [f32; 3],
    /// Seen for real, not made up.
    pub known: bool,
    /// Its size measured, not guessed.
    pub measured: bool,
}

impl Moon {
    /// Whether it is round, a world of its own; the others are lumps of rock and ice.
    pub fn round(&self) -> bool {
        self.radius >= 190_000.0
    }

    /// Where it is from its planet, at `t`; `tilt` is that of its planet's equator.
    pub fn offset(&self, t: f64, tilt: f64) -> V3 {
        let e = self.eccentricity;
        let mean = (self.mean + TAU * (t / (self.period * 86_400.0)).fract()).rem_euclid(TAU);
        let mut ea = if e < 0.6 { mean } else { std::f64::consts::PI };
        for _ in 0..12 {
            let step = (ea - e * ea.sin() - mean) / (1.0 - e * ea.cos());
            ea -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        // In its plane, then turned on it, tilted, and turned about the north.
        let x = self.distance * (ea.cos() - e);
        let y = self.distance * (1.0 - e * e).sqrt() * ea.sin();
        let (s, c) = self.periapsis.sin_cos();
        let (x, y) = (x * c - y * s, x * s + y * c);
        let (si, ci) = self.inclination.sin_cos();
        let (y, up) = (y * ci, y * si);
        let (s, c) = self.node.sin_cos();
        let (x, y) = (x * c - y * s, x * s + y * c);
        let at = [x, up, -y];
        if self.equator {
            nav::tilted(at, tilt)
        } else {
            at
        }
    }
}

/// The known moons of the solar system. Their order is kept: saves know them by their numbers.
pub fn of_sol() -> &'static [Moon] {
    static ALL: OnceLock<Vec<Moon>> = OnceLock::new();
    ALL.get_or_init(|| {
        include_str!("../stars/moons.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(read)
            .collect()
    })
}

fn read(line: &'static str) -> Option<Moon> {
    let f: Vec<&'static str> = line.trim_end().split('\t').collect();
    let num = |i: usize| f.get(i)?.trim_end_matches('?').parse::<f64>().ok();
    let (en, planet) = (*f.get(1)?, f.first()?.parse().ok()?);
    let period = num(10)?;
    let since = crate::sol::YEARS_FROM_J2000 * 365.25 / period;
    let radius = num(11)? * 1_000.0;
    Some(Moon {
        en,
        fr: Some(f[2]).filter(|n| !n.is_empty()).unwrap_or(en),
        planet,
        radius,
        distance: num(4)? * 1_000.0,
        eccentricity: num(5)?,
        inclination: num(8)?.to_radians(),
        node: num(9)?.to_radians(),
        periapsis: num(6)?.to_radians(),
        mean: (num(7)?.to_radians() + TAU * since.fract()).rem_euclid(TAU),
        equator: f[3] == "P",
        period,
        color: color(en, planet, radius),
        known: true,
        measured: !f[11].ends_with('?'),
    })
}

/// As they look; the small ones, dark as soot among the giants' outer moons, bright near Saturn's
/// rings.
fn color(name: &str, planet: usize, radius: f64) -> [f32; 3] {
    match name {
        "Moon" => [0.42, 0.41, 0.4],
        "Phobos" => [0.3, 0.27, 0.24],
        "Deimos" => [0.35, 0.31, 0.27],
        "Io" => [0.85, 0.75, 0.3],
        "Europa" => [0.8, 0.72, 0.6],
        "Ganymede" => [0.5, 0.46, 0.42],
        "Callisto" => [0.3, 0.27, 0.24],
        "Amalthea" | "Thebe" => [0.42, 0.2, 0.13],
        "Mimas" => [0.72, 0.71, 0.7],
        "Enceladus" => [0.95, 0.95, 0.97],
        "Tethys" => [0.85, 0.85, 0.84],
        "Dione" => [0.76, 0.75, 0.74],
        "Rhea" => [0.7, 0.68, 0.66],
        "Titan" => [0.85, 0.55, 0.2],
        "Hyperion" => [0.55, 0.45, 0.34],
        "Iapetus" => [0.5, 0.42, 0.34],
        "Phoebe" => [0.16, 0.15, 0.14],
        "Ariel" => [0.62, 0.6, 0.58],
        "Umbriel" => [0.3, 0.29, 0.29],
        "Miranda" => [0.6, 0.6, 0.62],
        "Titania" => [0.55, 0.52, 0.5],
        "Oberon" => [0.5, 0.46, 0.44],
        "Triton" => [0.75, 0.65, 0.62],
        "Proteus" => [0.2, 0.19, 0.18],
        "Charon" => [0.5, 0.45, 0.42],
        "Hi'iaka" | "Namaka" => [0.8, 0.82, 0.85],
        _ if planet == nav::SATURN && radius > 5_000.0 => [0.6, 0.58, 0.55],
        _ if planet == nav::SATURN => [0.24, 0.2, 0.17],
        _ => [0.21, 0.18, 0.16],
    }
}

/// The moons made up round the planets of a system: none where a planet's moons would be known,
/// or pulled away by the star.
pub fn made(system: &StarSystem) -> Vec<Moon> {
    let mut all = Vec::new();
    for (i, planet) in system.planets.iter().enumerate() {
        round(system, i, planet, &mut all);
    }
    all
}

/// No more round one planet, nor in one system.
const MOST: usize = 14;
pub const MOST_IN_A_SYSTEM: usize = 64;

fn round(system: &StarSystem, index: usize, planet: &Planet, all: &mut Vec<Moon>) {
    let seed = mix(planet.seed ^ 0x3007_5EED);
    let draw = |k: u64| unit(seed, k);
    let o = &planet.orbit;
    // As far as the star lets a moon go round (Hill's sphere): half of it for those going round
    // the way their planet does, more for the others.
    let hill = o.a * (1.0 - o.eccentricity) * (planet.mass / (3.0 * system.star.mass)).cbrt();
    let roche = planet.radius * 2.6;
    // Near its star a planet turns slowly, and its tides bring its moons down.
    if hill * 0.4 < roche * 1.6 || planet.day.abs() > 1.5e6 {
        return;
    }
    let from = all.len();
    let mut add = |distance: f64, radius: f64, e: f64, tip: f64, equator: bool, k: u64| {
        let count = all.len() - from;
        // (Nor one that its planet would pull apart when nearest.)
        let torn = distance * (1.0 - e) < planet.radius * 2.2;
        if torn || count >= MOST || all.len() >= MOST_IN_A_SYSTEM {
            return;
        }
        let draw = |n: u64| unit(seed ^ mix(k), n);
        let name = format!("{} {}", planet.name, roman(count + 1));
        let name: &'static str = Box::leak(name.into_boxed_str());
        let shade = draw(1) as f32;
        // Ice where it is cold, rock where it is not.
        let cold = matches!(planet.kind, PlanetKind::Ice | PlanetKind::GasGiant);
        let color = if radius < 150_000.0 {
            [0.2 + shade * 0.1, 0.17 + shade * 0.09, 0.15 + shade * 0.08]
        } else if cold && draw(2) < 0.6 {
            [0.6 + shade * 0.3, 0.58 + shade * 0.3, 0.58 + shade * 0.34]
        } else {
            [0.36 + shade * 0.3, 0.31 + shade * 0.22, 0.26 + shade * 0.14]
        };
        all.push(Moon {
            en: name,
            fr: name,
            planet: index,
            radius,
            distance,
            eccentricity: e,
            inclination: tip,
            node: draw(3) * TAU,
            periapsis: draw(4) * TAU,
            mean: draw(5) * TAU,
            equator,
            period: nav::kepler_period(planet.mass, distance) / 86_400.0,
            color,
            known: false,
            measured: true,
        });
    };
    let giant = planet.kind == PlanetKind::GasGiant;
    if giant {
        // Shepherds near the rings, then a family of big ones that share about a ten thousandth
        // of the planet's mass, each about as much further out than the last.
        let mut at = roche * (1.02 + draw(10) * 0.2);
        for k in 0..(draw(11) * 3.0) as u64 {
            add(
                at,
                6_000.0 + draw(20 + k) * 60_000.0,
                0.002,
                0.004,
                true,
                20 + k,
            );
            at *= 1.12 + draw(24 + k) * 0.2;
        }
        let big = 1 + (draw(12) * 4.9) as u64;
        let share = planet.mass * 1.0e-4 * (0.4 + draw(13)) / big as f64;
        at = at.max(planet.radius * (4.5 + draw(14) * 3.0));
        for k in 0..big {
            if at > hill * 0.2 {
                break;
            }
            let mass = share * (0.3 + 1.4 * draw(30 + k));
            let density = 1_600.0 + 1_500.0 * draw(40 + k);
            let radius = (mass / density * 0.75 / std::f64::consts::PI).cbrt();
            let radius = radius.clamp(120_000.0, 4.2e6).min(planet.radius * 0.2);
            add(
                at,
                radius,
                draw(50 + k) * 0.012,
                draw(60 + k) * 0.02,
                true,
                30 + k,
            );
            // (Near the resonances where they stop one another.)
            at *= [1.587, 1.31, 2.08, 1.77][(draw(70 + k) * 4.0) as usize % 4];
        }
        // Captured, far out; two in three backwards.
        for k in 0..2 + (draw(15) * 5.0) as u64 {
            let back = draw(80 + k) < 0.66;
            let (from, to) = if back { (0.28, 0.46) } else { (0.16, 0.32) };
            let at = hill * (from + (to - from) * draw(90 + k));
            let tip = 0.45 + draw(100 + k) * 0.5;
            let tip = if back {
                std::f64::consts::PI - tip
            } else {
                tip
            };
            let radius = 1_500.0 * (1.0 - 0.985 * draw(110 + k)).powf(-0.9);
            let radius = radius.min(90_000.0);
            add(at, radius, 0.1 + draw(120 + k) * 0.32, tip, false, 80 + k);
        }
    } else if draw(16) < 0.3 {
        // Born of a great impact, as ours, pushed out by the tides since.
        let radius = planet.radius * (0.12 + draw(17) * 0.24);
        let at = (planet.radius * (16.0 + draw(18) * 50.0)).min(hill * 0.36);
        if at > roche {
            add(at, radius, draw(19) * 0.06, draw(20) * 0.12, true, 200);
        }
    } else if draw(16) < 0.6 {
        // One or two crumbs, as Mars has.
        let mut at = planet.radius * (2.7 + draw(17) * 2.0);
        for k in 0..1 + (draw(18) * 2.0) as u64 {
            if at < hill * 0.35 {
                add(
                    at,
                    3_000.0 + draw(21 + k) * 14_000.0,
                    0.01,
                    0.03,
                    true,
                    210 + k,
                );
            }
            at *= 2.0 + draw(23 + k) * 1.2;
        }
    }
}

fn roman(mut n: usize) -> String {
    let mut out = String::new();
    for (value, sign) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= value {
            out.push_str(sign);
            n -= value;
        }
    }
    out
}

/// The moons of the systems listed ([`nav::systems`]), by the system's number; none is made up
/// round the rare things of the sky.
pub fn listed() -> &'static [Vec<Moon>] {
    static ALL: OnceLock<Vec<Vec<Moon>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let near = nav::first_exotic();
        nav::systems()
            .iter()
            .enumerate()
            .map(|(i, system)| match i {
                SOL => of_sol().to_vec(),
                i if i < near => made(system),
                _ => Vec::new(),
            })
            .collect()
    })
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
    use crate::orbit;

    #[test]
    fn every_known_moon_is_there_and_goes_round_as_kepler_says() {
        let sol = crate::sol::sol();
        let all = of_sol();
        assert_eq!(all.len(), 465);
        let of = |planet: usize| all.iter().filter(|m| m.planet == planet).count();
        assert_eq!([0, 1, 2, 3, 4, 5].map(of), [0, 0, 1, 2, 115, 292]);
        for m in all {
            let days = nav::kepler_period(sol.planets[m.planet].mass, m.distance) / 86_400.0;
            // (Pluto's go round Pluto and Charon together; mean elements are only means.)
            let off = if m.planet > nav::NEPTUNE { 0.2 } else { 0.06 };
            assert!((days / m.period - 1.0).abs() < off, "{}: {days}", m.en);
            let far = orbit::length(m.offset(4.0e7, 0.4)) / m.distance;
            assert!((far - 1.0).abs() <= m.eccentricity + 1e-9, "{}", m.en);
        }
        assert_eq!(all[0].fr, "Lune");
        assert_eq!(all[14].en, "Triton");
    }

    #[test]
    fn made_up_moons_keep_to_where_moons_can_be() {
        let mut count = 0;
        for (system, moons) in nav::systems().iter().zip(listed()).skip(1) {
            assert!(moons.len() <= MOST_IN_A_SYSTEM);
            for m in moons {
                let p = &system.planets[m.planet];
                assert!(!m.known);
                assert!(
                    m.distance * (1.0 - m.eccentricity) > p.radius * 2.0,
                    "{}",
                    m.en
                );
                assert!(m.radius < p.radius * 0.4, "{}", m.en);
                let hill = p.orbit.a * (p.mass / (3.0 * system.star.mass)).cbrt();
                assert!(m.distance < hill * 0.5, "{}", m.en);
                count += 1;
            }
            // Those bound to their star's face have none.
            if system.name == "TRAPPIST-1" {
                assert!(moons.is_empty());
            }
        }
        assert!((150..4_000).contains(&count), "{count}");
    }
}
