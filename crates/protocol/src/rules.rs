//! The rules everyone plays by, players and bots alike, and the places they are about: where a
//! new arrival wakes, the hangar and its pads, the way out of it, the great asteroid that is mined
//! and how fast, how much a hold carries, how fast one walks and flies.
//!
//! The server checks every one of them, whoever is connected: a bot is a player that plays by
//! itself, through the same messages and within the same bounds (see `crates/bots`).
//!
//! Everything is in the station's frame: metres from its origin, the deck at y = 0, its up along
//! +y, the hangar's mouth toward -z.

/// Where a new arrival stands: at the hangar's entrance, the gate behind them, the ships and open
/// space ahead; and which way they face (radians about the station's up; 0 looks along -z, toward
/// the hangar's mouth).
pub const ARRIVAL: [f32; 3] = [6.0, 0.0, -78.0];
pub const ARRIVAL_HEADING: f32 = 0.0;

/// How far from its origin the station reaches, along each axis: its sister stations are of it.
pub const STATION_REACH: f32 = 30_000.0;

/// The hangar (the spaceport): its floor's corners (x, then z) and how high its roof is.
pub const HANGAR_X: (f32, f32) = (-110.0, 122.0);
pub const HANGAR_Z: (f32, f32) = (-210.0, -70.0);
pub const HANGAR_HEIGHT: f32 = 40.0;
/// The hangar's mouth, open on space: its whole far wall, at this z.
pub const MOUTH_Z: f32 = -210.0;

/// Whether a point is inside the hangar (where a hold is unloaded).
pub fn in_hangar(p: [f32; 3]) -> bool {
    (HANGAR_X.0..HANGAR_X.1).contains(&p[0])
        && (HANGAR_Z.0..HANGAR_Z.1).contains(&p[2])
        && (-2.0..HANGAR_HEIGHT).contains(&p[1])
}

/// The pads' columns (x) and rows (z): a ship waits on each, its nose toward the mouth.
pub const PAD_COLUMNS: [f32; 14] = [
    -84.0, -70.0, -56.0, -42.0, -28.0, -14.0, 0.0, 14.0, 28.0, 42.0, 56.0, 70.0, 84.0, 98.0,
];
pub const PAD_ROWS: [f32; 6] = [-115.0, -132.0, -149.0, -166.0, -183.0, -200.0];
/// How high a ship's core rests over its pad (its skids just clear of the deck).
pub const PAD_HEIGHT: f32 = 2.0;

/// The pads, nearest the entrance first (the first given out): where each ship's core rests.
pub fn pads() -> Vec<[f32; 3]> {
    let mut pads: Vec<[f32; 3]> = PAD_ROWS
        .iter()
        .flat_map(|&z| PAD_COLUMNS.iter().map(move |&x| [x, PAD_HEIGHT, z]))
        .collect();
    let walk = |p: &[f32; 3]| (p[0] + LANE_OFFSET - ENTRANCE[0]).abs() + (CROSS_LANE_Z - p[2]);
    pads.sort_by(|a, b| walk(a).total_cmp(&walk(b)));
    pads
}

/// The lane walked along to reach a pad (between its column and the next one), and the cross
/// lane at the far side of the entrance's esplanade, that leads to every lane.
pub const LANE_OFFSET: f32 = 7.0;
pub const CROSS_LANE_Z: f32 = -104.0;
/// The hangar's entrance, just in from the gate: every way of the station leads there.
pub const ENTRANCE: [f32; 3] = [7.0, 0.0, -75.0];

/// Where one stands to board the ship of a pad: beside it, on its lane.
pub fn boarding_spot(pad: [f32; 3]) -> [f32; 3] {
    [pad[0] + 5.5, 0.0, pad[2]]
}

/// The way on foot from the hangar's entrance to a pad's boarding spot: straight across the
/// esplanade, then the cross lane, then the pad's lane.
pub fn walk_to_pad(pad: [f32; 3]) -> Vec<[f32; 3]> {
    let lane = pad[0] + LANE_OFFSET;
    vec![
        ENTRANCE,
        [ENTRANCE[0], 0.0, CROSS_LANE_Z],
        [lane, 0.0, CROSS_LANE_Z],
        [lane, 0.0, pad[2]],
        boarding_spot(pad),
    ]
}

/// How high ships fly across the hangar, over the others on their pads.
pub const HANGAR_FLIGHT_HEIGHT: f32 = 22.0;
/// Out past the mouth, where the hangar's traffic is clear of it.
pub const OUTSIDE_Z: f32 = -240.0;

/// The way out of the hangar from a pad, as the launch flies it: up, then straight out of the
/// mouth. The way back is the same, the other way round.
pub fn launch_path(pad: [f32; 3]) -> Vec<[f32; 3]> {
    vec![
        [pad[0], HANGAR_FLIGHT_HEIGHT, pad[2]],
        [pad[0], HANGAR_FLIGHT_HEIGHT, OUTSIDE_Z],
    ]
}

/// From outside the mouth to the asteroid's neighbourhood: climbing over the arch of the habitat
/// ring that stands ahead (its rim rises to about 700 m at z = -900).
pub fn route_out(from_x: f32) -> Vec<[f32; 3]> {
    vec![[from_x * 0.5 + 3.0, 140.0, -330.0], [6.0, 1050.0, -700.0]]
}

/// The great asteroid, the first thing mined: its middle, and its mean radius. It floats high
/// above the causeway and the Nave, eight kilometres off the mouth, in sight from the hangar.
pub const ASTEROID_CENTER: [f32; 3] = [600.0, 2_900.0, -8_000.0];
pub const ASTEROID_RADIUS: f32 = 320.0;
/// Its surface rises this much above the mean radius at most.
pub const ASTEROID_RELIEF: f32 = 0.12;
/// A mining laser reaches this far beyond the highest ground.
pub const MINING_RANGE: f32 = 220.0;

/// Whether a ship's core there is near enough the asteroid to mine it.
pub fn within_mining_range(p: [f32; 3]) -> bool {
    distance(p, ASTEROID_CENTER) <= ASTEROID_RADIUS * (1.0 + ASTEROID_RELIEF) + MINING_RANGE
}

/// Ore a laser takes a second, and ore a ship's hold carries.
pub const MINING_RATE: f32 = 4.0;
pub const HOLD: u32 = 100;
/// Mining is told to the server this often; time beyond this between two is not counted.
pub const MINING_TICK: f32 = 0.5;
pub const MINING_GAP: f32 = 1.0;

/// The fastest one walks (running), and the fastest a ship flies, metres a second.
pub const MAX_WALK_SPEED: f32 = 8.0;
pub const MAX_SHIP_SPEED: f32 = 400.0;
/// What a report of where one is may be ahead of what those speeds allow: the network's jitter.
pub const WALK_SLACK: f32 = 3.0;
pub const SHIP_SLACK: f32 = 12.0;
pub const SPEED_TOLERANCE: f32 = 1.5;

/// Whether a move of `d` metres in `dt` seconds is within a speed.
pub fn within_speed(d: f32, dt: f32, speed: f32, slack: f32) -> bool {
    d <= speed * SPEED_TOLERANCE * dt.max(0.0) + slack
}

/// A ship's speeds: cruising, as long as one likes; boosting (Shift), up to [`MAX_SHIP_SPEED`],
/// only while its boost lasts, which empties in [`BOOST_SECONDS`] and fills again, more slowly,
/// while it does not boost. Faster than cruising by more than [`BOOSTING_ABOVE`] is boosting.
pub const CRUISE_SPEED: f32 = 120.0;
pub const BOOST_SECONDS: f32 = 6.0;
pub const BOOST_REFILL_SECONDS: f32 = 24.0;
pub const BOOSTING_ABOVE: f32 = 1.2;
/// The acceleration of a ship, cruising and boosting, and its braking, metres a second squared.
pub const CRUISE_ACCELERATION: f32 = 35.0;
pub const BOOST_ACCELERATION: f32 = 65.0;
pub const BRAKING: f32 = 140.0;
/// How long past an empty boost the server still lets a ship go fast: the time it takes to
/// brake, and the network's.
pub const BOOST_GRACE: f32 = 2.5;

/// A ship's boost: the seconds of it left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boost {
    pub left: f32,
}

impl Default for Boost {
    fn default() -> Self {
        Boost {
            left: BOOST_SECONDS,
        }
    }
}

impl Boost {
    /// `dt` seconds of flight, boosting or not.
    pub fn step(&mut self, boosting: bool, dt: f32) {
        let dt = dt.max(0.0);
        if boosting {
            // Owed no more than a little past the grace.
            self.left = (self.left - dt).max(-BOOST_GRACE - 1.0);
        } else {
            self.left = (self.left + dt * BOOST_SECONDS / BOOST_REFILL_SECONDS).min(BOOST_SECONDS);
        }
    }

    /// How full it is, from 0 to 1.
    pub fn share(&self) -> f32 {
        (self.left / BOOST_SECONDS).clamp(0.0, 1.0)
    }

    /// The server's check of a move of `d` metres in `dt` seconds outside a portal's pull: its
    /// boost spent if it was faster than cruising; whether it was within what the ship may do.
    pub fn check(&mut self, d: f32, dt: f32) -> bool {
        let dt = dt.max(1e-3);
        let boosting = d / dt > CRUISE_SPEED * BOOSTING_ABOVE;
        self.step(boosting, dt);
        let top = if self.left > -BOOST_GRACE {
            MAX_SHIP_SPEED
        } else {
            CRUISE_SPEED
        };
        within_speed(d, dt, top, SHIP_SLACK)
    }
}

/// What a ship must be flying at, at least, to go into ultra-boost (a warp), and how far from the
/// station's origin (its spaceport) it must be.
pub const WARP_SPEED: f32 = CRUISE_SPEED * 0.75;
pub const WARP_CLEARANCE: f32 = 1_200.0;

/// How near (from where one stands) a ship's core is reached to take its controls.
pub const BOARD_REACH: f32 = 7.5;

/// How far from a person's eyes a vein of ore in a cave can be taken out, metres.
pub const GATHER_REACH: f32 = 4.5;

pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pad_is_in_the_hangar_and_apart() {
        let pads = pads();
        assert_eq!(pads.len(), 84);
        for (i, a) in pads.iter().enumerate() {
            assert!(in_hangar(*a));
            // A ship is 11 m long and 8 m wide: room to spare round each.
            assert!(a[2] - 5.5 > MOUTH_Z && a[2] + 5.5 < CROSS_LANE_Z - 2.0);
            for b in &pads[i + 1..] {
                assert!((a[0] - b[0]).abs() >= 14.0 || (a[2] - b[2]).abs() >= 17.0);
            }
            // Its boarding spot within reach, and on its lane's side.
            assert!(distance(boarding_spot(*a), *a) < BOARD_REACH);
        }
    }

    #[test]
    fn the_ways_out_stay_clear() {
        for pad in pads() {
            let path = launch_path(pad);
            assert!(path.iter().all(|p| p[1] < HANGAR_HEIGHT - 6.0));
            assert!(path.last().unwrap()[2] < MOUTH_Z);
            let out = route_out(pad[0]);
            // Over the arch's rim before reaching it.
            assert!(out.last().unwrap()[1] > 900.0 && out.last().unwrap()[2] > -900.0);
            assert!(!within_mining_range(*out.last().unwrap()));
        }
    }

    #[test]
    fn a_boost_lasts_then_fills_again() {
        let mut boost = Boost::default();
        // Boosting at full speed for its seconds, and the grace: allowed.
        let mut t = 0.0;
        while t < BOOST_SECONDS + BOOST_GRACE - 0.2 {
            assert!(boost.check(MAX_SHIP_SPEED * 0.1, 0.1), "{t}");
            t += 0.1;
        }
        // Then not, until it fills again while cruising.
        for _ in 0..5 {
            boost.check(MAX_SHIP_SPEED * 0.1, 0.1);
        }
        assert!(!boost.check(MAX_SHIP_SPEED * 0.1, 0.1));
        for _ in 0..(BOOST_REFILL_SECONDS * 20.0) as usize {
            assert!(boost.check(CRUISE_SPEED * 0.1, 0.1));
        }
        assert!(boost.share() > 0.99);
    }

    #[test]
    fn speeds() {
        assert!(within_speed(8.0, 1.0, MAX_WALK_SPEED, WALK_SLACK));
        assert!(!within_speed(100.0, 1.0, MAX_WALK_SPEED, WALK_SLACK));
        assert!(within_speed(40.0, 0.1, MAX_SHIP_SPEED, SHIP_SLACK));
        assert!(!within_speed(2_000.0, 0.1, MAX_SHIP_SPEED, SHIP_SLACK));
    }
}
