//! Space at real scale: positions in 64-bit floats, rendered around a floating origin.
//!
//! A star system spans billions of kilometres, far past what 32-bit floats can place to the
//! metre. So everything that moves through the system carries its true place in a [`WorldPos`]
//! (metres from the star, `f64`), and each frame the scene is rendered around the thing the camera
//! looks at, the [`Origin`]: its `Transform` is its place minus the origin's, small and precise
//! where it matters, and still right to a few kilometres a whole system away.
//!
//! Planets and stations are "on rails" ([`Rails`]): their Kepler orbits on the universe clock put
//! them at the same place on every machine. The probe is not: it falls freely under the gravity
//! of every [`Gravity`] source.

// Gravity, orbits and the way distances and speeds are written served the probe's flight; they
// stay for the ship's, which comes next.
#![allow(dead_code)]

use bevy::math::DVec3;
use bevy::prelude::*;
use mmo_protocol::orbit::{State, V3};

use crate::{Screen, Session};

pub struct SpacePlugin;

impl Plugin for SpacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Origin>()
            .init_resource::<Focus>()
            .init_resource::<Cosmos>()
            .add_systems(First, keep_time.after(bevy::time::TimeSystems))
            .configure_sets(Update, (Step::Rails, Step::Physics, Step::Late).chain())
            .add_systems(
                Update,
                ride_rails
                    .in_set(Step::Rails)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                place_around_origin
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The order of a frame: bodies on rails move first, then what falls freely among them, then
/// whatever reads where everything ended up.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum Step {
    Rails,
    Physics,
    Late,
}

/// Where something truly is: metres from the star.
#[derive(Component, Clone, Copy, Default, Debug)]
pub struct WorldPos(pub DVec3);

/// How fast it truly moves: metres per second, against the star.
#[derive(Component, Clone, Copy, Default, Debug)]
pub struct WorldVel(pub DVec3);

/// A body that pulls: its gravitational parameter (G times its mass) and its radius.
#[derive(Component, Clone, Copy, Debug)]
pub struct Gravity {
    pub mu: f64,
    pub radius: f64,
}

/// What puts a body where it is: a planet's orbit (by index in the system shown), a station's,
/// a moon's (by index in [`mmo_protocol::nav::Nav::moons`]), or a frame's: a beacon's, or a point of
/// open space (placed and turned).
#[derive(Component, Clone, Copy, Debug)]
pub enum Rails {
    Planet(usize),
    /// Everlasting Encounter, near the Sun–Earth L2 point.
    Station,
    Moon(usize),
    /// Another star of the system.
    Companion(usize),
    Frame(mmo_protocol::nav::Frame),
}

/// The cosmos as navigation knows it, and the star system drawn now (the one the player is in).
#[derive(Resource)]
pub struct Cosmos {
    pub nav: mmo_protocol::nav::Nav,
    pub shown: usize,
}

impl Default for Cosmos {
    fn default() -> Self {
        Cosmos {
            nav: mmo_protocol::nav::Nav::new(),
            shown: mmo_protocol::nav::SOL,
        }
    }
}

impl Cosmos {
    pub fn system(&self) -> &mmo_protocol::StarSystem {
        self.nav.system(self.shown)
    }

    /// The star that gives the system its light: the first, or the one going round it if the first
    /// is a black hole (by its index); none if nothing shines there.
    pub fn lit_by(&self) -> Option<(&mmo_protocol::Star, Option<usize>)> {
        use mmo_protocol::StarKind::{BlackHole, Shining};
        let system = self.system();
        if !matches!(system.star.kind, BlackHole { .. }) {
            return Some((&system.star, None));
        }
        let other = (system.companions.iter()).position(|c| c.star.kind == Shining)?;
        Some((&system.companions[other].star, Some(other)))
    }
}

/// The world position rendered at the scene's (0, 0, 0): where the camera looks.
#[derive(Resource, Default)]
pub struct Origin(pub DVec3);

/// What the origin follows: the entity the camera looks at this frame.
#[derive(Resource, Default)]
pub struct Focus(pub Option<Entity>);

pub fn dvec(v: V3) -> DVec3 {
    DVec3::from_array(v)
}

pub fn v3(v: DVec3) -> V3 {
    v.to_array()
}

pub fn state(position: DVec3, velocity: DVec3) -> State {
    State {
        position: v3(position),
        velocity: v3(velocity),
    }
}

/// The game's clock drops the time of long frames (the loading's, a hidden window's): the session
/// is said to have started that much earlier, so that the universe clock stays the server's.
fn keep_time(
    real: Res<Time<Real>>,
    game: Res<Time<Virtual>>,
    session: Option<ResMut<Session>>,
    mut dropped: Local<f64>,
) {
    let now = real.elapsed_secs_f64() - game.elapsed_secs_f64();
    if let Some(mut session) = session
        && now != *dropped
    {
        session.started -= now - *dropped;
    }
    *dropped = now;
}

impl Session {
    /// The universe clock now: the server's reading at the welcome, plus the time since.
    pub fn universe_time(&self, time: &Time) -> f64 {
        self.welcome.universe_time + (time.elapsed_secs_f64() - self.started)
    }
}

/// So near a planet, its small moons are followed at each frame, metres.
pub const ABOUT: f64 = 1.0e11;

fn ride_rails(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    focus: Res<Focus>,
    mut origin: ResMut<Origin>,
    mut bodies: Query<(
        &Rails,
        &mut WorldPos,
        Option<&mut WorldVel>,
        Option<&mut Transform>,
    )>,
    mut turn: Local<usize>,
) {
    let now = session.universe_time(&time);
    let system = cosmos.system();
    let planets: Vec<_> = (0..system.planets.len())
        .map(|i| system.planet_state(i, now).position)
        .collect();
    // A moon that is only a lump of rock, its planet far away, is placed now and then only: there
    // are hundreds of them.
    *turn = (*turn + 1) % 64;
    let moons = cosmos.nav.moons(cosmos.shown);
    let moon = |i: usize| {
        let m = moons.get(i)?;
        let planet = *planets.get(m.planet)?;
        let near = dvec(planet).distance(origin.0) < ABOUT;
        (m.round() || near || i % 64 == *turn).then(|| {
            let tilt = mmo_protocol::nav::tilt(cosmos.shown, m.planet);
            mmo_protocol::orbit::add(planet, m.offset(now, tilt))
        })
    };
    for (rails, mut position, velocity, transform) in &mut bodies {
        let (at, v) = match *rails {
            // (A planet of the system just left, until it is taken down.)
            Rails::Planet(index) if index >= system.planets.len() => continue,
            Rails::Planet(index) => {
                let state = system.planet_state(index, now);
                (state.position, state.velocity)
            }
            Rails::Station => {
                let state = mmo_protocol::sol::station_state(cosmos.nav.system(0), now);
                (state.position, state.velocity)
            }
            Rails::Moon(index) => match moon(index) {
                Some(at) => (at, [0.0; 3]),
                None => continue,
            },
            Rails::Companion(index) => {
                let state = cosmos.system().companion_state(index, now);
                (state.position, state.velocity)
            }
            Rails::Frame(frame) => {
                if let mmo_protocol::nav::Frame::Beacon(id) = frame
                    && let Some(b) = cosmos.nav.beacon(id)
                    && let mmo_protocol::nav::Anchor::Moon(i) = b.anchor
                    && b.system == cosmos.shown
                    && moon(i).is_none()
                {
                    continue;
                }
                let (at, turn) = cosmos.nav.frame_at(frame, now);
                if let Some(mut transform) = transform {
                    transform.rotation = dquat(turn);
                }
                (at, [0.0; 3])
            }
        };
        position.0 = dvec(at);
        if let Some(mut velocity) = velocity {
            velocity.0 = dvec(v);
        }
    }
    // The origin goes along at once: a planet runs a kilometre between two frames, and whatever
    // is measured from the view to a body this frame must have both at the same instant.
    if let Some((_, at, ..)) = focus.0.and_then(|e| bodies.get(e).ok()) {
        origin.0 = at.0;
    }
}

/// A double-precision turn from the protocol, for a transform.
pub fn dquat(q: mmo_protocol::nav::DQuat) -> Quat {
    Quat::from_xyzw(q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32).normalize()
}

/// The floating origin: the focus is rendered at zero, everything else around it.
pub fn place_around_origin(
    mut origin: ResMut<Origin>,
    focus: Res<Focus>,
    mut placed: Query<(&WorldPos, &mut Transform)>,
) {
    if let Some(at) = focus.0.and_then(|e| placed.get(e).ok()).map(|(p, _)| p.0) {
        origin.0 = at;
    }
    for (position, mut transform) in &mut placed {
        transform.translation = (position.0 - origin.0).as_vec3();
    }
}

/// The acceleration gravity gives at `at`: the pull of every source, none from inside a body.
pub fn gravity_at(at: DVec3, sources: impl Iterator<Item = (DVec3, Gravity)>) -> DVec3 {
    sources
        .map(|(center, body)| {
            let toward = center - at;
            let distance = toward.length().max(body.radius);
            toward * (body.mu / (distance * distance * distance))
        })
        .sum()
}

/// The nearest and farthest distances of an orbit from the body's centre, from a state relative
/// to it; no farthest when the orbit is open.
pub fn apsides(relative: &State, mu: f64) -> (f64, Option<f64>) {
    let r = dvec(relative.position);
    let v = dvec(relative.velocity);
    let h = r.cross(v);
    let e = (v.cross(h) / mu - r / r.length()).length();
    let a = 1.0 / (2.0 / r.length() - v.length_squared() / mu);
    if e < 1.0 && a > 0.0 {
        (a * (1.0 - e), Some(a * (1.0 + e)))
    } else {
        (h.length_squared() / mu / (1.0 + e), None)
    }
}

/// A distance as a person reads it: metres, kilometres, then astronomical units.
pub fn distance_text(metres: f64) -> String {
    let metres = metres.max(0.0);
    if metres < 10_000.0 {
        format!("{metres:.0} m")
    } else if metres < 1.0e9 {
        let km = (metres / 1_000.0).round() as u64;
        format!("{} km", thousands(km))
    } else if metres < 0.05 * mmo_protocol::nav::LIGHT_YEAR {
        let far = format!("{:.3}", metres / mmo_protocol::orbit::AU);
        format!("{} {}", decimal(far), crate::lang::t("AU", "UA"))
    } else {
        let ly = metres / mmo_protocol::nav::LIGHT_YEAR;
        let far = if ly < 100.0 {
            format!("{ly:.2}")
        } else {
            format!("{ly:.0}")
        };
        format!("{} {}", decimal(far), crate::lang::t("ly", "al"))
    }
}

/// The same to the kilometre, however far: what is still to go, seen running down.
pub fn distance_live(metres: f64) -> String {
    if metres < 10_000.0 {
        distance_text(metres)
    } else {
        format!("{} km", thousands((metres / 1_000.0).round() as u64))
    }
}

/// A number with so many decimals, as it is written in the player's language.
pub fn number(value: f64, decimals: usize) -> String {
    decimal(format!("{value:.decimals$}"))
}

/// A number as it is written in the player's language.
fn decimal(number: String) -> String {
    if crate::lang::french() {
        number.replace('.', ",")
    } else {
        number
    }
}

/// A speed on a dial: the number, and its unit apart.
pub fn speed_parts(metres_per_second: f64) -> (String, &'static str) {
    let v = metres_per_second.abs();
    if v < 1_000.0 {
        (format!("{v:.0}"), "M/S")
    } else if v < 1.0e5 {
        (decimal(format!("{:.1}", v / 1_000.0)), "KM/S")
    } else if v < 3.0e7 {
        (thousands((v / 1_000.0) as u64), "KM/S")
    } else {
        (
            decimal(format!("{:.1}", v / 299_792_458.0)),
            crate::lang::t("TIMES LIGHT SPEED", "FOIS LA LUMIÈRE"),
        )
    }
}

/// A speed: metres per second, kilometres per second, then fractions of light's.
pub fn speed_text(metres_per_second: f64) -> String {
    let v = metres_per_second.abs();
    if v < 1_000.0 {
        format!("{v:.1} m/s")
    } else if v < 3.0e7 {
        format!("{:.2} km/s", v / 1_000.0)
    } else {
        format!("{:.2} c", v / 299_792_458.0)
    }
}

/// A duration: seconds, minutes, hours, days.
pub fn duration_text(seconds: f64) -> String {
    let s = seconds.max(0.0);
    if s < 120.0 {
        format!("{s:.0} s")
    } else if s < 7_200.0 {
        format!("{:.0} min", s / 60.0)
    } else if s < 172_800.0 {
        format!(
            "{} h {:02} min",
            (s / 3_600.0) as u64,
            ((s % 3_600.0) / 60.0) as u64
        )
    } else {
        format!("{:.1} days", s / 86_400.0)
    }
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(if crate::lang::french() { ' ' } else { ',' });
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_read_well() {
        assert_eq!(distance_text(420.0), "420 m");
        assert!(matches!(
            distance_text(6_371_000.0).as_str(),
            "6,371 km" | "6 371 km"
        ));
        assert!(matches!(
            distance_text(1.495_978_707e11).as_str(),
            "1.000 AU" | "1,000 UA"
        ));
        assert!(matches!(
            distance_live(1.495_978_707e11).as_str(),
            "149,597,871 km" | "149 597 871 km"
        ));
        assert_eq!(speed_parts(42.4), ("42".to_string(), "M/S"));
        assert_eq!(speed_text(7_660.0), "7.66 km/s");
        assert_eq!(speed_text(299_792_458.0), "1.00 c");
        assert_eq!(duration_text(5_544.0), "92 min");
        assert_eq!(duration_text(10_000.0), "2 h 46 min");
    }

    #[test]
    fn a_circular_orbit_has_equal_apsides() {
        let mu: f64 = 3.986e14;
        let r = 7.0e6;
        let v = (mu / r).sqrt();
        let (low, high) = apsides(
            &state(DVec3::new(r, 0.0, 0.0), DVec3::new(0.0, 0.0, -v)),
            mu,
        );
        assert!((low - r).abs() < 1.0 && (high.unwrap() - r).abs() < 1.0);
        let (_, open) = apsides(
            &state(DVec3::new(r, 0.0, 0.0), DVec3::new(0.0, 0.0, -2.0 * v)),
            mu,
        );
        assert!(open.is_none());
    }

    #[test]
    fn gravity_pulls_toward_the_body() {
        let earth = Gravity {
            mu: 3.986e14,
            radius: 6.371e6,
        };
        let g = gravity_at(
            DVec3::new(6.371e6, 0.0, 0.0),
            std::iter::once((DVec3::ZERO, earth)),
        );
        assert!((g.x + 9.82).abs() < 0.01, "{g}");
    }
}
