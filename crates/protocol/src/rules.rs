//! The rules everyone plays by, players and bots alike, and the places they are about: where a
//! new arrival wakes, the hangar and its pads, the way out of it, the great asteroid that is mined
//! and how fast, how much a hold carries, how fast one walks and flies.
//!
//! The server checks every one of them, whoever is connected: a bot is a player that plays by
//! itself, through the same messages and within the same bounds (see `crates/bots`).
//!
//! Everything is in the station's frame: metres from its origin, the deck at y = 0, its up along
//! +y, the hangar's mouth toward -z.

/// Where a new arrival wakes, in their cabin, and which way they face (radians about the
/// station's up; 0 looks along -z, toward the hangar).
pub const ARRIVAL: [f32; 3] = [6.0, 0.0, 6.5];
pub const ARRIVAL_HEADING: f32 = 0.0;

/// The hangar (the spaceport): its floor's corners (x, then z) and how high its roof is.
pub const HANGAR_X: (f32, f32) = (-60.0, 72.0);
pub const HANGAR_Z: (f32, f32) = (-210.0, -110.0);
pub const HANGAR_HEIGHT: f32 = 32.0;
/// The hangar's mouth, open on space: its whole far wall, at this z.
pub const MOUTH_Z: f32 = -210.0;

/// Whether a point is inside the hangar (where a hold is unloaded).
pub fn in_hangar(p: [f32; 3]) -> bool {
    (HANGAR_X.0..HANGAR_X.1).contains(&p[0])
        && (HANGAR_Z.0..HANGAR_Z.1).contains(&p[2])
        && (-2.0..HANGAR_HEIGHT).contains(&p[1])
}

/// The pads' columns (x) and rows (z): a ship waits on each, its nose toward the mouth.
pub const PAD_COLUMNS: [f32; 8] = [-42.0, -28.0, -14.0, 0.0, 14.0, 28.0, 42.0, 56.0];
pub const PAD_ROWS: [f32; 5] = [-132.0, -149.0, -166.0, -183.0, -200.0];
/// How high a ship's core rests over its pad (its skids just clear of the deck).
pub const PAD_HEIGHT: f32 = 2.0;

/// The pads, nearest the gallery's end first (the first given out): where each ship's core rests.
pub fn pads() -> Vec<[f32; 3]> {
    let mut pads: Vec<[f32; 3]> = PAD_ROWS
        .iter()
        .flat_map(|&z| PAD_COLUMNS.iter().map(move |&x| [x, PAD_HEIGHT, z]))
        .collect();
    let walk = |p: &[f32; 3]| (p[0] + LANE_OFFSET - GALLERY_END[0]).abs() + (CROSS_LANE_Z - p[2]);
    pads.sort_by(|a, b| walk(a).total_cmp(&walk(b)));
    pads
}

/// The lane walked along to reach a pad (between its column and the next one), and the cross
/// lane at the hangar's entrance that leads to every lane.
pub const LANE_OFFSET: f32 = 7.0;
pub const CROSS_LANE_Z: f32 = -124.0;
/// Where the gallery opens into the hangar.
pub const GALLERY_END: [f32; 3] = [6.0, 0.0, -112.0];

/// Where one stands to board the ship of a pad: beside it, on its lane.
pub fn boarding_spot(pad: [f32; 3]) -> [f32; 3] {
    [pad[0] + 5.5, 0.0, pad[2]]
}

/// The way on foot from the cabin to a pad's boarding spot: straight along the deck's axis (x = 6:
/// cabin, corridor, promenade, gallery), then the cross lane, then the pad's lane.
pub fn walk_to_pad(pad: [f32; 3]) -> Vec<[f32; 3]> {
    let lane = pad[0] + LANE_OFFSET;
    vec![
        GALLERY_END,
        [GALLERY_END[0], 0.0, CROSS_LANE_Z],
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
    vec![
        [from_x * 0.5 + 3.0, 140.0, -330.0],
        [6.0, 1050.0, -700.0],
    ]
}

/// The great asteroid, the first thing mined: its middle, and its mean radius. It floats above the
/// causeway, kilometres off the mouth, in sight from the hangar.
pub const ASTEROID_CENTER: [f32; 3] = [6.0, 2000.0, -2600.0];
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

/// How near (from where one stands) a ship's core is reached to take its controls.
pub const BOARD_REACH: f32 = 7.5;

pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pad_is_in_the_hangar_and_apart() {
        let pads = pads();
        assert_eq!(pads.len(), 40);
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
    fn speeds() {
        assert!(within_speed(8.0, 1.0, MAX_WALK_SPEED, WALK_SLACK));
        assert!(!within_speed(100.0, 1.0, MAX_WALK_SPEED, WALK_SLACK));
        assert!(within_speed(40.0, 0.1, MAX_SHIP_SPEED, SHIP_SLACK));
        assert!(!within_speed(2_000.0, 0.1, MAX_SHIP_SPEED, SHIP_SLACK));
    }
}
