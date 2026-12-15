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
//! Sizes and distances are the real ones; the moons' orbits are drawn circular, in their planet's
//! equator as tilted on the ecliptic, and the belts as clouds of points.

use crate::orbit::{self, AU, G, SOLAR_MASS, SOLAR_RADIUS, V3};
use crate::{Orbit, Planet, PlanetKind, Quat, ShipPlace, Star, StarSystem};
use serde::{Deserialize, Serialize};

/// Where a ship's place is measured from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Frame {
    /// Everlasting Encounter's own frame: metres from its origin, its deck at y = 0.
    #[default]
    Station,
    /// A beacon's frame (by its index in [`beacons`]).
    Beacon(u16),
    /// Open space, where an ultra-boost was stopped: a point `at` metres from the star of a
    /// system, or from the planet (by index) it goes along with; not turned.
    Open {
        system: u8,
        planet: Option<u8>,
        at: [i64; 3],
    },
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
    /// A planet of the system, on its day side.
    Planet(usize),
    /// A moon (by its index in [`MOONS`]).
    Moon(usize),
    /// Somewhere in a belt of asteroids, among its rocks.
    Belt(Belt),
    /// A portal (by its index in [`PORTALS`]), in front of its ring.
    Portal(usize),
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
    pub fn frame(&self, id: u16) -> Frame {
        match self.anchor {
            Anchor::Station => Frame::Station,
            _ => Frame::Beacon(id),
        }
    }
}

/// A moon, drawn simply: a sphere on a circular orbit in its planet's (tilted) equator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moon {
    pub en: &'static str,
    pub fr: &'static str,
    pub planet: usize,
    /// Metres.
    pub radius: f64,
    /// Orbit radius, metres.
    pub distance: f64,
    /// Days; negative when it goes round backwards (Triton).
    pub period: f64,
    pub color: [f32; 3],
}

const fn moon(
    en: &'static str,
    fr: &'static str,
    planet: usize,
    radius: f64,
    distance: f64,
    period: f64,
    color: [f32; 3],
) -> Moon {
    Moon {
        en,
        fr,
        planet,
        radius,
        distance,
        period,
        color,
    }
}

/// The main moons of the solar system.
pub const MOONS: [Moon; 15] = [
    moon(
        "Moon",
        "Lune",
        EARTH,
        1.7374e6,
        3.844e8,
        27.322,
        [0.42, 0.41, 0.4],
    ),
    moon(
        "Phobos",
        "Phobos",
        MARS,
        1.1267e4,
        9.376e6,
        0.3189,
        [0.3, 0.27, 0.24],
    ),
    moon(
        "Deimos",
        "Déimos",
        MARS,
        6.2e3,
        2.3463e7,
        1.263,
        [0.35, 0.31, 0.27],
    ),
    moon(
        "Io",
        "Io",
        JUPITER,
        1.8216e6,
        4.217e8,
        1.769,
        [0.85, 0.75, 0.3],
    ),
    moon(
        "Europa",
        "Europe",
        JUPITER,
        1.5608e6,
        6.709e8,
        3.551,
        [0.8, 0.72, 0.6],
    ),
    moon(
        "Ganymede",
        "Ganymède",
        JUPITER,
        2.6341e6,
        1.0704e9,
        7.155,
        [0.5, 0.46, 0.42],
    ),
    moon(
        "Callisto",
        "Callisto",
        JUPITER,
        2.4103e6,
        1.8827e9,
        16.689,
        [0.3, 0.27, 0.24],
    ),
    moon(
        "Enceladus",
        "Encelade",
        SATURN,
        2.521e5,
        2.38e8,
        1.370,
        [0.95, 0.95, 0.97],
    ),
    moon(
        "Rhea",
        "Rhéa",
        SATURN,
        7.638e5,
        5.27e8,
        4.518,
        [0.7, 0.68, 0.66],
    ),
    moon(
        "Titan",
        "Titan",
        SATURN,
        2.5747e6,
        1.2219e9,
        15.945,
        [0.85, 0.55, 0.2],
    ),
    moon(
        "Iapetus",
        "Japet",
        SATURN,
        7.346e5,
        3.5608e9,
        79.32,
        [0.5, 0.42, 0.34],
    ),
    moon(
        "Miranda",
        "Miranda",
        URANUS,
        2.358e5,
        1.299e8,
        1.413,
        [0.6, 0.6, 0.62],
    ),
    moon(
        "Titania",
        "Titania",
        URANUS,
        7.889e5,
        4.363e8,
        8.706,
        [0.55, 0.52, 0.5],
    ),
    moon(
        "Oberon",
        "Obéron",
        URANUS,
        7.614e5,
        5.835e8,
        13.46,
        [0.5, 0.46, 0.44],
    ),
    moon(
        "Triton",
        "Triton",
        NEPTUNE,
        1.3534e6,
        3.5476e8,
        -5.877,
        [0.75, 0.65, 0.62],
    ),
];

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
/// Where a ship warping to a portal comes out of the warp: ahead of the ring, on its axis.
pub const PORTAL_APPROACH: f32 = 40_000.0;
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
    for (i, m) in MOONS.iter().enumerate() {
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
    all
}

/// The beacon of a portal, by the portal's index.
pub fn portal_beacon(beacons: &[Beacon], portal: usize) -> u16 {
    beacons
        .iter()
        .position(|b| b.anchor == Anchor::Portal(portal))
        .expect("every portal has its beacon") as u16
}

/// Proxima Centauri and its planets: the red dwarf (0.154 solar radii, 0.122 solar masses) and
/// Proxima d, b and the candidate c, on orbits as measured (their tilt on the sky unknown: drawn in
/// one plane), each turning on itself once a year of its own (tidally locked) but c.
pub fn proxima() -> StarSystem {
    let star = Star {
        radius: 0.1542 * SOLAR_RADIUS,
        mass: 0.1221 * SOLAR_MASS,
        color: [1.0, 0.42, 0.18],
    };
    let earth = 5.972e24;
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
                5.122 * 86_400.0,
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
                11.186 * 86_400.0,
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
    }
}

/// Every star system there is, by index.
pub fn systems() -> Vec<StarSystem> {
    vec![crate::sol::sol(), proxima()]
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

    pub fn beacon(&self, id: u16) -> Option<&Beacon> {
        self.beacons.get(id as usize)
    }

    /// The system a frame is in.
    pub fn system_of(&self, frame: Frame) -> usize {
        match frame {
            Frame::Station => SOL,
            Frame::Beacon(id) => self.beacon(id).map_or(SOL, |b| b.system),
            Frame::Open { system, .. } => (system as usize).min(self.systems.len() - 1),
        }
    }

    /// Where a moon is at universe time `t`, around its system's star (Sol's).
    pub fn moon_position(&self, index: usize, t: f64) -> V3 {
        let m = &MOONS[index];
        let planet = self.systems[SOL].planet_state(m.planet, t).position;
        orbit::add(planet, moon_offset(m, t))
    }

    /// Where a portal is at `t`, around its system's star.
    pub fn portal_position(&self, index: usize, t: f64) -> V3 {
        let p = &PORTALS[index];
        let system = &self.systems[p.system];
        let host = system.planet_state(p.planet, t).position;
        let mu = system.planets[p.planet].mu();
        let angle = (mu / p.orbit.powi(3)).sqrt() * t + index as f64 * 1.7;
        orbit::add(host, [p.orbit * angle.cos(), 0.0, -p.orbit * angle.sin()])
    }

    /// What a beacon looks toward (its frame's -z) and where it stands, at `t`.
    fn beacon_place(&self, id: u16, t: f64) -> (V3, V3) {
        let Some(beacon) = self.beacon(id) else {
            return ([0.0; 3], [0.0, 0.0, -1.0]);
        };
        let system = &self.systems[beacon.system];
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
                let at = orbit::scale(dir, system.star.radius * 12.0);
                (at, orbit::scale(at, -1.0))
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
                let m = &MOONS[i];
                lit_side(self.moon_position(i, t), m.radius * 4.0 + 20_000.0)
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
        }
    }

    /// Where a frame's origin is at `t` (around its system's star), and how it is turned.
    pub fn frame_at(&self, frame: Frame, t: f64) -> (V3, DQuat) {
        match frame {
            Frame::Station => {
                let at = crate::sol::station_state(&self.systems[SOL], t).position;
                (at, station_rotation(at))
            }
            Frame::Beacon(id) => {
                let (at, look) = self.beacon_place(id, t);
                (at, look_rotation(look, NORTH))
            }
            Frame::Open { planet, at, .. } => {
                let system = &self.systems[self.system_of(frame)];
                let host = planet
                    .map(usize::from)
                    .filter(|i| *i < system.planets.len())
                    .map_or([0.0; 3], |i| system.planet_state(i, t).position);
                let at = [at[0] as f64, at[1] as f64, at[2] as f64];
                (orbit::add(host, at), [0.0, 0.0, 0.0, 1.0])
            }
        }
    }

    /// Where a ship stopping in the middle of a warp is left, at `t`: in the frame it left or the
    /// one it goes to when near enough, else in open space; never inside a body.
    pub fn stop_place(&self, warp: &Warp, t: f64) -> ShipPlace {
        let (mut at, way) = self.warp_position(warp, t);
        let index = self.system_of(warp.from);
        let system = &self.systems[index];
        let planets: Vec<V3> = (0..system.planets.len())
            .map(|i| system.planet_state(i, t).position)
            .collect();
        let mut bodies = vec![([0.0; 3], system.star.radius * 2.0)];
        bodies.extend(
            planets
                .iter()
                .zip(&system.planets)
                .map(|(p, planet)| (*p, planet.radius * 1.5)),
        );
        if index == SOL {
            bodies.extend(
                (0..MOONS.len()).map(|i| (self.moon_position(i, t), MOONS[i].radius * 1.5)),
            );
        }
        for (center, room) in bodies {
            let off = orbit::sub(at, center);
            if orbit::length(off) < room {
                at = orbit::add(center, orbit::scale(normalize(off, NORTH), room));
            }
        }
        let look = look_rotation(way, NORTH);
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
            system: index as u8,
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
    pub fn beacon_world(&self, id: u16, t: f64) -> V3 {
        let Some(beacon) = self.beacon(id) else {
            return [0.0; 3];
        };
        self.world(beacon.frame(id), arrival_base(beacon), t)
    }

    /// The legs from a frame to a beacon: warps within a system, through the portals between
    /// systems. Empty when there already, or no way there.
    pub fn route(&self, from: Frame, to: u16) -> Vec<Leg> {
        let Some(target) = self.beacon(to) else {
            return Vec::new();
        };
        if from == target.frame(to) {
            return Vec::new();
        }
        let here = self.system_of(from);
        let mut legs = Vec::new();
        let mut at = from;
        if here != target.system {
            let Some(gate) = PORTALS
                .iter()
                .position(|p| p.system == here && PORTALS[p.twin].system == target.system)
            else {
                return Vec::new();
            };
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
}

/// A leg of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    /// Ultra-boost to a beacon.
    Warp(u16),
    /// Through the portal whose beacon this is (the ship is at it).
    Jump(u16),
}

/// A moon from its planet, at `t`: on its circle, in the planet's tilted equator.
pub fn moon_offset(m: &Moon, t: f64) -> V3 {
    let phase = (m.distance * 1.0e-5).rem_euclid(std::f64::consts::TAU);
    let angle = phase + std::f64::consts::TAU * t / (m.period * 86_400.0);
    let flat = [m.distance * angle.cos(), 0.0, -m.distance * angle.sin()];
    tilted(flat, tilt(SOL, m.planet))
}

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

/// The point of a beacon's frame its arrivals gather round.
pub fn arrival_base(beacon: &Beacon) -> [f32; 3] {
    match beacon.anchor {
        Anchor::Station => [6.0, 150.0, -1_600.0],
        Anchor::Portal(_) => [0.0, 0.0, PORTAL_APPROACH],
        _ => [0.0; 3],
    }
}

/// Where a ship comes out of a warp to a beacon: around its arrival point, each ship at a place
/// of its own (from its id) so they do not stack.
pub fn arrival(beacon: &Beacon, ship: u64) -> [f32; 3] {
    let [x, y, z] = arrival_base(beacon);
    let h = ship.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let a = ((h >> 8) % 1000) as f32 / 1000.0 - 0.5;
    let b = ((h >> 24) % 1000) as f32 / 1000.0 - 0.5;
    match beacon.anchor {
        Anchor::Station => [x + a * 500.0, y + b * 160.0, z],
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
/// with the distance's logarithm), from 6 s to a minute.
pub fn warp_duration(distance: f64) -> f64 {
    let d = distance.max(1.0e6);
    (6.0 + 5.5 * (d / 1.0e6).log10()).clamp(6.0, 60.0)
}

/// How far along a warp a ship is, from 0 to 1, a share `u` of its duration in: speeding up as an
/// exponential, slowing down the same way to the end; gentle enough over the longest ways that the
/// distances are seen changing all along, not only in the middle.
pub fn warp_fraction(u: f64, distance: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    let k = (distance.max(1.0e3) / 200.0).ln().clamp(1.0, 11.0);
    let half = |v: f64| 0.5 * ((k * 2.0 * v).exp() - 1.0) / (k.exp() - 1.0);
    if u <= 0.5 {
        half(u)
    } else {
        1.0 - half(1.0 - u)
    }
}

/// A warp under way, as everyone computes it: from a place of a frame, to a beacon, from `start`
/// (universe clock) for `duration`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Warp {
    pub from: Frame,
    pub from_position: [f32; 3],
    pub to: u16,
    pub start: f64,
    pub duration: f64,
}

impl Nav {
    /// Where a ship warping is at `t`, around its system's star, and its way (a unit vector).
    pub fn warp_position(&self, warp: &Warp, t: f64) -> (V3, V3) {
        let a = self.world(warp.from, warp.from_position, t);
        let b = self.beacon_world(warp.to, t);
        let gap = orbit::sub(b, a);
        let d = orbit::length(gap);
        let u = (t - warp.start) / warp.duration.max(1e-6);
        let s = warp_fraction(u, d);
        (
            orbit::add(a, orbit::scale(gap, s)),
            normalize(gap, [0.0, 0.0, -1.0]),
        )
    }

    /// The distance a warp from there to a beacon covers, at `t`.
    pub fn warp_distance(&self, from: Frame, position: [f32; 3], to: u16, t: f64) -> f64 {
        orbit::length(orbit::sub(
            self.beacon_world(to, t),
            self.world(from, position, t),
        ))
    }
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

/// How long a moon takes round its planet by Kepler's law, seconds (to check the table).
pub fn kepler_period(planet_mass: f64, distance: f64) -> f64 {
    std::f64::consts::TAU * (distance.powi(3) / (G * planet_mass)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moons_go_round_as_kepler_says() {
        let sol = crate::sol::sol();
        for m in &MOONS {
            let mass = sol.planets[m.planet].mass;
            let days = kepler_period(mass, m.distance) / 86_400.0;
            assert!(
                (days / m.period.abs() - 1.0).abs() < 0.05,
                "{}: {days} days",
                m.en
            );
        }
    }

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
                let id = id as u16;
                let at = nav.beacon_world(id, t);
                let system = &nav.systems[beacon.system];
                assert!(
                    orbit::length(at) > system.star.radius * 5.0,
                    "{}",
                    beacon.en
                );
                let (center, radius) = match beacon.anchor {
                    Anchor::Planet(i) => {
                        (system.planet_state(i, t).position, system.planets[i].radius)
                    }
                    Anchor::Moon(i) => (nav.moon_position(i, t), MOONS[i].radius),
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
    fn warps_take_from_seconds_to_a_minute_and_go_smoothly() {
        assert!((warp_duration(1.0e5) - 6.0).abs() < 1e-9);
        let jupiter = warp_duration(6.0e11);
        assert!((30.0..45.0).contains(&jupiter), "{jupiter}");
        assert!(warp_duration(1.0e17) <= 60.0);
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
        // A hundredth of the way is behind before a third of the time is.
        assert!(warp_fraction(0.33, d) > 0.01);
        // And it ends gently: the last second is a small part of the way to a planet's size.
        let last = (1.0 - warp_fraction(1.0 - 1.0 / warp_duration(d), d)) * d;
        assert!(last < 1.0e7, "{last}");
    }

    #[test]
    fn a_warp_stops_anywhere() {
        let nav = Nav::new();
        let t = 4.0e6;
        let jupiter = nav.beacons.iter().position(|b| b.en == "Jupiter").unwrap() as u16;
        let out = [0.0, 100.0, -2_000.0];
        let d = nav.warp_distance(Frame::Station, out, jupiter, t);
        let warp = Warp {
            from: Frame::Station,
            from_position: out,
            to: jupiter,
            start: t,
            duration: warp_duration(d),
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
            .unwrap() as u16;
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
    fn a_warp_ends_at_its_beacon() {
        let nav = Nav::new();
        let jupiter = nav.beacons.iter().position(|b| b.en == "Jupiter").unwrap() as u16;
        let t = 1.0e6;
        let d = nav.warp_distance(Frame::Station, [0.0, 100.0, -2_000.0], jupiter, t);
        let warp = Warp {
            from: Frame::Station,
            from_position: [0.0, 100.0, -2_000.0],
            to: jupiter,
            start: t,
            duration: warp_duration(d),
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

    #[test]
    fn the_ring_lets_through_its_middle_only() {
        assert!(in_portal([0.0, 0.0, 0.0]));
        assert!(in_portal([5_000.0, -8_000.0, 1_000.0]));
        assert!(!in_portal([0.0, 0.0, 5_000.0]));
        assert!(!in_portal([PORTAL_RADIUS, 0.0, 0.0]));
    }
}
