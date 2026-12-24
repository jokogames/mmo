//! Navigation, in the vein of EVE Online's: the places a ship can warp to (beacons), the solar
//! system's moons, rings and belts drawn simply, the great portal turning around Jupiter and its
//! twin at Proxima Centauri, and the Proxima system itself.
//!
//! Every ship's place is measured in a [`Frame`]: the station's own (everything aboard and around
//! it, as before), or a beacon's. A beacon's frame stands at the beacon and turns with it, its -z
//! toward what it is the beacon of (a planet, a moon, the star, the portal's planet), its +y as
//! near the ecliptic's north as that allows; single precision is enough in it, as ships stay
//! within [`crate::MAX_SHIP_DISTANCE`] of its origin. Between frames ships warp ("ultra-boost"),
//! along a path every machine computes alike from the universe clock, and pass the portals.
//!
//! Sizes and distances are the real ones; the moons go round on their ellipses
//! ([`crate::moons`]), and the belts as clouds of points.

use crate::moons::{self, Moon};
use crate::orbit::{self, AU, G, SOLAR_MASS, SOLAR_RADIUS, V3};
use crate::rules;
use crate::sights::{Round, SIGHTS};
use crate::terrain::{Terrain, face_direction};
use crate::{Orbit, Planet, PlanetKind, Quat, ShipPlace, Source, Star, StarKind, StarSystem};
use serde::{Deserialize, Serialize};

/// Where a ship's place is measured from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Frame {
    /// Everlasting Encounter's own frame: metres from its origin, its deck at y = 0.
    #[default]
    Station,
    /// A beacon's frame (by its index in [`beacons`]).
    Beacon(u32),
    /// Open space, where an ultra-boost was stopped: a point `at` metres from the star of a
    /// system, or from the planet (by index) it goes along with; not turned.
    Open {
        system: u32,
        planet: Option<u8>,
        at: [i64; 3],
    },
    /// The ground of a planet or a moon (by its beacon), around a column of its finest blocks:
    /// its origin on the column's top, its +y straight up, its -z toward the north; it turns
    /// with the ground.
    Ground { body: u32, face: u8, cell: [u32; 2] },
}

/// A planet or a moon of a system, by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Body {
    Planet(usize),
    Moon(usize),
}

impl Anchor {
    /// The body a beacon stands by, if it is one.
    pub fn body(&self) -> Option<Body> {
        match *self {
            Anchor::Planet(i) => Some(Body::Planet(i)),
            Anchor::Moon(i) => Some(Body::Moon(i)),
            _ => None,
        }
    }
}

/// Stopped within this of a planet, a ship goes along with it, metres.
const ALONG: f64 = 5.0e9;

/// Stopped within this of where a warp leaves or arrives, a ship is in that frame, metres.
const STOP_NEAR: f64 = 80_000.0;

/// The star systems there are, by index.
pub const SOL: usize = 0;
pub const PROXIMA: usize = 1;

/// The Sol planets by index (see [`crate::sol`]).
pub const EARTH: usize = 2;
pub const MARS: usize = 3;
pub const JUPITER: usize = 4;
pub const SATURN: usize = 5;
pub const URANUS: usize = 6;
pub const NEPTUNE: usize = 7;

/// A light year, metres.
pub const LIGHT_YEAR: f64 = 9.460_730_472_580_8e15;

/// What a beacon stands by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Anchor {
    /// Everlasting Encounter, off its spaceport's mouth (the station's own frame).
    Station,
    /// The system's star, far enough off not to burn.
    Star,
    /// Another star of the system, going round the first.
    Companion(usize),
    /// A planet of the system, on its day side.
    Planet(usize),
    /// A moon (by its index in [`Nav::moons`]).
    Moon(usize),
    /// Somewhere in a belt of asteroids, among its rocks.
    Belt(Belt),
    /// A portal (by its index in [`PORTALS`]), in front of its ring.
    Portal(usize),
    /// Special's platform ([`crate::platform`]), on its orbit round a planet of the system.
    Platform(usize),
    /// A sight (by its index in [`SIGHTS`]), going along with the station, a world or a star.
    Sight(usize),
    /// The party city ([`crate::town`]), over it: ships land beside it.
    Town,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Belt {
    Main,
    /// Jupiter's Trojans, sixty degrees ahead of it (its L4 point).
    Trojans,
    Kuiper,
}

/// A place to warp to.
#[derive(Debug, Clone, PartialEq)]
pub struct Beacon {
    pub en: &'static str,
    pub fr: &'static str,
    pub system: usize,
    pub anchor: Anchor,
}

impl Beacon {
    pub fn name(&self, french: bool) -> &'static str {
        if french { self.fr } else { self.en }
    }

    /// The frame a ship arriving there is in.
    pub fn frame(&self, id: u32) -> Frame {
        match self.anchor {
            Anchor::Station => Frame::Station,
            _ => Frame::Beacon(id),
        }
    }
}

/// How a planet's equator (its rings, its moons' orbits) is tilted on the ecliptic, radians.
pub fn tilt(system: usize, planet: usize) -> f64 {
    if system != SOL {
        return 0.0;
    }
    match planet {
        EARTH => 5.1f64.to_radians(),
        MARS => 25.2f64.to_radians(),
        JUPITER => 3.1f64.to_radians(),
        SATURN => 26.7f64.to_radians(),
        URANUS => 97.8f64.to_radians(),
        NEPTUNE => 28.3f64.to_radians(),
        // (Pluto.)
        8 => 119.6f64.to_radians(),
        _ => 0.0,
    }
}

/// A planet's rings, drawn simply: from and to (in planet radii), colour and how opaque.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub inner: f32,
    pub outer: f32,
    pub color: [f32; 3],
    pub alpha: f32,
}

pub fn ring(system: usize, planet: usize) -> Option<Ring> {
    if system != SOL {
        return None;
    }
    let ring = |inner, outer, color, alpha| {
        Some(Ring {
            inner,
            outer,
            color,
            alpha,
        })
    };
    match planet {
        JUPITER => ring(1.4, 1.8, [0.6, 0.5, 0.4], 0.07),
        SATURN => ring(1.15, 2.35, [0.85, 0.78, 0.64], 0.7),
        URANUS => ring(1.64, 2.0, [0.45, 0.48, 0.5], 0.12),
        NEPTUNE => ring(1.7, 2.54, [0.5, 0.5, 0.55], 0.06),
        _ => None,
    }
}

/// A belt of asteroids, drawn simply: a cloud of points between two radii around the star (or
/// around Jupiter's L4 and L5 points), so thick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeltShape {
    pub belt: Belt,
    pub en: &'static str,
    pub fr: &'static str,
    /// From and to, AU from the star.
    pub inner: f64,
    pub outer: f64,
    /// How far above and below the ecliptic, as a share of the distance.
    pub thickness: f64,
    pub points: usize,
    pub color: [f32; 3],
}

pub const BELTS: [BeltShape; 3] = [
    BeltShape {
        belt: Belt::Main,
        en: "Main belt",
        fr: "Ceinture principale",
        inner: 2.1,
        outer: 3.3,
        thickness: 0.08,
        points: 24_000,
        color: [0.55, 0.5, 0.45],
    },
    BeltShape {
        belt: Belt::Trojans,
        en: "Jupiter's Trojans",
        fr: "Troyens de Jupiter",
        inner: 4.9,
        outer: 5.5,
        thickness: 0.12,
        points: 8_000,
        color: [0.5, 0.42, 0.36],
    },
    BeltShape {
        belt: Belt::Kuiper,
        en: "Kuiper belt",
        fr: "Ceinture de Kuiper",
        inner: 30.0,
        outer: 50.0,
        thickness: 0.1,
        points: 24_000,
        color: [0.5, 0.55, 0.65],
    },
];

/// A portal: a ring tens of kilometres wide, on an orbit around a planet, turning on itself.
/// Through it, a ship comes out of its twin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Portal {
    pub system: usize,
    pub planet: usize,
    /// Its orbit's radius around the planet, metres.
    pub orbit: f64,
    /// The portal it leads to.
    pub twin: usize,
}

pub const PORTALS: [Portal; 2] = [
    // Around Jupiter, between Amalthea and Io.
    Portal {
        system: SOL,
        planet: JUPITER,
        orbit: 2.6e8,
        twin: 1,
    },
    // Around Proxima b, well within its sphere of influence.
    Portal {
        system: PROXIMA,
        planet: 1,
        orbit: 6.0e7,
        twin: 0,
    },
];

/// A portal's ring: its radius to the middle of its tube, and the tube's, metres.
pub const PORTAL_RADIUS: f32 = 20_000.0;
pub const PORTAL_TUBE: f32 = 1_400.0;
/// How fast it turns on itself, radians a second.
pub const PORTAL_SPIN: f32 = 0.05;
/// How far from a portal's centre ships warping to it come out of the warp: at one of its relay
/// points, plain places in space (nothing is built there), from which they fly into the ring.
pub const PORTAL_RELAY: f32 = 43_000.0;
/// The relay points on either side of a portal: rings of so many, so many degrees off its axis.
const RELAY_RINGS: [(usize, f32); 2] = [(6, 22.0), (12, 50.0)];
/// Within this of a portal's centre the portal draws ships on: they may fly at its speed.
pub const PORTAL_ZONE: f32 = 90_000.0;
pub const PORTAL_SPEED: f32 = 3_000.0;
/// Where a ship comes out of a portal, past the ring of its twin.
pub const PORTAL_EXIT: f32 = 6_000.0;

/// Whether a ship there (in a portal's frame) is in the ring, to pass it.
pub fn in_portal(local: [f32; 3]) -> bool {
    let [x, y, z] = local;
    z.abs() < 2_000.0 && (x * x + y * y).sqrt() < PORTAL_RADIUS - PORTAL_TUBE * 1.5
}

/// The relays round a portal, in its frame, on both sides of its ring: a ship coming from anywhere
/// has one on its own side, and from there flies into the ring.
pub fn relays() -> Vec<[f32; 3]> {
    let mut all = Vec::new();
    for side in [1.0f32, -1.0] {
        for (ring, (count, off)) in RELAY_RINGS.into_iter().enumerate() {
            let (out, along) = off.to_radians().sin_cos();
            for k in 0..count {
                let a = (k as f32 + 0.5 * ring as f32) / count as f32 * std::f32::consts::TAU;
                all.push([
                    PORTAL_RELAY * out * a.cos(),
                    PORTAL_RELAY * out * a.sin(),
                    PORTAL_RELAY * along * side,
                ]);
            }
        }
    }
    all
}

/// The relay of a portal a ship coming from that way (in the portal's frame) arrives at.
fn relay_toward(way: V3) -> [f32; 3] {
    let way = normalize(way, [0.0, 0.0, 1.0]);
    let facing = |r: &[f32; 3]| orbit::dot(r.map(f64::from), way);
    relays()
        .into_iter()
        .max_by(|a, b| facing(a).total_cmp(&facing(b)))
        .unwrap_or([0.0, 0.0, PORTAL_RELAY])
}

/// Whether the way from a place of a portal's frame meets its ring, or goes through it: straight on
/// along `way` (a unit vector), or only as far as the ring's middle. `margin`: how far off the
/// ring's blocks it must pass, metres.
fn meets_ring(from: V3, way: V3, through: bool, margin: f64) -> bool {
    let (ring, tube) = (f64::from(PORTAL_RADIUS), f64::from(PORTAL_TUBE));
    let mut last = from[2];
    for k in 0..=200 {
        let p = orbit::add(from, orbit::scale(way, k as f64 * 500.0));
        let flat = p[0].hypot(p[1]);
        if (flat - ring).hypot(p[2]) < tube * 2.2 + margin {
            return true;
        }
        if through && last * p[2] <= 0.0 && k > 0 && flat < ring + tube * 3.2 + margin {
            return true;
        }
        if !through && flat < ring * 0.5 {
            return false;
        }
        last = p[2];
    }
    false
}

/// On the way into a portal's ring from a place of its frame: the relay to go round by first, when
/// the ring's own blocks stand in between.
pub fn round_to_ring(from: [f32; 3]) -> Option<[f32; 3]> {
    let from = from.map(f64::from);
    let way = normalize(orbit::scale(from, -1.0), [0.0, 0.0, -1.0]);
    meets_ring(from, way, false, 800.0).then(|| relay_toward(from))
}

/// The moons that had their beacons first, before the others were known here.
const FIRST_MOONS: usize = 15;

/// The beacons, in their order (their index is their id).
pub fn beacons() -> Vec<Beacon> {
    let mut all = vec![Beacon {
        en: "Everlasting Encounter",
        fr: "Éternelle Rencontre",
        system: SOL,
        anchor: Anchor::Station,
    }];
    let beacon = |en, fr, system, anchor| Beacon {
        en,
        fr,
        system,
        anchor,
    };
    all.push(beacon("The Sun", "Le Soleil", SOL, Anchor::Star));
    const PLANETS: [(&str, &str); 8] = [
        ("Mercury", "Mercure"),
        ("Venus", "Vénus"),
        ("Earth", "Terre"),
        ("Mars", "Mars"),
        ("Jupiter", "Jupiter"),
        ("Saturn", "Saturne"),
        ("Uranus", "Uranus"),
        ("Neptune", "Neptune"),
    ];
    for (i, (en, fr)) in PLANETS.iter().enumerate() {
        all.push(beacon(en, fr, SOL, Anchor::Planet(i)));
    }
    for (i, m) in moons::of_sol().iter().enumerate().take(FIRST_MOONS) {
        all.push(beacon(m.en, m.fr, SOL, Anchor::Moon(i)));
    }
    for b in &BELTS {
        all.push(beacon(b.en, b.fr, SOL, Anchor::Belt(b.belt)));
    }
    all.push(beacon(
        "Jupiter's portal",
        "Portail de Jupiter",
        SOL,
        Anchor::Portal(0),
    ));
    all.push(beacon(
        "Proxima Centauri",
        "Proxima du Centaure",
        PROXIMA,
        Anchor::Star,
    ));
    for (i, (en, fr)) in [
        ("Proxima d", "Proxima d"),
        ("Proxima b", "Proxima b"),
        ("Proxima c (candidate)", "Proxima c (candidate)"),
    ]
    .iter()
    .enumerate()
    {
        all.push(beacon(en, fr, PROXIMA, Anchor::Planet(i)));
    }
    all.push(beacon(
        "Proxima's portal",
        "Portail de Proxima",
        PROXIMA,
        Anchor::Portal(1),
    ));
    all.extend(far_beacons().iter().cloned());
    // (Last, for the others to keep their numbers.)
    if let Some((system, planet)) = far_beacons()
        .iter()
        .find(|b| b.en == PLATFORM_PLANET)
        .and_then(|b| match b.anchor {
            Anchor::Planet(i) => Some((b.system, i)),
            _ => None,
        })
    {
        all.push(beacon(
            "TRAPPIST research station",
            "Station de recherche TRAPPIST",
            system,
            Anchor::Platform(planet),
        ));
    }
    all.extend(later_beacons().iter().cloned());
    for (i, sight) in SIGHTS.iter().enumerate() {
        all.push(beacon(sight.en, sight.fr, sight.system(), Anchor::Sight(i)));
    }
    all.push(beacon(
        crate::town::EN,
        crate::town::FR,
        crate::powers::merry(),
        Anchor::Town,
    ));
    const DWARFS: [(&str, &str); 4] = [
        ("Pluto", "Pluton"),
        ("Haumea", "Hauméa"),
        ("Makemake", "Makémaké"),
        ("Eris", "Éris"),
    ];
    for (i, (en, fr)) in DWARFS.iter().enumerate() {
        all.push(beacon(en, fr, SOL, Anchor::Planet(PLANETS.len() + i)));
    }
    for (system, of) in moons::listed().iter().enumerate() {
        let told = if system == SOL { FIRST_MOONS } else { 0 };
        for (i, m) in of.iter().enumerate().skip(told) {
            all.push(beacon(m.en, m.fr, system, Anchor::Moon(i)));
        }
    }
    all
}

/// The planet Special's platform goes round, how far from its middle (in its radii), how high the
/// planet stands over the deck, and how the orbit leans toward the star, radians.
const PLATFORM_PLANET: &str = "TRAPPIST-1 e";
const PLATFORM_ORBIT: f64 = 2.2;
const PLATFORM_VIEW: f64 = 0.38;
const PLATFORM_LEAN: f64 = std::f64::consts::FRAC_PI_4;

/// The beacon of Special's platform.
pub fn platform_beacon() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        beacons()
            .iter()
            .position(|b| matches!(b.anchor, Anchor::Platform(_)))
            .map_or(u32::MAX, |id| id as u32)
    })
}

impl Frame {
    /// The frame of Special's platform, whose deck is at y = 0.
    pub fn platform() -> Frame {
        Frame::Beacon(platform_beacon())
    }

    /// Whether one walks there on a deck, with nothing under it: the station's, the platform's.
    pub fn has_deck(self) -> bool {
        self == Frame::Station || self == Frame::platform()
    }
}

/// The beacon of a portal, by the portal's index.
pub fn portal_beacon(beacons: &[Beacon], portal: usize) -> u32 {
    beacons
        .iter()
        .position(|b| b.anchor == Anchor::Portal(portal))
        .expect("every portal has its beacon") as u32
}

/// Proxima Centauri and its planets: the red dwarf (0.154 solar radii, 0.122 solar masses) and
/// Proxima d, b and the candidate c, on orbits as measured (their tilt on the sky unknown: drawn in
/// one plane), each turning on itself once a year of its own (tidally locked) but c.
pub fn proxima() -> StarSystem {
    let star = Star {
        radius: 0.1542 * SOLAR_RADIUS,
        mass: 0.1221 * SOLAR_MASS,
        color: [1.0, 0.42, 0.18],
        kind: StarKind::Shining,
    };
    let earth = 5.972e24;
    // A year, for those that keep one face to their star: to the second, for their day side to
    // stay where it is.
    let mu = star.mu();
    let year = |a: f64| std::f64::consts::TAU * ((a * AU).powi(3) / mu).sqrt();
    let planet = |name: &str, kind, radius, mass, a, e, day, color, seed| Planet {
        name: name.to_string(),
        kind,
        radius,
        mass,
        orbit: Orbit {
            a: a * AU,
            eccentricity: e,
            inclination: 0.0,
            node: 0.0,
            periapsis: 0.0,
            anomaly: (seed as f64 * 2.1).rem_euclid(std::f64::consts::TAU),
        },
        day,
        color,
        has_ring: false,
        seed,
    };
    StarSystem {
        index: PROXIMA as u64,
        name: "Proxima Centauri".to_string(),
        galactic_position: [8_178.0 * 3.2616, 20.0, 4.2],
        star,
        planets: vec![
            planet(
                "Proxima d",
                PlanetKind::Molten,
                5.16e6,
                0.26 * earth,
                0.028_85,
                0.04,
                year(0.028_85),
                [0.45, 0.3, 0.22],
                0x9_0000,
            ),
            planet(
                "Proxima b",
                PlanetKind::Rocky,
                6.8e6,
                1.07 * earth,
                0.048_57,
                0.02,
                year(0.048_57),
                [0.5, 0.36, 0.3],
                0x9_0001,
            ),
            planet(
                "Proxima c",
                PlanetKind::Ice,
                1.27e7,
                7.0 * earth,
                1.489,
                0.04,
                86_400.0,
                [0.55, 0.62, 0.7],
                0x9_0002,
            ),
        ],
        companions: Vec::new(),
        cloud: None,
        source: Source::Real,
    }
}

/// The star systems listed, by index: ours, Proxima's, the near stars', then the rare things of
/// the sky ([`crate::exotic`]). Every other star of the catalogue has its own too, made when one
/// looks at it ([`crate::reach::far`]).
pub fn systems() -> Vec<StarSystem> {
    let mut all = vec![crate::sol::sol(), proxima()];
    all.extend(crate::reach::reachable().iter().map(|r| r.system.clone()));
    all.extend(crate::exotic::exotics().iter().map(|e| e.system.clone()));
    for (i, s) in all.iter_mut().enumerate() {
        s.index = i as u64;
    }
    all
}

/// The first system number of the rare things'.
pub fn first_exotic() -> usize {
    crate::reach::FIRST + crate::reach::reachable().len()
}

/// The beacons that came after the platform's: the rare things of the sky, then the other stars of
/// the systems listed.
fn later_beacons() -> &'static [Beacon] {
    static ALL: std::sync::OnceLock<Vec<Beacon>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        let others = |all: &mut Vec<Beacon>, system: usize, of: &StarSystem| {
            for (i, c) in of.companions.iter().enumerate() {
                let name: &'static str = Box::leak(c.name.clone().into_boxed_str());
                all.push(Beacon {
                    en: name,
                    fr: name,
                    system,
                    anchor: Anchor::Companion(i),
                });
            }
        };
        for (k, e) in crate::exotic::exotics().iter().enumerate() {
            let system = first_exotic() + k;
            all.push(Beacon {
                en: e.en,
                fr: e.fr,
                system,
                anchor: Anchor::Star,
            });
            others(&mut all, system, &e.system);
        }
        for (k, r) in crate::reach::reachable().iter().enumerate() {
            others(&mut all, crate::reach::FIRST + k, &r.system);
        }
        all
    })
}

/// The beacons of the catalogue's systems ([`crate::reach`]): each star, then its planets.
fn far_beacons() -> &'static [Beacon] {
    static ALL: std::sync::OnceLock<Vec<Beacon>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for (k, r) in crate::reach::reachable().iter().enumerate() {
            let system = crate::reach::FIRST + k;
            all.push(Beacon {
                en: r.name,
                fr: r.name,
                system,
                anchor: Anchor::Star,
            });
            for (i, p) in r.system.planets.iter().enumerate() {
                let name: &'static str = Box::leak(p.name.clone().into_boxed_str());
                all.push(Beacon {
                    en: name,
                    fr: name,
                    system,
                    anchor: Anchor::Planet(i),
                });
            }
        }
        all
    })
}

/// A turn as a quaternion `[x, y, z, w]`, in double precision.
pub type DQuat = [f64; 4];

/// The turn whose -z points along `forward` and whose +y is as near `up` as that allows.
pub fn look_rotation(forward: V3, up: V3) -> DQuat {
    let f = normalize(forward, [0.0, 0.0, -1.0]);
    let mut right = orbit::cross(f, up);
    if orbit::length(right) < 1e-9 {
        right = orbit::cross(f, [1.0, 0.0, 0.0]);
    }
    let r = normalize(right, [1.0, 0.0, 0.0]);
    let u = orbit::cross(r, f);
    let back = orbit::scale(f, -1.0);
    // The matrix's columns are the turned x, y and z axes.
    let (m00, m01, m02) = (r[0], u[0], back[0]);
    let (m10, m11, m12) = (r[1], u[1], back[1]);
    let (m20, m21, m22) = (r[2], u[2], back[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}

/// A vector turned by a quaternion.
pub fn rotate(q: DQuat, v: V3) -> V3 {
    let u = [q[0], q[1], q[2]];
    let w = q[3];
    let t = orbit::scale(orbit::cross(u, v), 2.0);
    orbit::add(orbit::add(v, orbit::scale(t, w)), orbit::cross(u, t))
}

/// One turn after another: `b`, then `a`.
fn turned(a: DQuat, b: DQuat) -> DQuat {
    let (u, v) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let xyz = orbit::add(
        orbit::add(orbit::scale(v, a[3]), orbit::scale(u, b[3])),
        orbit::cross(u, v),
    );
    [xyz[0], xyz[1], xyz[2], a[3] * b[3] - orbit::dot(u, v)]
}

fn normalize(v: V3, otherwise: V3) -> V3 {
    let l = orbit::length(v);
    if l > 1e-12 {
        orbit::scale(v, 1.0 / l)
    } else {
        otherwise
    }
}

const NORTH: V3 = [0.0, 1.0, 0.0];

/// The station's turning: its up (the deck's normal) away from the Sun, its -z as near the
/// ecliptic's north as that allows.
pub fn station_rotation(position: V3) -> DQuat {
    let up = normalize(position, [1.0, 0.0, 0.0]);
    let forward = orbit::sub(NORTH, orbit::scale(up, orbit::dot(NORTH, up)));
    let forward = if orbit::length(forward) < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        forward
    };
    look_rotation(forward, up)
}

/// Navigation's knowledge of the cosmos: every system, every beacon.
pub struct Nav {
    pub systems: Vec<StarSystem>,
    pub beacons: Vec<Beacon>,
}

impl Default for Nav {
    fn default() -> Self {
        Self::new()
    }
}

impl Nav {
    pub fn new() -> Self {
        Nav {
            systems: systems(),
            beacons: beacons(),
        }
    }

    /// A beacon by its number: listed, or of a far star's system.
    pub fn beacon(&self, id: u32) -> Option<&Beacon> {
        self.beacons
            .get(id as usize)
            .or_else(|| crate::reach::far_beacon(id))
    }

    /// A system by its number: listed, or a far star's (ours, if there is none by that number).
    pub fn system(&self, index: usize) -> &StarSystem {
        self.systems
            .get(index)
            .or_else(|| crate::reach::far(index).map(|f| &f.reached.system))
            .unwrap_or(&self.systems[SOL])
    }

    /// The moons of a system, by the numbers their beacons give.
    pub fn moons(&self, system: usize) -> &[Moon] {
        moons::listed()
            .get(system)
            .or_else(|| crate::reach::far(system).map(|f| &f.moons))
            .map_or(&[], |all| all)
    }

    /// The beacons of a system, with their numbers.
    pub fn beacons_of(&self, system: usize) -> Vec<(u32, &Beacon)> {
        if let Some(far) = crate::reach::far(system) {
            let moons = (far.first_moon..).zip(&far.moon_beacons);
            return (far.first..).zip(&far.beacons).chain(moons).collect();
        }
        (0u32..)
            .zip(&self.beacons)
            .filter(|(_, b)| b.system == system)
            .collect()
    }

    /// The beacon of a system's star.
    pub fn star_beacon(&self, system: usize) -> Option<u32> {
        self.beacons_of(system)
            .into_iter()
            .find(|(_, b)| b.anchor == Anchor::Star)
            .map(|(id, _)| id)
    }

    /// The system a frame is in.
    pub fn system_of(&self, frame: Frame) -> usize {
        match frame {
            Frame::Station => SOL,
            Frame::Beacon(id) | Frame::Ground { body: id, .. } => {
                self.beacon(id).map_or(SOL, |b| b.system)
            }
            Frame::Open { system, .. } => match system as usize {
                i if i < self.systems.len() || crate::reach::far(i).is_some() => i,
                _ => SOL,
            },
        }
    }

    /// Where a moon is at universe time `t`, around its system's star.
    pub fn moon_position(&self, system: usize, index: usize, t: f64) -> V3 {
        let m = &self.moons(system)[index];
        let planet = self.system(system).planet_state(m.planet, t).position;
        orbit::add(planet, m.offset(t, tilt(system, m.planet)))
    }

    /// Where a body is at `t`, around its system's star.
    pub fn body_position(&self, system: usize, body: Body, t: f64) -> V3 {
        match body {
            Body::Planet(i) => self.system(system).planet_state(i, t).position,
            Body::Moon(i) => self.moon_position(system, i, t),
        }
    }

    /// How far a body has turned on itself at `t`: a planet in its day, a moon once a round.
    pub fn body_spin(&self, system: usize, body: Body, t: f64) -> DQuat {
        let day = match body {
            Body::Planet(i) => self.system(system).planets[i].day,
            Body::Moon(i) => self.moons(system)[i].period * 86_400.0,
        };
        let half = (t / day).fract() * std::f64::consts::PI;
        [0.0, half.sin(), 0.0, half.cos()]
    }

    pub fn body_terrain(&self, system: usize, body: Body) -> Terrain {
        match body {
            Body::Planet(i) => Terrain::of(&self.system(system).planets[i]),
            Body::Moon(i) => Terrain::of_moon(i, &self.moons(system)[i]),
        }
    }

    /// The body of a beacon, its system and its ground; none for a beacon that is not a body's.
    pub fn body(&self, beacon: u32) -> Option<(usize, Body, Terrain)> {
        let beacon = self.beacon(beacon)?;
        let body = beacon.anchor.body()?;
        Some((beacon.system, body, self.body_terrain(beacon.system, body)))
    }

    /// Whether a ship can land at a beacon.
    pub fn landable(&self, beacon: u32) -> bool {
        self.body(self.ground_of(beacon))
            .is_some_and(|(_, _, t)| t.landable())
    }

    /// The beacon by which the ground under this one is named: the city's is its world's.
    pub fn ground_of(&self, beacon: u32) -> u32 {
        match self.beacon(beacon).map(|b| b.anchor) {
            Some(Anchor::Town) => crate::town::placed().planet,
            _ => beacon,
        }
    }

    /// Where a portal is at `t`, around its system's star.
    pub fn portal_position(&self, index: usize, t: f64) -> V3 {
        let p = &PORTALS[index];
        let system = self.system(p.system);
        let host = system.planet_state(p.planet, t).position;
        let mu = system.planets[p.planet].mu();
        let angle = (mu / p.orbit.powi(3)).sqrt() * t + index as f64 * 1.7;
        orbit::add(host, [p.orbit * angle.cos(), 0.0, -p.orbit * angle.sin()])
    }

    /// Where Special's platform is at `t`, around its star, and how it is turned: the planet
    /// always at the same height ahead (-z), the star always over the deck.
    fn platform_place(&self, system: usize, planet: usize, t: f64) -> (V3, DQuat) {
        let system = self.system(system);
        let center = system.planet_state(planet, t).position;
        let body = &system.planets[planet];
        let to_star = normalize(orbit::scale(center, -1.0), [1.0, 0.0, 0.0]);
        // The orbit's axis, between the star and the north.
        let (lean, straight) = PLATFORM_LEAN.sin_cos();
        let axis = normalize(
            orbit::add(orbit::scale(to_star, lean), orbit::scale(NORTH, straight)),
            NORTH,
        );
        let side = normalize(orbit::cross(axis, to_star), [0.0, 0.0, 1.0]);
        let ahead = orbit::cross(side, axis);
        let far = body.radius * PLATFORM_ORBIT;
        let angle = ((body.mu() / far.powi(3)).sqrt() * t).rem_euclid(std::f64::consts::TAU);
        let out = orbit::add(
            orbit::scale(side, angle.cos()),
            orbit::scale(ahead, angle.sin()),
        );
        let (s, c) = PLATFORM_VIEW.sin_cos();
        let up = orbit::sub(orbit::scale(axis, c), orbit::scale(out, s));
        let forward = orbit::sub(orbit::scale(out, -c), orbit::scale(axis, s));
        (
            orbit::add(center, orbit::scale(out, far)),
            look_rotation(forward, up),
        )
    }

    /// What a beacon looks toward (its frame's -z) and where it stands, at `t`.
    fn beacon_place(&self, id: u32, t: f64) -> (V3, V3) {
        let Some(beacon) = self.beacon(id) else {
            return ([0.0; 3], [0.0, 0.0, -1.0]);
        };
        let system = self.system(beacon.system);
        // On the lit side of a body, a little off the line to the star.
        let lit_side = |center: V3, distance: f64| {
            let to_star = normalize(orbit::scale(center, -1.0), [1.0, 0.0, 0.0]);
            let side = normalize(orbit::cross(to_star, NORTH), [0.0, 0.0, 1.0]);
            let dir = normalize(
                orbit::add(
                    orbit::add(to_star, orbit::scale(NORTH, 0.35)),
                    orbit::scale(side, 0.3),
                ),
                to_star,
            );
            let at = orbit::add(center, orbit::scale(dir, distance));
            (at, orbit::sub(center, at))
        };
        match beacon.anchor {
            Anchor::Station => {
                let at = crate::sol::station_state(system, t).position;
                (at, [0.0, 0.0, -1.0])
            }
            Anchor::Star => {
                let dir = normalize([1.0, 0.3, 0.2], [1.0, 0.0, 0.0]);
                let at = orbit::scale(dir, system.star.stand_off(t));
                (at, orbit::scale(at, -1.0))
            }
            Anchor::Companion(i) => {
                // Beyond it, the first star seen past it.
                let center = system.companion_state(i, t).position;
                let out = normalize(center, [1.0, 0.0, 0.0]);
                let dir = normalize(orbit::add(out, orbit::scale(NORTH, 0.35)), out);
                let away = orbit::scale(dir, system.companions[i].star.stand_off(t));
                (orbit::add(center, away), orbit::scale(away, -1.0))
            }
            Anchor::Planet(i) => {
                let planet = &system.planets[i];
                let k = if planet.kind == PlanetKind::GasGiant {
                    3.2
                } else {
                    3.5
                };
                lit_side(system.planet_state(i, t).position, planet.radius * k)
            }
            Anchor::Moon(i) => {
                let m = &self.moons(beacon.system)[i];
                let far = m.radius * 4.0 + 20_000.0;
                lit_side(self.moon_position(beacon.system, i, t), far)
            }
            Anchor::Belt(belt) => {
                let at = belt_point(system, belt, t);
                // Looking along the belt, the way its rocks go round.
                let along = normalize(orbit::cross(NORTH, at), [1.0, 0.0, 0.0]);
                (at, along)
            }
            Anchor::Portal(i) => {
                let center = self.portal_position(i, t);
                let host = system.planet_state(PORTALS[i].planet, t).position;
                (center, orbit::sub(host, center))
            }
            Anchor::Platform(i) => {
                let (at, turn) = self.platform_place(beacon.system, i, t);
                (at, rotate(turn, [0.0, 0.0, -1.0]))
            }
            Anchor::Sight(i) => {
                let sight = &SIGHTS[i];
                let off = sight.at.map(|km| km * 1_000.0);
                match sight.round {
                    Round::Station => {
                        let station = crate::sol::station_state(system, t).position;
                        let off = rotate(station_rotation(station), off);
                        // The station behind it, seen from where one arrives.
                        (orbit::add(station, off), orbit::scale(off, -1.0))
                    }
                    // Its world behind it, by day: `at` is sunward, north, aside.
                    Round::World(_, planet) => {
                        let center = system.planet_state(planet, t).position;
                        let sun = normalize(orbit::scale(center, -1.0), [1.0, 0.0, 0.0]);
                        let aside = normalize(orbit::cross(sun, NORTH), [0.0, 0.0, 1.0]);
                        let off = orbit::add(
                            orbit::add(orbit::scale(sun, off[0]), orbit::scale(NORTH, off[1])),
                            orbit::scale(aside, off[2]),
                        );
                        (orbit::add(center, off), orbit::scale(off, -1.0))
                    }
                    // The star behind it.
                    Round::Star(_) => (off, orbit::scale(off, -1.0)),
                }
            }
            Anchor::Town => {
                let town = crate::town::placed();
                let body = Body::Planet(crate::town::PLANET);
                let center = self.body_position(beacon.system, body, t);
                let up = rotate(self.body_spin(beacon.system, body, t), town.dir);
                let far = system.planets[crate::town::PLANET].radius * 3.0;
                (
                    orbit::add(center, orbit::scale(up, far)),
                    orbit::scale(up, -1.0),
                )
            }
        }
    }

    /// Where a frame's origin is at `t` (around its system's star), and how it is turned.
    pub fn frame_at(&self, frame: Frame, t: f64) -> (V3, DQuat) {
        match frame {
            Frame::Station => {
                let at = crate::sol::station_state(self.system(SOL), t).position;
                (at, station_rotation(at))
            }
            Frame::Beacon(id) => {
                if let Some(b) = self.beacon(id)
                    && let Anchor::Platform(planet) = b.anchor
                {
                    return self.platform_place(b.system, planet, t);
                }
                let (at, look) = self.beacon_place(id, t);
                (at, look_rotation(look, NORTH))
            }
            Frame::Open { planet, at, .. } => {
                let system = self.system(self.system_of(frame));
                let host = planet
                    .map(usize::from)
                    .filter(|i| *i < system.planets.len())
                    .map_or([0.0; 3], |i| system.planet_state(i, t).position);
                let at = [at[0] as f64, at[1] as f64, at[2] as f64];
                (orbit::add(host, at), [0.0, 0.0, 0.0, 1.0])
            }
            Frame::Ground { body: id, .. } => {
                let Some((system, body, terrain)) = self.body(id) else {
                    return ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
                };
                let (foot, turn) = ground_site(&terrain, frame);
                let spin = self.body_spin(system, body, t);
                (
                    orbit::add(self.body_position(system, body, t), rotate(spin, foot)),
                    turned(spin, turn),
                )
            }
        }
    }

    /// How high the ground is at a point of a ground's frame: the y of the top of the block there.
    pub fn ground_height(&self, frame: Frame, x: f32, z: f32) -> Option<f32> {
        let Frame::Ground { body, .. } = frame else {
            return None;
        };
        let (_, _, terrain) = self.body(body)?;
        Some(Site::new(terrain, frame).height(x, z))
    }

    /// Where to land on a body from a place over it (around its star) at `t`: straight below if it
    /// is day there, else on its lit side; the nearest ground that is dry, flat, clear of boulders
    /// and of what is `taken` (the sites things stand on there, and how far round them).
    pub fn landing_site(
        &self,
        beacon: u32,
        from: V3,
        t: f64,
        taken: &[(Frame, f32)],
    ) -> Option<Frame> {
        let ground = self.ground_of(beacon);
        let (system, body, terrain) = self.body(ground)?;
        if !terrain.landable() {
            return None;
        }
        if ground != beacon {
            // Round the city, the nearest place left.
            let first = f64::from(crate::town::RADIUS) + 30.0;
            return site_about(ground, &terrain, crate::town::placed().dir, taken, |k| {
                first + 0.9 * k as f64
            });
        }
        let center = self.body_position(system, body, t);
        let to_star = normalize(orbit::scale(center, -1.0), [1.0, 0.0, 0.0]);
        let mut over = normalize(orbit::sub(from, center), to_star);
        if orbit::dot(over, to_star) < 0.45 {
            let (at, _) = self.beacon_place(beacon, t);
            over = normalize(orbit::sub(at, center), to_star);
        }
        let over = rotate(conjugate(self.body_spin(system, body, t)), over);
        // Farther and farther round, by a sunflower's spiral.
        site_about(beacon, &terrain, over, taken, |k| {
            900.0 * (k as f64).powf(1.1)
        })
    }

    /// Where to land on a body about a place its pilot picked (`over`: the way from its centre, in
    /// its own turning frame): the nearest good ground there.
    pub fn landing_at(&self, beacon: u32, over: V3, taken: &[(Frame, f32)]) -> Option<Frame> {
        let (_, _, terrain) = self.body(beacon)?;
        if !terrain.landable() {
            return None;
        }
        let over = normalize(over, [0.0, 1.0, 0.0]);
        site_about(beacon, &terrain, over, taken, |k| {
            30.0 * (k as f64).powf(1.1)
        })
    }

    /// Where to land beside what stands on a site of a body's ground, `room` metres round it: the
    /// nearest place as good.
    pub fn landing_beside(&self, site: Frame, room: f32, taken: &[(Frame, f32)]) -> Option<Frame> {
        let Frame::Ground { body: beacon, .. } = site else {
            return None;
        };
        let (_, _, terrain) = self.body(beacon)?;
        let over = Site::new(terrain, site).up();
        site_about(beacon, &terrain, over, taken, |k| {
            f64::from(room) + 12.0 + 1.2 * k as f64
        })
    }

    /// Whether a ship warping to a beacon from a place of a portal's frame would meet the portal's
    /// ring, or go through it, `margin` metres off.
    pub fn ring_in_the_way(
        &self,
        from: Frame,
        position: [f32; 3],
        to: u32,
        t: f64,
        margin: f64,
    ) -> bool {
        self.way_by_ring(from, position, to, t)
            .is_some_and(|way| meets_ring(position.map(f64::from), way, true, margin))
    }

    /// The way of a warp leaving a portal's neighbourhood, in the portal's frame.
    fn way_by_ring(&self, from: Frame, position: [f32; 3], to: u32, t: f64) -> Option<V3> {
        let Frame::Beacon(gate) = from else {
            return None;
        };
        if gate == to || !matches!(self.beacon(gate)?.anchor, Anchor::Portal(_)) {
            return None;
        }
        let (origin, turn) = self.frame_at(from, t);
        let there = orbit::sub(self.arrival_world(from, position, to, t, t), origin);
        let there = rotate(conjugate(turn), there);
        let way = orbit::sub(there, position.map(f64::from));
        Some(normalize(way, [0.0, 0.0, -1.0]))
    }

    /// Leaving a portal for a beacon the ring stands before: the relay to go to first, on the side
    /// one is on, from which the way is clear. None when it is clear already.
    pub fn round_the_ring(
        &self,
        from: Frame,
        position: [f32; 3],
        to: u32,
        t: f64,
    ) -> Option<[f32; 3]> {
        let way = self.way_by_ring(from, position, to, t)?;
        let here = position.map(f64::from);
        if !meets_ring(here, way, true, 1_500.0) {
            return None;
        }
        let facing = |r: &[f32; 3]| orbit::dot(r.map(f64::from), way);
        relays()
            .into_iter()
            .filter(|r| r[2] * position[2] >= 0.0)
            .filter(|r| !meets_ring(r.map(f64::from), way, true, 3_000.0))
            .max_by(|a, b| facing(a).total_cmp(&facing(b)))
    }

    /// The point of a beacon's frame where a warp to it, leaving a place at `start`, ends: the
    /// same for every ship, but by a portal, where it is the relay on the side it comes from, and
    /// by a sight, reached on that side too: it grows ahead all the way.
    fn arrival_point(&self, from: Frame, position: [f32; 3], to: u32, start: f64) -> [f32; 3] {
        let Some(beacon) = self.beacon(to) else {
            return [0.0; 3];
        };
        if !matches!(beacon.anchor, Anchor::Portal(_) | Anchor::Sight(_)) {
            return arrival_base(beacon);
        }
        let (origin, turn) = self.frame_at(beacon.frame(to), start);
        let way = orbit::sub(self.world(from, position, start), origin);
        let way = rotate(conjugate(turn), way);
        let Anchor::Sight(i) = beacon.anchor else {
            return relay_toward(way);
        };
        let flat = way[0].hypot(way[2]);
        if flat < 1.0 {
            return arrival_base(beacon);
        }
        let stand = SIGHTS[i].stand;
        let toward = |v: f64| (v / flat) as f32 * stand;
        [toward(way[0]), stand * 0.12, toward(way[2])]
    }

    /// The same, around the system's star, at `t`.
    pub fn arrival_world(
        &self,
        from: Frame,
        position: [f32; 3],
        to: u32,
        start: f64,
        t: f64,
    ) -> V3 {
        let Some(beacon) = self.beacon(to) else {
            return [0.0; 3];
        };
        let point = self.arrival_point(from, position, to, start);
        self.world(beacon.frame(to), point, t)
    }

    /// Where a ship landing or climbing is at `t`: its place around the star, how it is turned, how
    /// high over where it lands or left. None in an ultra-boost.
    ///
    /// Its height falls by the same share every second, so the ground comes nearer evenly all
    /// the way down, from tens of thousands of kilometres to the last metre.
    fn fall(&self, warp: &Warp, t: f64) -> Option<(V3, DQuat, f64)> {
        let (site, climbing) = match warp.way {
            Way::Boost => return None,
            Way::Land { site } => (site, false),
            Way::Climb { site } => (site, true),
        };
        let Frame::Ground { body: id, .. } = site else {
            return None;
        };
        let (system, body, terrain) = self.body(id)?;
        let center = self.body_position(system, body, t);
        let spin = self.body_spin(system, body, t);
        let u = ((t - warp.start) / warp.duration.max(1e-6)).clamp(0.0, 1.0);
        let gone = if climbing { 1.0 - u } else { u };
        // From rest up there, gathering speed over the first third; then at an even pace (each
        // second, the same share of the height left), which touches the ground at a walking pace.
        let ease = 0.35;
        let (foot, level) = ground_site(&terrain, site);
        let rest = if climbing {
            warp.from_position.map(f64::from)
        } else {
            [0.0, f64::from(rules::PAD_HEIGHT), 0.0]
        };
        let rest = orbit::add(foot, rotate(level, rest));
        let space = if climbing {
            self.beacon_world(warp.to, t)
        } else {
            self.world(warp.from, warp.from_position, t)
        };
        let space = rotate(conjugate(spin), orbit::sub(space, center));
        let (low, high) = (orbit::length(rest), orbit::length(space));
        let (down, up) = (
            normalize(rest, [0.0, 1.0, 0.0]),
            normalize(space, [0.0, 1.0, 0.0]),
        );
        // The way it lands facing, along the ground; it comes from behind, gliding down a slope
        // ([`GLIDE`] metres along for each one down), straight down from far above.
        let ahead = rotate(level, [0.0, 0.0, -1.0]);
        let behind = normalize(
            orbit::sub(orbit::scale(down, orbit::dot(down, ahead)), ahead),
            [1.0, 0.0, 0.0],
        );
        let reach = 1.5 * AIR_TOP;
        let path = |gone: f64| {
            let eased = if gone < ease {
                gone * gone / (ease * (2.0 - ease))
            } else {
                (2.0 * gone - ease) / (2.0 - ease)
            };
            let altitude = ((high - low).max(1.0) + 1.0).powf(1.0 - eased) - 1.0;
            let back = GLIDE * reach / low * (1.0 - (-altitude / reach).exp());
            let over = orbit::add(
                orbit::scale(down, back.cos()),
                orbit::scale(behind, back.sin()),
            );
            // Over its site well before the air, then down.
            let dir = turn_toward(up, over, smooth((gone * 2.6).min(1.0)));
            (orbit::scale(dir, low + altitude), altitude)
        };
        let (at, altitude) = path(gone);
        // Its nose along its way (the fire of the air ahead of it), its top to the sky; level
        // over the last few hundred metres.
        let step = 1e-3;
        let (a, b) = (
            path((gone - step).max(0.0)).0,
            path((gone + step).min(1.0)).0,
        );
        let way = orbit::sub(b, a);
        let way = if climbing {
            orbit::scale(way, -1.0)
        } else {
            way
        };
        let sky = normalize(at, [0.0, 1.0, 0.0]);
        let along = look_rotation(way, orbit::add(sky, orbit::scale(ahead, 0.5)));
        let flat = ((altitude.max(1.0).ln() - 60f64.ln()) / (3_000f64 / 60.0).ln()).clamp(0.0, 1.0);
        let mut turn = turned(spin, slerp(level, along, smooth(flat)));
        if climbing {
            // Round to face the body as it comes to its beacon.
            let (_, beacon) = self.frame_at(Frame::Beacon(warp.to), t);
            turn = slerp(turn, beacon, smooth(((u - 0.7) / 0.3).clamp(0.0, 1.0)));
        }
        Some((orbit::add(center, rotate(spin, at)), turn, altitude))
    }

    /// How high a ship landing or climbing is at `t`; none in an ultra-boost.
    pub fn altitude(&self, warp: &Warp, t: f64) -> Option<f64> {
        self.fall(warp, t).map(|(_, _, altitude)| altitude)
    }

    /// Whether a ship may be stopped on its way at `t`: always in ultra-boost, not in the air of
    /// the world it lands on or leaves.
    pub fn may_stop(&self, warp: &Warp, t: f64) -> bool {
        self.altitude(warp, t).is_none_or(|a| a > AIR_TOP)
    }

    /// Where a ship is at the end of its way.
    pub fn arrival_place(&self, warp: &Warp, ship: u64) -> Option<ShipPlace> {
        if let Way::Land { site } = warp.way {
            return Some(ShipPlace {
                position: [0.0, rules::PAD_HEIGHT, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
                frame: site,
            });
        }
        let beacon = self.beacon(warp.to)?;
        let base = self.arrival_point(warp.from, warp.from_position, warp.to, warp.start);
        let rotation = match beacon.anchor {
            // Facing the middle of the ring, or the sight.
            Anchor::Portal(_) | Anchor::Sight(_) => {
                look_rotation(base.map(|v| -f64::from(v)), NORTH).map(|v| v as f32)
            }
            _ => arrival_rotation(beacon),
        };
        Some(ShipPlace {
            position: arrival(beacon, base, ship),
            rotation,
            frame: beacon.frame(warp.to),
        })
    }

    /// Where a ship stopping in the middle of a warp is left, at `t`: in the frame it left or the
    /// one it goes to when near enough, else in open space; never inside a body.
    pub fn stop_place(&self, warp: &Warp, t: f64) -> ShipPlace {
        let (mut at, look) = self.warp_pose(warp, t);
        let index = self.system_of(warp.from);
        let system = self.system(index);
        let planets: Vec<V3> = (0..system.planets.len())
            .map(|i| system.planet_state(i, t).position)
            .collect();
        // (Landing, it may be much nearer a body than an ultra-boost leaves it.)
        let room = |radius: f64| match warp.way {
            Way::Boost => radius * 1.5,
            _ => radius + AIR_TOP * 0.8,
        };
        let mut bodies = vec![([0.0; 3], system.star.extent(t) * 2.0)];
        bodies.extend((0..system.companions.len()).map(|i| {
            let star = &system.companions[i].star;
            (system.companion_state(i, t).position, star.radius * 2.0)
        }));
        bodies.extend(
            planets
                .iter()
                .zip(&system.planets)
                .map(|(p, planet)| (*p, room(planet.radius))),
        );
        bodies.extend(
            (self.moons(index).iter().enumerate())
                .filter(|(_, m)| m.round())
                .map(|(i, m)| (self.moon_position(index, i, t), room(m.radius))),
        );
        for (center, room) in bodies {
            let off = orbit::sub(at, center);
            if orbit::length(off) < room {
                at = orbit::add(center, orbit::scale(normalize(off, NORTH), room));
            }
        }
        let in_frame = |frame: Frame| {
            let (origin, turn) = self.frame_at(frame, t);
            let back = [-turn[0], -turn[1], -turn[2], turn[3]];
            let local = rotate(back, orbit::sub(at, origin));
            ShipPlace {
                position: local.map(|v| v as f32),
                rotation: turned(back, look).map(|v| v as f32),
                frame,
            }
        };
        let arrival = self.beacon(warp.to).map(|b| b.frame(warp.to));
        for frame in [Some(warp.from), arrival].into_iter().flatten() {
            if orbit::length(orbit::sub(at, self.frame_at(frame, t).0)) < STOP_NEAR {
                return in_frame(frame);
            }
        }
        let planet = planets
            .iter()
            .map(|p| orbit::length(orbit::sub(at, *p)))
            .enumerate()
            .filter(|(_, d)| *d < ALONG)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let host = planet.map_or([0.0; 3], |i| planets[i]);
        in_frame(Frame::Open {
            system: index as u32,
            planet: planet.map(|i| i as u8),
            at: orbit::sub(at, host).map(|v| v.round() as i64),
        })
    }

    /// Where a point of a frame is, around its system's star.
    pub fn world(&self, frame: Frame, local: [f32; 3], t: f64) -> V3 {
        let (origin, turn) = self.frame_at(frame, t);
        let local = [local[0] as f64, local[1] as f64, local[2] as f64];
        orbit::add(origin, rotate(turn, local))
    }

    /// Where a beacon's arrivals gather, around its system's star.
    pub fn beacon_world(&self, id: u32, t: f64) -> V3 {
        let Some(beacon) = self.beacon(id) else {
            return [0.0; 3];
        };
        self.world(beacon.frame(id), arrival_base(beacon), t)
    }

    /// The legs from a frame to a beacon: warps within a system, through the portals between
    /// systems. Empty when there already, or no way there.
    pub fn route(&self, from: Frame, to: u32) -> Vec<Leg> {
        let Some(target) = self.beacon(to) else {
            return Vec::new();
        };
        if from == target.frame(to) {
            return Vec::new();
        }
        let here = self.system_of(from);
        let mut legs = Vec::new();
        let mut at = from;
        if let Frame::Ground { body, .. } = from {
            legs.push(Leg::Climb(body));
            at = Frame::Beacon(body);
        }
        let gate = PORTALS
            .iter()
            .position(|p| p.system == here && PORTALS[p.twin].system == target.system);
        if here != target.system && gate.is_none() {
            // Between the stars, at once, to the star of the other system.
            let Some(star) = self.star_beacon(target.system) else {
                return Vec::new();
            };
            legs.push(Leg::Leap(star));
            at = Frame::Beacon(star);
        } else if let Some(gate) = gate.filter(|_| here != target.system) {
            let gate_beacon = portal_beacon(&self.beacons, gate);
            if at != Frame::Beacon(gate_beacon) {
                legs.push(Leg::Warp(gate_beacon));
            }
            legs.push(Leg::Jump(gate_beacon));
            at = Frame::Beacon(portal_beacon(&self.beacons, PORTALS[gate].twin));
        }
        if at != target.frame(to) {
            legs.push(Leg::Warp(to));
        }
        legs
    }

    /// The same, on down to the ground when there is one to land on.
    pub fn route_down(&self, from: Frame, to: u32) -> Vec<Leg> {
        if let Frame::Ground { body, .. } = from
            && body == self.ground_of(to)
        {
            let there = body == to
                || self.body(body).is_some_and(|(_, _, terrain)| {
                    crate::town::away(&terrain, Site::new(terrain, from).up())
                        .is_some_and(|far| far < 2_500.0)
                });
            if there {
                return Vec::new();
            }
        }
        let mut legs = self.route(from, to);
        if self.landable(to) {
            legs.push(Leg::Land(to));
        }
        legs
    }
}

/// A leg of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    /// Ultra-boost to a beacon.
    Warp(u32),
    /// Through the portal whose beacon this is (the ship is at it).
    Jump(u32),
    /// Between the stars, from anywhere in open space, to this star's beacon.
    Leap(u32),
    /// From a body's beacon down to its ground.
    Land(u32),
    /// From a body's ground up to its beacon.
    Climb(u32),
}

/// A point of a body's ground its frame is built on, in the body's own turning frame: where its
/// origin is from the centre, and how it is turned.
fn ground_site(terrain: &Terrain, frame: Frame) -> (V3, DQuat) {
    let Frame::Ground { face, cell, .. } = frame else {
        return ([0.0, terrain.radius, 0.0], [0.0, 0.0, 0.0, 1.0]);
    };
    let (up, top, _) = terrain.column(terrain.deepest(), face, cell[0].into(), cell[1].into());
    let north = orbit::sub(NORTH, orbit::scale(up, orbit::dot(NORTH, up)));
    let north = normalize(north, face_direction(4, 0.0, 0.0));
    (
        orbit::scale(up, terrain.radius + top),
        look_rotation(north, up),
    )
}

/// The nearest good ground to land on about a direction from a body's centre (in its own frame):
/// dry, flat, clear of boulders and of what is taken; tried round and round, `reach` metres off at
/// each try.
fn site_about(
    beacon: u32,
    terrain: &Terrain,
    over: V3,
    taken: &[(Frame, f32)],
    reach: impl Fn(usize) -> f64,
) -> Option<Frame> {
    let right = normalize(orbit::cross(over, NORTH), [1.0, 0.0, 0.0]);
    let ahead = orbit::cross(right, over);
    let near = |d: V3, x: f64, y: f64| {
        let off = orbit::add(orbit::scale(right, x), orbit::scale(ahead, y));
        normalize(orbit::add(d, orbit::scale(off, 1.0 / terrain.radius)), d)
    };
    let taken: Vec<(V3, f64)> = taken
        .iter()
        .filter(|(frame, _)| matches!(frame, Frame::Ground { body, .. } if *body == beacon))
        .map(|(frame, room)| (Site::new(*terrain, *frame).up(), f64::from(*room)))
        .collect();
    let room_of_town = f64::from(crate::town::RADIUS) + 20.0;
    let mut best: Option<(f64, V3)> = None;
    for k in 0..400 {
        let a = k as f64 * 2.399_963;
        let r = reach(k);
        let spot = near(over, r * a.cos(), r * a.sin());
        let apart = |other: V3| orbit::length(orbit::sub(spot, other)) * terrain.radius;
        if taken
            .iter()
            .any(|(other, room)| apart(*other) < room + 12.0)
        {
            continue;
        }
        let here = terrain.top(spot);
        if terrain.ocean && here < 4.0 {
            continue;
        }
        // Not in a cave's hollow, nor on its hill.
        if crate::caves::near_a_cave(terrain, spot, 20.0) {
            continue;
        }
        // Nor in the city.
        if crate::town::away(terrain, spot).is_some_and(|far| far < room_of_town) {
            continue;
        }
        let uneven = [(4.0, 6), (11.0, 8), (24.0, 8)]
            .into_iter()
            .flat_map(|(r, n)| (0..n).map(move |i| (r, i as f64 / n as f64)))
            .map(|(r, share)| {
                let a = share * std::f64::consts::TAU;
                let high = terrain.top(near(spot, r * a.cos(), r * a.sin())) - here;
                // What is near, and what stands higher, counts for more.
                high.abs() * if r < 12.0 { 2.0 } else { 0.6 }
            })
            .fold(0.0, f64::max);
        if best.is_none_or(|(least, _)| uneven < least) {
            best = Some((uneven, spot));
        }
        if uneven <= 1.2 {
            break;
        }
    }
    let (_, spot) = best?;
    let (face, cell) = terrain.cell_of(spot);
    Some(Frame::Ground {
        body: beacon,
        face,
        cell,
    })
}

/// The ground around the origin of a ground's frame, to walk on.
pub struct Site {
    pub frame: Frame,
    terrain: Terrain,
    foot: V3,
    turn: DQuat,
}

impl Site {
    pub fn new(terrain: Terrain, frame: Frame) -> Self {
        let (foot, turn) = ground_site(&terrain, frame);
        Site {
            frame,
            terrain,
            foot,
            turn,
        }
    }

    /// Which way the site is from the body's centre, in the body's own frame.
    pub fn up(&self) -> V3 {
        normalize(self.foot, [0.0, 1.0, 0.0])
    }

    /// Where the frame is from the body's centre, in the body's own frame, and how it is turned.
    pub fn placed(&self) -> (V3, DQuat) {
        (self.foot, self.turn)
    }

    /// The column of the finest blocks under a point of the frame: the frame of the ground there.
    pub fn frame_under(&self, x: f32, z: f32) -> Frame {
        let Frame::Ground { body, .. } = self.frame else {
            return self.frame;
        };
        let (x, z) = (f64::from(x), f64::from(z));
        let drop = (x * x + z * z) / (2.0 * orbit::length(self.foot));
        let dir = normalize(
            orbit::add(self.foot, rotate(self.turn, [x, -drop, z])),
            [0.0, 1.0, 0.0],
        );
        let (face, cell) = self.terrain.cell_of(dir);
        Frame::Ground { body, face, cell }
    }

    /// Another site of the same world seen from this one: where its frame's origin is in this
    /// frame, and how it is turned there. None on another world.
    pub fn seen_from_here(&self, other: Frame) -> Option<([f32; 3], Quat)> {
        let (Frame::Ground { body: here, .. }, Frame::Ground { body: there, .. }) =
            (self.frame, other)
        else {
            return None;
        };
        if here != there {
            return None;
        }
        let (foot, turn) = ground_site(&self.terrain, other);
        let back = conjugate(self.turn);
        let at = rotate(back, orbit::sub(foot, self.foot));
        Some((at.map(|v| v as f32), turned(back, turn).map(|v| v as f32)))
    }

    /// A point of another site's frame, in this one, and how much one's heading there turns.
    pub fn point_of(&self, other: Frame, at: [f32; 3]) -> Option<([f32; 3], f32)> {
        let (origin, turn) = self.seen_from_here(other)?;
        let turn = turn.map(f64::from);
        let off = rotate(turn, at.map(f64::from));
        let ahead = rotate(turn, [0.0, 0.0, -1.0]);
        let heading = (-ahead[0]).atan2(-ahead[2]) as f32;
        Some((std::array::from_fn(|i| origin[i] + off[i] as f32), heading))
    }

    /// How high the ground is at a point of the frame: the y of the top of the block there.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let low = orbit::length(self.foot);
        // The point at the sphere's height there (it falls away from the frame's plane).
        let (x, z) = (f64::from(x), f64::from(z));
        let drop = (x * x + z * z) / (2.0 * low);
        let dir = normalize(
            orbit::add(self.foot, rotate(self.turn, [x, -drop, z])),
            [0.0, 1.0, 0.0],
        );
        let top = orbit::scale(dir, self.terrain.radius + self.terrain.top(dir));
        rotate(conjugate(self.turn), orbit::sub(top, self.foot))[1] as f32
    }
}

pub fn conjugate(q: DQuat) -> DQuat {
    [-q[0], -q[1], -q[2], q[3]]
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// From one turn to another, a share `k` of the way.
fn slerp(a: DQuat, b: DQuat, k: f64) -> DQuat {
    let dot: f64 = (0..4).map(|i| a[i] * b[i]).sum();
    let b = if dot < 0.0 { b.map(|v| -v) } else { b };
    let angle = dot.abs().min(1.0).acos();
    let (p, q) = if angle < 1e-6 {
        (1.0 - k, k)
    } else {
        (
            ((1.0 - k) * angle).sin() / angle.sin(),
            (k * angle).sin() / angle.sin(),
        )
    };
    let c = [0, 1, 2, 3].map(|i| a[i] * p + b[i] * q);
    let n = c.iter().map(|v| v * v).sum::<f64>().sqrt();
    c.map(|v| v / n)
}

/// From one direction to another round a body, a share `k` of the way.
fn turn_toward(a: V3, b: V3, k: f64) -> V3 {
    let angle = orbit::dot(a, b).clamp(-1.0, 1.0).acos();
    if angle < 1e-9 {
        return b;
    }
    let side = orbit::sub(b, orbit::scale(a, orbit::dot(a, b)));
    let side = normalize(side, orbit::cross(a, [0.6, 0.0, 0.8]));
    let (s, c) = (angle * k).sin_cos();
    orbit::add(orbit::scale(a, c), orbit::scale(side, s))
}

/// How far along the ground a landing ship glides for each metre down, in the air.
const GLIDE: f64 = 2.5;

/// Below this over the ground a ship is in a world's air, where nothing stops it, metres.
pub const AIR_TOP: f64 = 100_000.0;
/// How long landing from a beacon and climbing back to it take, seconds.
pub const LANDING_SECONDS: f64 = 46.0;
pub const CLIMB_SECONDS: f64 = 30.0;

/// A point of a planet's equatorial plane, tilted on the ecliptic (about x).
pub fn tilted(v: V3, tilt: f64) -> V3 {
    let (s, c) = tilt.sin_cos();
    [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c]
}

/// Where a belt's beacon is at `t`: on a circular orbit at the belt's middle, or Jupiter's L4.
fn belt_point(system: &StarSystem, belt: Belt, t: f64) -> V3 {
    let mu = system.star.mu();
    match belt {
        Belt::Trojans => {
            let jupiter = system.planet_state(JUPITER, t);
            lagrange_four(jupiter.position, jupiter.velocity)
        }
        Belt::Main | Belt::Kuiper => {
            let r = if belt == Belt::Main { 2.7 } else { 42.0 } * AU;
            let angle = (mu / r.powi(3)).sqrt() * t + if belt == Belt::Main { 0.6 } else { 2.3 };
            [r * angle.cos(), 0.0, -r * angle.sin()]
        }
    }
}

/// Sixty degrees ahead of a planet on its orbit.
pub fn lagrange_four(position: V3, velocity: V3) -> V3 {
    let r = orbit::length(position);
    let p = normalize(position, [1.0, 0.0, 0.0]);
    let ahead = orbit::sub(velocity, orbit::scale(p, orbit::dot(velocity, p)));
    let ahead = normalize(ahead, [0.0, 0.0, -1.0]);
    let (s, c) = 60f64.to_radians().sin_cos();
    orbit::add(orbit::scale(p, r * c), orbit::scale(ahead, r * s))
}

/// The point of a beacon's frame its arrivals gather round; for a portal, its middle: they come to
/// its [`relays`].
pub fn arrival_base(beacon: &Beacon) -> [f32; 3] {
    match beacon.anchor {
        Anchor::Station => [6.0, 150.0, -1_600.0],
        // Before its deck, a little over it.
        Anchor::Platform(_) => [0.0, 60.0, 260.0],
        Anchor::Sight(i) => [0.0, SIGHTS[i].stand * 0.12, SIGHTS[i].stand],
        _ => [0.0; 3],
    }
}

/// Where a ship comes out of a warp to a beacon: around its arrival point, each ship at a place
/// of its own (from its id) so they do not stack.
fn arrival(beacon: &Beacon, [x, y, z]: [f32; 3], ship: u64) -> [f32; 3] {
    let h = ship.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let a = ((h >> 8) % 1000) as f32 / 1000.0 - 0.5;
    let b = ((h >> 24) % 1000) as f32 / 1000.0 - 0.5;
    match beacon.anchor {
        Anchor::Station => [x + a * 500.0, y + b * 160.0, z],
        // Within the relay's ring.
        Anchor::Portal(_) => [x + a * 500.0, y + b * 500.0, z],
        Anchor::Platform(_) | Anchor::Sight(_) => [x + a * 240.0, y + b * 60.0, z],
        _ => [x + a * 1_200.0, y + b * 1_200.0, z],
    }
}

/// How a ship is turned coming out of a warp to a beacon: facing what the beacon is of (toward
/// the spaceport's mouth for the station).
pub fn arrival_rotation(beacon: &Beacon) -> Quat {
    match beacon.anchor {
        Anchor::Station => [0.0, 1.0, 0.0, 0.0],
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

/// Where a ship comes out of a portal, in its twin's frame.
pub fn portal_exit(ship: u64) -> [f32; 3] {
    let h = ship.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let a = ((h >> 8) % 1000) as f32 / 1000.0 - 0.5;
    let b = ((h >> 24) % 1000) as f32 / 1000.0 - 0.5;
    [a * 2_000.0, b * 2_000.0, -PORTAL_EXIT]
}

/// How long a warp over `distance` metres lasts, seconds: longer the farther, but slowly (it grows
/// with the distance's logarithm), from 4 s to 40.
pub fn warp_duration(distance: f64) -> f64 {
    let d = distance.max(1.0e6);
    (4.0 + 3.6 * (d / 1.0e6).log10()).clamp(4.0, 40.0)
}

/// How far along a warp a ship is, from 0 to 1, a share `u` of its duration in: speeding up as an
/// exponential, slowing down the same way to the end; gentle enough over the longest ways that the
/// distances are seen changing all along, not only in the middle.
pub fn warp_fraction(u: f64, distance: f64) -> f64 {
    // From rest, and back to it: the pace comes over the first tenth and goes over the last.
    let ease = 0.1;
    let eased = |u: f64| {
        if u < ease {
            u * u / (2.0 * ease) / (1.0 - ease)
        } else {
            (u - ease * 0.5) / (1.0 - ease)
        }
    };
    let u = u.clamp(0.0, 1.0);
    let u = if u <= 0.5 {
        eased(u)
    } else {
        1.0 - eased(1.0 - u)
    };
    let k = (distance.max(1.0e3) / 200.0).ln().clamp(1.0, 11.0);
    let half = |v: f64| 0.5 * ((k * 2.0 * v).exp() - 1.0) / (k.exp() - 1.0);
    if u <= 0.5 {
        half(u)
    } else {
        1.0 - half(1.0 - u)
    }
}

/// How a ship on its way flies.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub enum Way {
    /// Ultra-boost.
    #[default]
    Boost,
    /// Down to the ground of the beacon's body.
    Land { site: Frame },
    /// Up from it to the beacon.
    Climb { site: Frame },
}

/// A warp under way, as everyone computes it: from a place of a frame, to a beacon, from `start`
/// (universe clock) for `duration`. A landing and a climb are flown the same way.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Warp {
    pub from: Frame,
    pub from_position: [f32; 3],
    pub to: u32,
    pub start: f64,
    pub duration: f64,
    #[serde(default)]
    pub way: Way,
}

impl Nav {
    /// Where a ship on its way is at `t`, around its system's star, and how it is turned.
    pub fn warp_pose(&self, warp: &Warp, t: f64) -> (V3, DQuat) {
        if let Some((at, turn, _)) = self.fall(warp, t) {
            return (at, turn);
        }
        let (at, way) = self.warp_position(warp, t);
        (at, look_rotation(way, NORTH))
    }

    /// Where a ship in ultra-boost is at `t`, around its system's star, and its way (a unit
    /// vector).
    pub fn warp_position(&self, warp: &Warp, t: f64) -> (V3, V3) {
        let a = self.world(warp.from, warp.from_position, t);
        let b = self.arrival_world(warp.from, warp.from_position, warp.to, warp.start, t);
        let gap = orbit::sub(b, a);
        let d = orbit::length(gap);
        let u = (t - warp.start) / warp.duration.max(1e-6);
        let s = warp_fraction(u, d);
        let way = normalize(gap, [0.0, 0.0, -1.0]);
        let round = self.round_the_bodies(self.system_of(warp.from), a, way, d, t);
        if round.is_empty() {
            return (orbit::add(a, orbit::scale(way, d * s)), way);
        }
        let at = |x: f64| {
            let mut p = orbit::add(a, orbit::scale(way, x));
            for bend in &round {
                p = orbit::add(p, orbit::scale(bend.aside, bend.off(x, d)));
            }
            p
        };
        let (here, step) = (d * s, (d * 1e-4).max(1.0));
        let nose = orbit::sub(at((here + step).min(d + step)), at(here));
        (at(here), normalize(nose, way))
    }

    /// The bodies an ultra-boost along a line would go through or graze, and how it bends round
    /// each.
    fn round_the_bodies(&self, system: usize, from: V3, way: V3, d: f64, t: f64) -> Vec<Bend> {
        let s = self.system(system);
        let planets = (s.planets.iter().enumerate())
            .map(|(i, p)| (s.planet_state(i, t).position, p.radius * 1.4));
        let moons = (self.moons(system).iter().enumerate())
            .filter(|(_, m)| m.round())
            .map(|(i, m)| (self.moon_position(system, i, t), m.radius * 1.4));
        let others = (s.companions.iter().enumerate())
            .map(|(i, c)| (s.companion_state(i, t).position, c.star.radius * 2.0));
        std::iter::once(([0.0; 3], s.star.extent(t) * 2.0))
            .chain(others)
            .chain(planets)
            .chain(moons)
            .filter_map(|(center, room)| {
                let to = orbit::sub(center, from);
                let along = to[0] * way[0] + to[1] * way[1] + to[2] * way[2];
                if along <= 0.0 || along >= d {
                    return None;
                }
                let off = orbit::sub(orbit::scale(way, along), to);
                let miss = orbit::length(off);
                (miss < room).then(|| Bend {
                    along,
                    room,
                    deep: room - miss,
                    // (Straight at its middle: by its north.)
                    aside: normalize(
                        orbit::add(off, orbit::scale(across(way), room * 0.02)),
                        across(way),
                    ),
                })
            })
            .collect()
    }

    /// The distance a warp from there to a beacon covers, at `t`.
    pub fn warp_distance(&self, from: Frame, position: [f32; 3], to: u32, t: f64) -> f64 {
        orbit::length(orbit::sub(
            self.arrival_world(from, position, to, t, t),
            self.world(from, position, t),
        ))
    }
}

/// A body an ultra-boost goes round: how far along its line it is nearest, how near one goes, how
/// deep the line went within that, and to which side one goes.
struct Bend {
    along: f64,
    room: f64,
    deep: f64,
    aside: V3,
}

impl Bend {
    /// How far aside one is, `x` along a line `d` long: nothing at its ends.
    fn off(&self, x: f64, d: f64) -> f64 {
        let near = (x - self.along) / (self.room * 1.8);
        let ends = (x.min(d - x) / (self.room * 0.6)).clamp(0.0, 1.0);
        self.deep * (-near * near).exp() * ends * ends * (3.0 - 2.0 * ends)
    }
}

/// A direction across a way, as near the north as can be.
fn across(way: V3) -> V3 {
    let up = way[0] * NORTH[0] + way[1] * NORTH[1] + way[2] * NORTH[2];
    normalize(orbit::sub(NORTH, orbit::scale(way, up)), [1.0, 0.0, 0.0])
}

/// The real sky's directions, in the game's frame (x toward the vernal equinox, y toward the
/// ecliptic's north, the ecliptic's y along -z): from J2000 right ascension and declination,
/// degrees.
pub fn sky_direction(right_ascension: f64, declination: f64) -> V3 {
    let (a, d) = (right_ascension.to_radians(), declination.to_radians());
    let eq = [d.cos() * a.cos(), d.cos() * a.sin(), d.sin()];
    let e = 23.439_29f64.to_radians();
    let ecl_y = eq[1] * e.cos() + eq[2] * e.sin();
    let ecl_z = -eq[1] * e.sin() + eq[2] * e.cos();
    [eq[0], ecl_z, -ecl_y]
}

/// The stars seen from a system that are near enough to be drawn as more than the sky's map:
/// where each is (metres from the system's star), its radius and colour.
pub fn neighbours(system: usize) -> Vec<(&'static str, V3, f64, [f32; 3])> {
    let proxima = orbit::scale(sky_direction(217.4290, -62.6795), 4.2465 * LIGHT_YEAR);
    let alpha_a = orbit::scale(sky_direction(219.9021, -60.8340), 4.344 * LIGHT_YEAR);
    let alpha_b = orbit::scale(sky_direction(219.8961, -60.8375), 4.344 * LIGHT_YEAR);
    match system {
        PROXIMA => vec![
            (
                "Sun",
                orbit::scale(proxima, -1.0),
                SOLAR_RADIUS,
                [1.0, 0.95, 0.88],
            ),
            (
                "Alpha Centauri A",
                orbit::sub(alpha_a, proxima),
                1.2234 * SOLAR_RADIUS,
                [1.0, 0.93, 0.8],
            ),
            (
                "Alpha Centauri B",
                orbit::sub(alpha_b, proxima),
                0.8632 * SOLAR_RADIUS,
                [1.0, 0.8, 0.6],
            ),
        ],
        _ => Vec::new(),
    }
}

/// The catalogue star (`crate::stars`) a system is round.
pub fn catalog_star(system: usize) -> u32 {
    match system {
        PROXIMA => crate::stars::PROXIMA_CENTAURI,
        SOL => crate::stars::SUN,
        // (None of the catalogue's: 0.)
        _ => crate::reach::reached(system).map_or(0, |r| r.id),
    }
}

/// Where a system lies, light years from the Sun in the game's frame: its star's, from the
/// catalogue.
pub fn catalog_position(system: usize) -> [f64; 3] {
    if let Some(r) = crate::reach::reached(system) {
        return r.position;
    }
    if let Some(e) = system
        .checked_sub(first_exotic())
        .and_then(|k| crate::exotic::exotics().get(k))
    {
        return e.position;
    }
    let id = catalog_star(system);
    crate::stars::Catalog::parse(crate::stars::BRIGHT)
        .ok()
        .and_then(|c| c.stars().find(|s| s.id == id))
        .map_or([0.0; 3], |s| s.position_ly())
}

/// The catalogue stars a system draws as bodies (its own, and [`neighbours`]): the sky leaves
/// them out.
pub fn drawn_stars(system: usize) -> Vec<u32> {
    use crate::stars::{ALPHA_CENTAURI_A, ALPHA_CENTAURI_B, PROXIMA_CENTAURI, SUN};
    match system {
        PROXIMA => vec![PROXIMA_CENTAURI, SUN, ALPHA_CENTAURI_A, ALPHA_CENTAURI_B],
        _ => vec![catalog_star(system)],
    }
}

/// Where a ship comes out of a leap between the stars: at the star's beacon, a little aside by its
/// id, for ships not to meet.
pub fn leap_exit(id: u64) -> [f32; 3] {
    let k = (id % 16) as f32;
    [
        (k % 4.0 - 1.5) * 120.0,
        (k / 4.0).floor() * 60.0 - 90.0,
        300.0,
    ]
}

/// How long a moon takes round its planet by Kepler's law, seconds (to check the table).
pub fn kepler_period(planet_mass: f64, distance: f64) -> f64 {
    std::f64::consts::TAU * (distance.powi(3) / (G * planet_mass)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_rotation_looks_where_asked() {
        let q = look_rotation([3.0, -1.0, 2.0], NORTH);
        let f = rotate(q, [0.0, 0.0, -1.0]);
        let want = normalize([3.0, -1.0, 2.0], [0.0; 3]);
        assert!(orbit::length(orbit::sub(f, want)) < 1e-9);
        // Its up stays on the north's side.
        assert!(rotate(q, [0.0, 1.0, 0.0])[1] > 0.0);
    }

    #[test]
    fn every_beacon_is_outside_its_body_and_facing_it() {
        let nav = Nav::new();
        for t in [0.0, 3.0e6, 2.0e8] {
            for (id, beacon) in nav.beacons.iter().enumerate() {
                let id = id as u32;
                let at = nav.beacon_world(id, t);
                let system = nav.system(beacon.system);
                assert!(
                    orbit::length(at) > system.star.radius * 5.0,
                    "{}",
                    beacon.en
                );
                let (center, radius) = match beacon.anchor {
                    Anchor::Planet(i) => {
                        (system.planet_state(i, t).position, system.planets[i].radius)
                    }
                    Anchor::Moon(i) => (
                        nav.moon_position(beacon.system, i, t),
                        nav.moons(beacon.system)[i].radius,
                    ),
                    _ => continue,
                };
                let gap = orbit::sub(center, at);
                assert!(orbit::length(gap) > radius * 2.0, "{}", beacon.en);
                let (_, turn) = nav.frame_at(Frame::Beacon(id), t);
                let ahead = rotate(turn, [0.0, 0.0, -1.0]);
                assert!(
                    orbit::dot(ahead, normalize(gap, [0.0; 3])) > 0.999,
                    "{}",
                    beacon.en
                );
            }
        }
    }

    #[test]
    fn the_station_frame_is_the_clients() {
        // Up away from the Sun.
        let at = [1.5e11, 7.0e8, -3.0e10];
        let q = station_rotation(at);
        let up = rotate(q, [0.0, 1.0, 0.0]);
        assert!(orbit::dot(up, normalize(at, [0.0; 3])) > 0.999);
    }

    #[test]
    fn warps_take_from_seconds_to_under_a_minute_and_go_smoothly() {
        assert!((warp_duration(1.0e5) - 4.0).abs() < 1e-9);
        let jupiter = warp_duration(6.0e11);
        assert!((20.0..30.0).contains(&jupiter), "{jupiter}");
        assert!(warp_duration(1.0e17) <= 40.0);
        let d = 6.0e11;
        assert_eq!(warp_fraction(0.0, d), 0.0);
        assert!((warp_fraction(0.5, d) - 0.5).abs() < 1e-12);
        assert!((warp_fraction(1.0, d) - 1.0).abs() < 1e-12);
        let mut last = 0.0;
        for i in 1..=100 {
            let s = warp_fraction(i as f64 / 100.0, d);
            assert!(s >= last);
            last = s;
        }
        // A good part of the way is behind before a third of the time is.
        assert!(warp_fraction(0.33, d) > 0.005);
        // And it ends gently: the last second is a small part of the way to a planet's size.
        let last = (1.0 - warp_fraction(1.0 - 1.0 / warp_duration(d), d)) * d;
        assert!(last < 1.0e7, "{last}");
    }

    #[test]
    fn a_warp_stops_anywhere() {
        let nav = Nav::new();
        let t = 4.0e6;
        let jupiter = nav.beacons.iter().position(|b| b.en == "Jupiter").unwrap() as u32;
        let out = [0.0, 100.0, -2_000.0];
        let d = nav.warp_distance(Frame::Station, out, jupiter, t);
        let warp = Warp {
            from: Frame::Station,
            from_position: out,
            to: jupiter,
            start: t,
            duration: warp_duration(d),
            way: Way::Boost,
        };
        let mut open = 0;
        for i in 0..=40 {
            let now = t + warp.duration * i as f64 / 40.0;
            let place = nav.stop_place(&warp, now);
            assert!(place.is_sane(), "{place:?}");
            // Where it was, turned the way it went.
            let (at, way) = nav.warp_position(&warp, now);
            let there = nav.world(place.frame, place.position, now);
            assert!(orbit::length(orbit::sub(there, at)) < 2.0, "{i}");
            let (_, turn) = nav.frame_at(place.frame, now);
            let q = place.rotation.map(f64::from);
            let ahead = rotate(turn, rotate(q, [0.0, 0.0, -1.0]));
            assert!(orbit::dot(ahead, way) > 0.9999, "{i}");
            if let Frame::Open { .. } = place.frame {
                open += 1;
                // From there, on to Proxima or back home.
                assert_eq!(nav.system_of(place.frame), SOL);
                assert_eq!(nav.route(place.frame, 0), vec![Leg::Warp(0)]);
            }
        }
        assert!(open > 20, "{open}");
        assert_eq!(nav.stop_place(&warp, t).frame, Frame::Station);
        assert_eq!(
            nav.stop_place(&warp, t + warp.duration).frame,
            Frame::Beacon(jupiter)
        );
    }

    #[test]
    fn to_proxima_by_jupiter() {
        let nav = Nav::new();
        let proxima_b = nav
            .beacons
            .iter()
            .position(|b| b.en == "Proxima b")
            .unwrap() as u32;
        let sol_gate = portal_beacon(&nav.beacons, 0);
        let route = nav.route(Frame::Station, proxima_b);
        assert_eq!(
            route,
            vec![
                Leg::Warp(sol_gate),
                Leg::Jump(sol_gate),
                Leg::Warp(proxima_b)
            ]
        );
        // From the gate itself, through it at once; and back home the other way.
        assert_eq!(
            nav.route(Frame::Beacon(sol_gate), proxima_b)[0],
            Leg::Jump(sol_gate)
        );
        let home = nav.route(Frame::Beacon(proxima_b), 0);
        let proxima_gate = portal_beacon(&nav.beacons, 1);
        assert_eq!(
            home,
            vec![
                Leg::Warp(proxima_gate),
                Leg::Jump(proxima_gate),
                Leg::Warp(0)
            ]
        );
        assert!(nav.route(Frame::Station, 0).is_empty());
    }

    #[test]
    fn down_to_the_ground_of_proxima_b_and_back() {
        let nav = Nav::new();
        let b = nav
            .beacons
            .iter()
            .position(|b| b.en == "Proxima b")
            .unwrap() as u32;
        assert!(nav.landable(b) && !nav.landable(0));
        let route = nav.route_down(Frame::Station, b);
        assert_eq!(route.last(), Some(&Leg::Land(b)));
        for t in [10.0, 4.55e9] {
            let from = Frame::Beacon(b);
            let here = [300.0, -200.0, 0.0];
            let site = nav
                .landing_site(b, nav.world(from, here, t), t, &[])
                .unwrap();
            assert_eq!(nav.system_of(site), PROXIMA);
            let land = Warp {
                from,
                from_position: here,
                to: b,
                start: t,
                duration: LANDING_SECONDS,
                way: Way::Land { site },
            };
            // It starts where the ship is, ends where it is said to, and comes down all along.
            let (start, _) = nav.warp_pose(&land, t);
            assert!(orbit::length(orbit::sub(start, nav.world(from, here, t))) < 2.0);
            let mut last = f64::INFINITY;
            for k in 0..=200 {
                let now = t + LANDING_SECONDS * k as f64 / 200.0;
                let high = nav.altitude(&land, now).unwrap();
                assert!(high <= last && high > -0.01, "{high}");
                assert_eq!(nav.may_stop(&land, now), high > AIR_TOP);
                if (2_000.0..AIR_TOP).contains(&high) {
                    // Through the air it glides, nose first along its way, a little down.
                    let (at, turn) = nav.warp_pose(&land, now);
                    let center = nav.body_position(PROXIMA, Body::Planet(1), now);
                    let sky = normalize(orbit::sub(at, center), NORTH);
                    let nose = rotate(turn, [0.0, 0.0, -1.0]);
                    let below = orbit::dot(nose, sky).asin().to_degrees();
                    assert!((-40.0..-8.0).contains(&below), "{high}: {below}°");
                }
                if high > AIR_TOP {
                    let place = nav.stop_place(&land, now);
                    assert!(place.is_sane(), "{place:?}");
                    let (at, _) = nav.warp_pose(&land, now);
                    let there = nav.world(place.frame, place.position, now);
                    assert!(orbit::length(orbit::sub(there, at)) < 2.0);
                }
                last = high;
            }
            let end = t + LANDING_SECONDS;
            let place = nav.arrival_place(&land, 3).unwrap();
            let (at, turn) = nav.warp_pose(&land, end);
            let there = nav.world(place.frame, place.position, end);
            assert!(orbit::length(orbit::sub(there, at)) < 0.01);
            let up = rotate(turn, [0.0, 1.0, 0.0]);
            let center = nav.body_position(PROXIMA, Body::Planet(1), end);
            assert!(orbit::dot(up, normalize(orbit::sub(at, center), NORTH)) > 0.999_9);
            // By day, on ground flat enough to stand and walk on.
            let to_star = normalize(orbit::scale(at, -1.0), NORTH);
            assert!(orbit::dot(up, to_star) > 0.4);
            assert!(nav.ground_height(site, 0.0, 0.0).unwrap().abs() < 1e-4);
            for (x, z) in [(4.0, 0.0), (-4.0, 2.0), (0.0, 5.0), (8.0, -6.0)] {
                let high = nav.ground_height(site, x, z).unwrap();
                assert!(high.abs() < 1.6, "{x} {z} {high}");
            }
            // Up again, from where it is to the beacon; home from there.
            let climb = Warp {
                from: site,
                from_position: place.position,
                to: b,
                start: end,
                duration: CLIMB_SECONDS,
                way: Way::Climb { site },
            };
            let (start, _) = nav.warp_pose(&climb, end);
            assert!(orbit::length(orbit::sub(start, there)) < 0.01);
            let done = end + CLIMB_SECONDS;
            let (at, _) = nav.warp_pose(&climb, done);
            assert!(orbit::length(orbit::sub(at, nav.beacon_world(b, done))) < 2.0);
            assert_eq!(nav.route(site, 0)[0], Leg::Climb(b));
            assert_eq!(nav.route(site, 0).last(), Some(&Leg::Warp(0)));
            assert!(nav.route_down(site, b).is_empty());
        }
    }

    #[test]
    fn a_warp_ends_at_its_beacon() {
        let nav = Nav::new();
        let jupiter = nav.beacons.iter().position(|b| b.en == "Jupiter").unwrap() as u32;
        let t = 1.0e6;
        let d = nav.warp_distance(Frame::Station, [0.0, 100.0, -2_000.0], jupiter, t);
        let warp = Warp {
            from: Frame::Station,
            from_position: [0.0, 100.0, -2_000.0],
            to: jupiter,
            start: t,
            duration: warp_duration(d),
            way: Way::Boost,
        };
        let (end, _) = nav.warp_position(&warp, t + warp.duration);
        let gap = orbit::length(orbit::sub(
            end,
            nav.beacon_world(jupiter, t + warp.duration),
        ));
        assert!(gap < 1.0, "{gap}");
        let (start, _) = nav.warp_position(&warp, t);
        let gap = orbit::length(orbit::sub(
            start,
            nav.world(Frame::Station, warp.from_position, t),
        ));
        assert!(gap < 1.0, "{gap}");
    }

    #[test]
    fn proxima_and_its_neighbours() {
        let p = proxima();
        assert_eq!(p.planets.len(), 3);
        let b = p.planets[1].orbit.elements().state(p.star.mu());
        let days = orbit::period(&b, p.star.mu()).unwrap() / 86_400.0;
        assert!((days - 11.186).abs() < 0.3, "{days}");
        // Alpha Centauri is about thirteen thousand AU off, and the Sun 4.25 light years.
        let n = neighbours(PROXIMA);
        let alpha = orbit::length(n[1].1) / AU;
        assert!((8_000.0..20_000.0).contains(&alpha), "{alpha}");
        assert!((orbit::length(n[0].1) / LIGHT_YEAR - 4.2465).abs() < 1e-6);
        // Proxima lies far south: the sky's south celestial pole is below the ecliptic.
        assert!(sky_direction(0.0, -90.0)[1] < -0.9);
    }

    /// No warp to a portal, or away from it by the autopilot's way, goes through its ring.
    #[test]
    fn warps_keep_clear_of_the_portals_rings() {
        let nav = Nav::new();
        let ring_clear = |warp: &Warp, gate: u32| {
            for k in 0..=4_000 {
                // Finely at both ends, where the ring is.
                let u = k as f64 / 4_000.0;
                let t = warp.start + warp.duration * u;
                let (at, _) = nav.warp_position(warp, t);
                let (origin, turn) = nav.frame_at(Frame::Beacon(gate), t);
                let p = rotate(conjugate(turn), orbit::sub(at, origin));
                let flat = p[0].hypot(p[1]);
                if p[2].abs() < 6_000.0 {
                    assert!(flat > f64::from(PORTAL_RADIUS) + 4_000.0, "{p:?}");
                }
            }
        };
        let boost = |from: Frame, at: [f32; 3], to: u32, t: f64| Warp {
            from,
            from_position: at,
            to,
            start: t,
            duration: warp_duration(nav.warp_distance(from, at, to, t)),
            way: Way::Boost,
        };
        assert_eq!(relays().len(), 36);
        for (portal, shape) in PORTALS.iter().enumerate() {
            let gate = portal_beacon(&nav.beacons, portal);
            let mut used = std::collections::HashSet::new();
            for (id, beacon) in (0u32..).zip(&nav.beacons) {
                if beacon.system != shape.system || id == gate {
                    continue;
                }
                // (Of the hundreds of little moons, one now and then: they are all alike to it.)
                if matches!(beacon.anchor, Anchor::Moon(_)) && id % 29 != 0 {
                    continue;
                }
                for t in [0.0, 2.0e4, 4.0e6, 9.1e7] {
                    let here = beacon.frame(id);
                    let into = boost(here, arrival_base(beacon), gate, t);
                    ring_clear(&into, gate);
                    let place = nav.arrival_place(&into, 12).unwrap();
                    let far = |a: [f32; 3]| (a[0].hypot(a[1])).hypot(a[2]);
                    assert!((far(place.position) - PORTAL_RELAY).abs() < 400.0);
                    used.insert(place.position.map(|v| (v / 1_000.0).round() as i32));
                    // Straight from there into the ring.
                    assert_eq!(round_to_ring(place.position), None);
                    // Out of the other portal, and on to anywhere.
                    let out = portal_exit(7);
                    let from = match nav.round_the_ring(Frame::Beacon(gate), out, id, t) {
                        Some(relay) => relay,
                        None => out,
                    };
                    assert!(!nav.ring_in_the_way(Frame::Beacon(gate), from, id, t, 0.0));
                    ring_clear_after(&nav, &boost(Frame::Beacon(gate), from, id, t), gate);
                }
            }
            assert!(used.len() > 3, "{}", used.len());
        }
        // From the ring's own side, round by a relay.
        assert!(round_to_ring([26_000.0, 0.0, 100.0]).is_some());
        assert!(round_to_ring([0.0, 2_000.0, 30_000.0]).is_none());
    }

    /// The Sun in the way, an ultra-boost goes round it, and still ends where it should.
    #[test]
    fn an_ultra_boost_goes_round_the_sun() {
        let nav = Nav::new();
        let radius = nav.system(SOL).star.radius;
        let mut round = 0;
        for (id, _) in nav.beacons_of(SOL) {
            for day in 0..1_600 {
                let t = f64::from(day) * 86_400.0 * 1.7;
                let at = [0.0, 100.0, -2_000.0];
                let from = nav.world(Frame::Station, at, t);
                let to = nav.arrival_world(Frame::Station, at, id, t, t);
                let d = orbit::length(orbit::sub(to, from));
                if d < 1.0e7 {
                    continue;
                }
                let way = normalize(orbit::sub(to, from), NORTH);
                let along = -(from[0] * way[0] + from[1] * way[1] + from[2] * way[2]);
                let miss = orbit::length(orbit::add(from, orbit::scale(way, along)));
                // (Not to the Sun itself.)
                if !(0.0..d - 5.0 * radius).contains(&along) || miss > radius * 1.8 {
                    continue;
                }
                round += 1;
                let warp = Warp {
                    from: Frame::Station,
                    from_position: at,
                    to: id,
                    start: t,
                    duration: warp_duration(d),
                    way: Way::Boost,
                };
                let mut nearest = f64::INFINITY;
                for k in 0..=4_000 {
                    let now = t + warp.duration * f64::from(k) / 4_000.0;
                    nearest = nearest.min(orbit::length(nav.warp_position(&warp, now).0));
                }
                assert!(nearest > radius * 1.3, "{}", nearest / radius);
                let end = t + warp.duration;
                let gap = orbit::sub(
                    nav.warp_position(&warp, end).0,
                    nav.arrival_world(Frame::Station, at, id, t, end),
                );
                assert!(orbit::length(gap) < 10.0, "{gap:?}");
            }
        }
        assert!(round > 3, "{round}");
    }

    /// Leaving from near the ring, a ship does not come back through it.
    fn ring_clear_after(nav: &Nav, warp: &Warp, gate: u32) {
        let local = |t: f64| {
            let (at, _) = nav.warp_position(warp, t);
            let (origin, turn) = nav.frame_at(Frame::Beacon(gate), t);
            rotate(conjugate(turn), orbit::sub(at, origin))
        };
        let side = local(warp.start)[2].signum();
        for k in 0..=4_000 {
            let p = local(warp.start + warp.duration * k as f64 / 4_000.0);
            if p[2] * side < 0.0 && orbit::length(p) < 120_000.0 {
                assert!(p[0].hypot(p[1]) > f64::from(PORTAL_RADIUS) + 4_000.0);
            }
        }
    }

    #[test]
    fn one_lands_where_one_pointed() {
        let nav = Nav::new();
        let earth = nav.beacons.iter().position(|b| b.en == "Earth").unwrap() as u32;
        let (_, _, terrain) = nav.body(earth).unwrap();
        for wanted in [[0.3, 0.8, -0.5], [-0.9, 0.1, 0.4]] {
            let wanted = normalize(wanted, [0.0, 1.0, 0.0]);
            let site = nav.landing_at(earth, wanted, &[]).unwrap();
            let up = Site::new(terrain, site).up().map(f64::from);
            // Within a few kilometres of the place picked.
            let off = orbit::length(orbit::sub(up, wanted)) * terrain.radius;
            assert!(off < 20_000.0, "{off}");
        }
        let jupiter = nav.beacons.iter().position(|b| b.en == "Jupiter").unwrap() as u32;
        assert!(nav.landing_at(jupiter, [0.0, 1.0, 0.0], &[]).is_none());
    }

    #[test]
    fn one_lands_beside_what_is_built_and_sees_it_where_it_is() {
        let nav = Nav::new();
        let earth = nav.beacons.iter().position(|b| b.en == "Earth").unwrap() as u32;
        let t = 5.0e6;
        let over = nav.beacon_world(earth, t);
        let base = nav.landing_site(earth, over, t, &[]).unwrap();
        // The same place again is taken.
        let other = nav.landing_site(earth, over, t, &[(base, 20.0)]).unwrap();
        assert_ne!(base, other);
        let beside = nav.landing_beside(base, 15.0, &[(base, 15.0)]).unwrap();
        let (_, _, terrain) = nav.body(earth).unwrap();
        let site = Site::new(terrain, beside);
        let (at, turn) = site.seen_from_here(base).unwrap();
        let flat = at[0].hypot(at[2]);
        assert!((25.0..600.0).contains(&flat), "{flat}");
        // Its foot is on the ground seen from here, and it stands upright.
        assert!((site.height(at[0], at[2]) - at[1]).abs() < 0.6);
        assert!(turn[3].abs() > 0.99);
        // Under that point, the very same column.
        assert_eq!(site.frame_under(at[0], at[2]), base);
        assert_eq!(site.seen_from_here(Frame::Station), None);
    }

    #[test]
    fn the_ring_lets_through_its_middle_only() {
        assert!(in_portal([0.0, 0.0, 0.0]));
        assert!(in_portal([5_000.0, -8_000.0, 1_000.0]));
        assert!(!in_portal([0.0, 0.0, 5_000.0]));
        assert!(!in_portal([PORTAL_RADIUS, 0.0, 0.0]));
    }
}
