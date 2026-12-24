//! The sights round Everlasting Encounter ([`mmo_protocol::sights`]) as they are seen, and what
//! one does there: found by going there, one after the other; gone round slowly by the autopilot,
//! for the pleasure of it; mined, for two of them; raced through, for the circuit.
//!
//! Each is made of great voxels (4 to 16 m) in the background, once a ship flown here is on its
//! way there, and dropped once left. Their pieces move: rings turn, whales swim, planets go round.

use std::collections::BTreeSet;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::ClientMessage;
use mmo_protocol::nav::{self, Anchor, Frame};
use mmo_protocol::procgen::Rng;
use mmo_protocol::sights::{CONTACTS, MEDALS, RING_RADIUS, RINGS, SIGHTS, WONDERS, rings};

use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::net::Connection;
use crate::ship::{Helmed, Ship};
use crate::space::Cosmos;
use crate::station::futurist::Paints;
use crate::system::Frames;
use crate::travel::{Autopilot, Passage};
use crate::ui::{self, ACCENT, BRIGHT, GO, SOFT, WARM};
use crate::voxel::{Finish, Grid, MeshQueue, hash};
use crate::{InGame, Screen, Session};

mod far;

pub struct SightsPlugin;

impl Plugin for SightsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Scene>()
            .init_resource::<Seen>()
            .init_resource::<Race>()
            .add_systems(OnEnter(Screen::Playing), (remember, spawn_card))
            .add_systems(
                Update,
                (settle, moving, discover, race, onward, card)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The sight a frame is of, by its index.
pub fn sight_of(frame: Frame) -> Option<usize> {
    let Frame::Beacon(id) = frame else {
        return None;
    };
    // (The sights' beacons go one after the other.)
    let i = id.checked_sub(beacon_of(0))? as usize;
    (i < SIGHTS.len()).then_some(i)
}

/// A sight's beacon.
pub fn beacon_of(sight: usize) -> u32 {
    static FIRST: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        nav::beacons()
            .iter()
            .position(|b| b.anchor == Anchor::Sight(0))
            .unwrap_or_default() as u32
    });
    *FIRST + sight as u32
}

/// What a ship does not fly through there: balls, in the sight's frame.
pub fn solid(sight: usize) -> Vec<(Vec3, f32)> {
    match sight {
        0 => vec![
            (v(-60.0, 0.0, 130.0), 130.0),
            (v(40.0, 20.0, -160.0), 130.0),
        ],
        1 => vec![(Vec3::ZERO, 90.0)],
        3 => vec![(Vec3::ZERO, GLOBE)],
        4 => vec![(Vec3::ZERO, 110.0)],
        5 => vec![(Vec3::ZERO, 560.0)],
        6 => vec![
            (v(0.0, -620.0, 0.0), 260.0),
            (v(0.0, -200.0, 0.0), 90.0),
            (v(0.0, 100.0, 0.0), 80.0),
            (v(0.0, 420.0, 0.0), 80.0),
        ],
        7 => (-9..=6)
            .map(|k| (v(0.0, k as f32 * 100.0, 0.0), 190.0))
            .collect(),
        8 => vec![(v(0.0, -60.0, 0.0), 780.0)],
        9 => vec![
            (v(0.0, -60.0, 0.0), 700.0),
            (v(0.0, 760.0, 0.0), 160.0),
            (v(0.0, -640.0, 0.0), 160.0),
        ],
        10 => vec![
            (v(0.0, -230.0, 0.0), 390.0),
            (v(0.0, 220.0, 0.0), 420.0),
            (v(520.0, -20.0, 0.0), 220.0),
        ],
        11 => vec![(v(-420.0, 0.0, 0.0), 330.0), (v(420.0, 0.0, 0.0), 330.0)],
        12 => vec![(Vec3::ZERO, 820.0)],
        13 => vec![(Vec3::ZERO, 330.0)],
        _ => Vec::new(),
    }
}

// ---- What they are made of ----

/// How a piece moves, as the universe's clock goes.
#[derive(Component, Clone, Copy)]
enum Motion {
    Still,
    /// Turning about an axis, radians a second.
    Spin(Vec3, f32),
    /// Going round the middle: how far, how high, how fast, from where on.
    Round {
        far: f32,
        high: f32,
        rate: f32,
        from: f32,
    },
    /// One part of a leviathan, `behind` its head by so many metres.
    Swim {
        whale: usize,
        behind: f32,
    },
    /// A lantern, rising and falling a little.
    Bob(f32),
    /// Swelling at each beat: every so many seconds, so much later than the first.
    Beat(f32, f32),
    /// Turned to whoever looks at it.
    Look,
}

type Make = Box<dyn FnOnce() -> Grid + Send + Sync>;

struct Piece {
    make: Make,
    at: Transform,
    motion: Motion,
}

fn piece(make: impl FnOnce() -> Grid + Send + Sync + 'static, at: Vec3, motion: Motion) -> Piece {
    Piece {
        make: Box::new(make),
        at: Transform::from_translation(at),
        motion,
    }
}

/// How far a point is from a rounded line between two others, of a radius at each end.
fn limb(c: Vec3, a: Vec3, b: Vec3, ra: f32, rb: f32) -> f32 {
    let way = b - a;
    let u = ((c - a).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
    c.distance(a + way * u) - (ra + (rb - ra) * u)
}

fn grid(scale: f32) -> (Grid, Paints) {
    let mut grid = Grid::with_origin(scale, Vec3::splat(-scale / 2.0)).with_region(4);
    let p = Paints::new(&mut grid);
    (grid, p)
}

/// How much of 0 to 1 a cell of side `size` was given.
fn patch(c: Vec3, size: f32, seed: u32) -> f32 {
    (hash((c / size).floor().as_ivec3(), seed) % 1_000) as f32 / 1_000.0
}

/// A soft noise of a place, about -1 to 1.
fn waves(c: Vec3, size: f32, seed: f32) -> f32 {
    let q = c / size;
    ((q.x + seed).sin() * (q.y * 1.3 - seed).cos()
        + (q.z * 1.1 + q.x * 0.7 + seed * 2.0).sin() * 0.7
        + (q.y * 1.7 + q.z * 0.9 - seed).cos() * 0.5)
        / 2.2
}

fn pieces(sight: usize, people: u64) -> Vec<Piece> {
    match sight {
        0 => wrecks(),
        1 => circuit(),
        2 => leviathans(),
        3 => world_tree(),
        4 => clock(),
        5 => comet(),
        6 => lighthouse(people),
        7 => colossus(),
        8 => far::assembly(),
        9 => far::citadel(),
        10 => far::brewery(),
        11 => far::choir(),
        12 => far::eye(),
        _ => far::garden(),
    }
}

/// A wreck: part of a great hull `long` metres from end to end, from one share of its length to
/// another, torn at its ends, holed, its decks showing.
fn wreck(long: f32, wide: f32, from: f32, to: f32, seed: u32) -> Grid {
    let (mut g, p) = grid(8.0);
    let rust = g.paint([0.16, 0.07, 0.035], Finish::Matte);
    let half = Vec3::new(wide * 1.25, wide, long / 2.0);
    let middle = (from + to) / 2.0 * long - long / 2.0;
    let lo = Vec3::new(-half.x, -half.y, from * long - long / 2.0 - middle);
    let hi = Vec3::new(half.x, half.y * 1.7, to * long - long / 2.0 - middle);
    g.shape(lo, hi, |c| {
        let z = c.z + middle;
        let along = z / half.z;
        // Torn, not cut.
        let torn = waves(c, 26.0, seed as f32) * 34.0 + 34.0;
        if (from > 0.0 && c.z - lo.z < torn) || (to < 1.0 && hi.z - c.z < torn) {
            return None;
        }
        let room = (1.0 - along.abs().powi(4)).max(0.0).sqrt();
        let (a, b) = (
            c.x / (half.x * room.max(0.05)),
            c.y / (half.y * room.max(0.05)),
        );
        let r = (a.powi(4) + b.powi(4)).sqrt().sqrt();
        // Its bridge, a tower over its back.
        let bridge = (0.55..0.78).contains(&along) && c.x.abs() < wide * 0.3 && c.y > 0.0;
        if r > 1.0 {
            return (bridge && c.y < half.y * (1.1 + along * 0.7)).then(|| {
                if ((c.y / 8.0) as i32) % 4 == 2 && patch(c, 8.0, seed) < 0.12 {
                    p.neon_amber
                } else {
                    p.steel
                }
            });
        }
        let hole = patch(c, 56.0, seed + 1) < 0.3 || waves(c, 60.0, seed as f32 + 4.0) > 0.42;
        let skin = r > 1.0 - 11.0 / wide;
        let rib = c.z.rem_euclid(48.0) < 8.0;
        if skin && !hole {
            return Some(if patch(c, 8.0, seed + 3) < 0.006 {
                p.red_light
            } else if patch(c, 32.0, seed + 5) < 0.28 {
                rust
            } else if c.z.rem_euclid(96.0) < 8.0 {
                p.dark_steel
            } else if b.abs() < 0.12 {
                p.pale
            } else {
                p.steel
            });
        }
        if rib && r > 0.8 {
            return Some(p.dark_steel);
        }
        // Its decks, and what it carried.
        if c.y.rem_euclid(40.0) < 8.0 && r < 0.9 && patch(c, 40.0, seed + 7) < 0.6 {
            return Some(if patch(c, 8.0, seed + 9) < 0.03 {
                p.window
            } else {
                p.graphite
            });
        }
        (patch(c, 24.0, seed + 11) < 0.05 && r < 0.8).then_some(p.neon_magenta)
    });
    g
}

fn wrecks() -> Vec<Piece> {
    let mut all = vec![
        // The greatest, broken in two.
        piece(
            || wreck(1_300.0, 120.0, 0.0, 0.52, 11),
            v(-60.0, 0.0, 130.0),
            Motion::Still,
        ),
        piece(
            || wreck(1_300.0, 120.0, 0.52, 1.0, 11),
            v(40.0, 20.0, -160.0),
            Motion::Still,
        ),
        piece(
            || wreck(900.0, 78.0, 0.2, 1.0, 23),
            v(820.0, 240.0, -380.0),
            Motion::Spin(v(0.2, 1.0, 0.1).normalize(), 0.004),
        ),
        piece(
            || wreck(760.0, 90.0, 0.0, 0.7, 37),
            v(-900.0, -260.0, -260.0),
            Motion::Spin(v(1.0, 0.3, 0.2).normalize(), 0.005),
        ),
    ];
    let turns = [
        (0.15, 0.9, 0.1),
        (-0.2, 1.35, -0.25),
        (0.4, -0.5, 0.5),
        (-0.5, 0.6, 1.2),
    ];
    for (piece, (x, y, z)) in all.iter_mut().zip(turns) {
        piece.at.rotation = Quat::from_euler(EulerRot::YXZ, y, x, z);
    }
    all
}

fn circuit() -> Vec<Piece> {
    // The rings' frames, dark: their light is apart, as it changes ([`Gate`]).
    let frame = || {
        let (mut g, p) = grid(4.0);
        let r = RING_RADIUS + 14.0;
        g.shape(Vec3::new(-r, -r, -10.0), Vec3::new(r, r, 10.0), |c| {
            let d = c.xy().length();
            let thick = if c.y.atan2(c.x).rem_euclid(TAU / 8.0) < 0.12 {
                13.0
            } else {
                9.0
            };
            (d > RING_RADIUS + 3.0 && d < RING_RADIUS + thick).then_some(if c.z.abs() > 6.0 {
                p.steel
            } else {
                p.carbon
            })
        });
        g
    };
    let mut all: Vec<Piece> = rings()
        .into_iter()
        .map(|(at, way)| {
            let mut piece = piece(frame, Vec3::from(at), Motion::Still);
            piece.at = piece.at.looking_to(Vec3::from(way), Vec3::Y);
            piece
        })
        .collect();
    // The stands, in the middle of the loop: a needle, its galleries lit.
    all.push(piece(
        || {
            let (mut g, p) = grid(4.0);
            g.shape(
                Vec3::new(-84.0, -220.0, -84.0),
                Vec3::new(84.0, 260.0, 84.0),
                |c| {
                    let d = c.xz().length();
                    let gallery = [(-60.0, 60.0), (0.0, 82.0), (60.0, 60.0)]
                        .iter()
                        .any(|(y, r): &(f32, f32)| (c.y - y).abs() < 11.0 && d < *r);
                    let needle = d < 16.0 * (1.0 - (c.y.abs() / 262.0).powi(2)).max(0.0) + 3.0;
                    if gallery {
                        let rim = d > 50.0 && (c.y.rem_euclid(20.0) - 10.0).abs() > 5.0;
                        Some(if rim && patch(c, 8.0, 3) < 0.6 {
                            p.window
                        } else {
                            p.panel
                        })
                    } else if needle {
                        Some(if c.y.rem_euclid(40.0) < 4.0 {
                            p.neon_cyan
                        } else {
                            p.pale
                        })
                    } else {
                        None
                    }
                },
            );
            g
        },
        Vec3::ZERO,
        Motion::Spin(Vec3::Y, 0.02),
    ));
    all
}

/// The leviathans: how far from the middle each swims, how high, how big (1: 650 m).
const WHALES: [(f32, f32, f32); 4] = [
    (620.0, 40.0, 1.0),
    (980.0, -260.0, 0.8),
    (440.0, 330.0, 0.55),
    (700.0, 130.0, 0.32),
];
const PARTS: usize = 6;

fn leviathans() -> Vec<Piece> {
    let mut all = Vec::new();
    for (whale, &(.., size)) in WHALES.iter().enumerate() {
        let long = 650.0 * size;
        for part in 0..PARTS {
            all.push(piece(
                move || leviathan(long, part, whale as u32),
                Vec3::ZERO,
                Motion::Swim {
                    whale,
                    behind: (part as f32 + 0.5) / PARTS as f32 * long,
                },
            ));
        }
    }
    all
}

/// One part of a leviathan, its head toward -z.
fn leviathan(long: f32, part: usize, seed: u32) -> Grid {
    let (mut g, p) = grid((long / 90.0).clamp(3.0, 7.0));
    let hide = g.paint([0.015, 0.035, 0.09], Finish::Polished);
    let back = g.paint([0.03, 0.07, 0.15], Finish::Polished);
    let belly = g.paint([0.32, 0.4, 0.5], Finish::Matte);
    let k = long / 650.0;
    let step = long / PARTS as f32;
    let start = part as f32 * step;
    let middle = start + step / 2.0;
    let wing = 290.0 * k;
    let light = [p.neon_cyan, p.neon_magenta, p.neon_green, p.neon_cyan][seed as usize % 4];
    // (Each goes a little into the next, for the bends.)
    let (lo, hi) = (-step / 2.0 - 9.0 * k, step / 2.0 + 9.0 * k);
    g.shape(
        Vec3::new(-wing, -95.0 * k, lo),
        Vec3::new(wing, 120.0 * k, hi),
        |c| {
            let u = ((c.z + middle) / long).clamp(0.0, 1.0);
            let r = (128.0 * (u + 0.015).sqrt() * (1.0 - u).powf(0.85) + 5.0) * k;
            let (x, y) = (c.x / 1.12, c.y / 0.82);
            let d = (x * x + y * y).sqrt() / r;
            if d <= 1.0 {
                let side = y / r;
                // Lines of light along its sides, spots on its back, its mouth, its eyes.
                let row = ((side - 0.12).abs() < 0.07 || (side + 0.22).abs() < 0.05) && u > 0.1;
                let eye = (u - 0.09).abs() < 0.013 && (side - 0.05).abs() < 0.14;
                return Some(if d > 0.72 && eye {
                    p.neon_amber
                } else if (d > 0.72 && row && ((c.z + middle) / (15.0 * k)).rem_euclid(1.0) < 0.55)
                    || (side > 0.55 && patch(c, 13.0 * k, seed) < 0.07)
                {
                    light
                } else if side < -0.42 {
                    if (c.x / (12.0 * k)).rem_euclid(1.0) < 0.25 {
                        hide
                    } else {
                        belly
                    }
                } else if side > 0.4 {
                    back
                } else {
                    hide
                });
            }
            let out = c.x.abs() / wing;
            // Its great fins, its tail, its ridge.
            let at = u * 650.0;
            let fin = (170.0 + out * 150.0..250.0 + out * 95.0).contains(&at)
                && (c.y / k + 28.0 + out * 40.0).abs() < 9.0 * (1.1 - out);
            let tail = (585.0 + out * 60.0..628.0 + out * 40.0).contains(&at)
                && out < 0.55
                && c.y.abs() < 7.0 * k;
            let ridge = c.x.abs() < 6.0 * k
                && c.y > 0.0
                && (330.0..470.0).contains(&at)
                && c.y < r * 0.82 + (at - 330.0) * 0.22 * k;
            let edge = fin && at < 178.0 + out * 150.0;
            (fin || tail || ridge).then_some(if edge { light } else { back })
        },
    );
    g
}

/// Where a leviathan's back is, `behind` its head: its place, and which way it goes.
fn swim(whale: usize, behind: f32, t: f32) -> Transform {
    let (far, high, size) = WHALES[whale];
    let at = |s: f32| {
        let a = s / far + whale as f32 * 1.9;
        // Its body bends as it goes, more to its tail.
        let wave = (s / (190.0 * size) + t * 0.12).sin() * (6.0 + behind * 0.05) * size;
        Vec3::new(
            far * a.cos(),
            high + 70.0 * (a * 2.0 + whale as f32).sin() + wave,
            far * a.sin(),
        )
    };
    let s = t * (16.0 + 5.0 * (1.0 - size)) - behind;
    Transform::from_translation(at(s)).looking_to(at(s + 6.0) - at(s - 6.0), Vec3::Y)
}

const GLOBE: f32 = 640.0;
/// The ground in the globe, and its top.
const SOIL: f32 = -300.0;

fn world_tree() -> Vec<Piece> {
    vec![
        // The globe: its ribs, few panes.
        piece(
            || {
                let (mut g, p) = grid(16.0);
                let gold = g.paint([0.75, 0.48, 0.14], Finish::Metal);
                let r = GLOBE;
                g.shape(Vec3::splat(-r), Vec3::splat(r), |c| {
                    let d = c.length();
                    if d > r || d < r - 16.0 {
                        return None;
                    }
                    let round = c.z.atan2(c.x).rem_euclid(TAU / 12.0) * c.xz().length();
                    let belt = [0.0, SOIL, 320.0]
                        .iter()
                        .any(|y: &f32| (c.y - y).abs() < 9.0);
                    if belt || round < 16.0 {
                        Some(gold)
                    } else if c.y < SOIL {
                        Some(if patch(c, 32.0, 5) < 0.12 {
                            p.window
                        } else {
                            p.plate2
                        })
                    } else {
                        (patch(c, 48.0, 9) < 0.045).then_some(p.glass_teal)
                    }
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        // The ground: meadows, a lake, stones.
        piece(
            || {
                let (mut g, p) = grid(8.0);
                let grass = g.paint([0.07, 0.24, 0.04], Finish::Matte);
                let meadow = g.paint([0.13, 0.33, 0.06], Finish::Matte);
                let flower = g.paint([0.8, 0.3, 0.45], Finish::Matte);
                let water = g.paint([0.02, 0.16, 0.24], Finish::Polished);
                let r = (GLOBE * GLOBE - SOIL * SOIL).sqrt() - 14.0;
                g.shape(
                    Vec3::new(-r, SOIL - 40.0, -r),
                    Vec3::new(r, SOIL + 70.0, r),
                    |c| {
                        let d = c.xz().length();
                        if d > r {
                            return None;
                        }
                        let hill = waves(c.with_y(0.0), 85.0, 2.0) * 22.0 + 40.0 * (1.0 - d / r);
                        let lake = c.xz().distance(Vec2::new(250.0, 170.0)) < 130.0;
                        let top = SOIL + if lake { 0.0 } else { hill.max(4.0) };
                        if c.y > top {
                            return None;
                        }
                        Some(if c.y < top - 8.0 {
                            p.soil
                        } else if lake {
                            water
                        } else if patch(c, 8.0, 3) < 0.05 {
                            flower
                        } else if waves(c, 40.0, 7.0) > 0.1 {
                            meadow
                        } else {
                            grass
                        })
                    },
                );
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        piece(tree, Vec3::ZERO, Motion::Still),
        // Its own sun, going round it, and the moon of its nights.
        piece(
            || lamp(26.0, [3.2, 2.4, 1.3]),
            Vec3::ZERO,
            round(470.0, 220.0, 0.05, 0.0),
        ),
        piece(
            || lamp(14.0, [1.0, 1.5, 2.6]),
            Vec3::ZERO,
            round(500.0, 120.0, 0.05, PI),
        ),
    ]
}

fn round(far: f32, high: f32, rate: f32, from: f32) -> Motion {
    Motion::Round {
        far,
        high,
        rate,
        from,
    }
}

/// A ball of light.
fn lamp(radius: f32, color: [f32; 3]) -> Grid {
    let (mut g, _) = grid((radius / 5.0).max(2.0));
    let glow = g.paint(color, Finish::Glow);
    g.shape(Vec3::splat(-radius), Vec3::splat(radius), |c| {
        (c.length() < radius).then_some(glow)
    });
    g
}

fn tree() -> Grid {
    let (mut g, p) = grid(8.0);
    let bark = g.paint([0.17, 0.1, 0.06], Finish::Matte);
    let leaves = [
        g.paint([0.08, 0.3, 0.05], Finish::Matte),
        g.paint([0.16, 0.42, 0.08], Finish::Matte),
        g.paint([0.32, 0.5, 0.1], Finish::Matte),
        g.paint([0.85, 0.38, 0.5], Finish::Matte),
    ];
    let mut rng = Rng::new(0x7EEE);
    let mut limbs = vec![
        (v(0.0, SOIL - 10.0, 0.0), v(14.0, -90.0, 8.0), 70.0, 44.0),
        (v(14.0, -90.0, 8.0), v(-6.0, 60.0, -10.0), 44.0, 34.0),
    ];
    for k in 0..7 {
        // Its roots.
        let a = k as f32 / 7.0 * TAU + 0.3;
        let to = v(a.cos() * 170.0, SOIL + 6.0, a.sin() * 170.0);
        limbs.push((v(0.0, SOIL + 70.0, 0.0), to, 30.0, 10.0));
    }
    let mut crowns = Vec::new();
    for k in 0..11 {
        let a = k as f32 * 2.4;
        let from = v(4.0, -60.0 + k as f32 * 12.0, 0.0);
        let far = rng.range(150.0, 300.0) * (1.0 - k as f32 * 0.045);
        let elbow = from
            + v(
                a.cos() * far * 0.55,
                rng.range(40.0, 90.0),
                a.sin() * far * 0.55,
            );
        let end = elbow
            + v(
                a.cos() * far * 0.5,
                rng.range(50.0, 130.0),
                a.sin() * far * 0.5,
            );
        limbs.push((from, elbow, 22.0, 14.0));
        limbs.push((elbow, end, 14.0, 8.0));
        crowns.push((end, rng.range(78.0, 118.0)));
        crowns.push((elbow + v(0.0, 50.0, 0.0), rng.range(58.0, 88.0)));
    }
    crowns.push((v(0.0, 260.0, 0.0), 150.0));
    for (i, (at, r)) in crowns.into_iter().enumerate() {
        let r3 = v(r, r * 0.68, r);
        g.shape(at - r3, at + r3, |c| {
            let d = ((c - at) / r3).length() + waves(c, 19.0, i as f32) * 0.16;
            if !(0.55..1.0).contains(&d) || patch(c, 8.0, 17) < 0.12 {
                return None;
            }
            let light = (c.y - at.y) / r3.y * 0.9 + patch(c, 8.0, 21) * 1.3;
            Some(if patch(c, 8.0, 29) < 0.012 {
                p.neon_amber
            } else if patch(c, 24.0, 31) < 0.09 {
                leaves[3]
            } else {
                leaves[(light.max(0.0) as usize).min(2)]
            })
        });
    }
    for (a, b, ra, rb) in limbs {
        let room = Vec3::splat(f32::max(ra, rb) + 8.0);
        g.shape(a.min(b) - room, a.max(b) + room, |c| {
            let rough = waves(c * v(1.0, 0.25, 1.0), 9.0, 1.0) * 4.0;
            (limb(c, a, b, ra, rb) < rough).then_some(if patch(c, 8.0, 41) < 0.004 {
                p.neon_green
            } else {
                bark
            })
        });
    }
    g
}

/// The clock's planets: their radius, how far, how fast they go round, their colour.
const PLANETS: [(f32, f32, f32, [f32; 3]); 8] = [
    (15.0, 175.0, 0.16, [0.4, 0.34, 0.3]),
    (24.0, 235.0, 0.12, [0.75, 0.58, 0.3]),
    (26.0, 305.0, 0.1, [0.05, 0.2, 0.55]),
    (20.0, 375.0, 0.082, [0.6, 0.18, 0.07]),
    (58.0, 505.0, 0.05, [0.62, 0.42, 0.28]),
    (48.0, 650.0, 0.038, [0.7, 0.6, 0.36]),
    (34.0, 785.0, 0.028, [0.3, 0.62, 0.68]),
    (33.0, 900.0, 0.022, [0.08, 0.16, 0.6]),
];

fn clock() -> Vec<Piece> {
    let mut all = vec![piece(
        || {
            let (mut g, p) = grid(8.0);
            let sun = g.paint([4.5, 2.6, 0.7], Finish::Glow);
            let gold = g.paint([0.8, 0.52, 0.16], Finish::Metal);
            g.shape(Vec3::splat(-110.0), Vec3::splat(110.0), |c| {
                let d = c.length();
                let cage = c.abs().min_element() < 5.0 && (100.0..110.0).contains(&d);
                if cage {
                    Some(gold)
                } else if d < 84.0 {
                    Some(if waves(c, 17.0, 3.0) > 0.45 {
                        p.neon_amber
                    } else {
                        sun
                    })
                } else {
                    None
                }
            });
            g
        },
        Vec3::ZERO,
        Motion::Spin(Vec3::Y, 0.03),
    )];
    // The great rings, one within the other, each about an axis of its own.
    let rings = [
        (1_140.0, 0.010, Vec3::new(1.0, 0.15, 0.0)),
        (1_060.0, -0.014, Vec3::new(0.2, 0.1, 1.0)),
        (985.0, 0.019, Vec3::new(0.75, 0.4, -0.7)),
    ];
    for (i, (radius, rate, axis)) in rings.into_iter().enumerate() {
        all.push(piece(
            move || {
                let (mut g, p) = grid(8.0);
                let gold = g.paint([0.8, 0.52, 0.16], Finish::Metal);
                let r = radius + 4.0;
                g.shape(Vec3::new(-r, -r, -24.0), Vec3::new(r, r, 24.0), |c| {
                    let d = c.xy().length();
                    if d > r || d < radius - 26.0 {
                        return None;
                    }
                    let a = c.y.atan2(c.x).rem_euclid(TAU);
                    let hour = a.rem_euclid(TAU / 12.0) * d;
                    let minute = a.rem_euclid(TAU / 60.0) * d;
                    Some(if hour < 26.0 {
                        [p.neon_amber, p.neon_cyan, p.light][i]
                    } else if c.z.abs() > 18.0 {
                        p.dark_steel
                    } else if minute < 9.0 {
                        p.white
                    } else {
                        gold
                    })
                });
                g
            },
            Vec3::ZERO,
            Motion::Spin(axis.normalize(), rate),
        ));
    }
    for (i, (r, far, rate, color)) in PLANETS.into_iter().enumerate() {
        all.push(piece(
            move || {
                let (mut g, p) = grid(4.0);
                let ground = g.paint(color, Finish::Matte);
                let other = g.paint(color.map(|v| (v * 1.5 + 0.03).min(0.95)), Finish::Matte);
                let gold = g.paint([0.8, 0.52, 0.16], Finish::Metal);
                let wide = if i == 5 { r * 2.0 } else { r };
                g.shape(Vec3::new(-wide, -r, -wide), Vec3::new(wide, r, wide), |c| {
                    let d = c.length();
                    if d < r {
                        // Bands for the giants, lands for the others.
                        let mark = if i > 3 {
                            (c.y / (r * 0.3)).rem_euclid(1.0) < 0.45
                        } else {
                            waves(c, r * 0.35, i as f32) > 0.15
                        };
                        return Some(match mark {
                            true if i == 2 => p.leaf2,
                            true => other,
                            false => ground,
                        });
                    }
                    let flat = c.xz().length();
                    (i == 5 && c.y.abs() < 3.0 && flat > r * 1.3 && flat < wide).then_some(gold)
                });
                g
            },
            Vec3::ZERO,
            round(far, 0.0, rate, i as f32 * 2.1),
        ));
    }
    // The rails they go along.
    all.push(piece(
        || {
            let (mut g, p) = grid(4.0);
            g.shape(
                Vec3::new(-904.0, -2.0, -904.0),
                Vec3::new(904.0, 2.0, 904.0),
                |c| {
                    let d = c.xz().length();
                    PLANETS
                        .iter()
                        .any(|(_, far, ..)| (d - far).abs() < 2.6)
                        .then_some(p.chrome)
                },
            );
            g
        },
        Vec3::ZERO,
        Motion::Still,
    ));
    all
}

fn comet() -> Vec<Piece> {
    let mut all = vec![piece(
        || {
            let (mut g, p) = grid(16.0);
            let ice = g.paint([0.5, 0.68, 0.8], Finish::Polished);
            let old = g.paint([0.2, 0.3, 0.4], Finish::Matte);
            let dust = g.paint([0.07, 0.07, 0.08], Finish::Matte);
            g.shape(Vec3::splat(-660.0), Vec3::splat(660.0), |c| {
                // Two lobes, as they are.
                let long = Vec3::new(c.x * 0.82, c.y * 1.12, c.z);
                let r = 520.0 + 90.0 * waves(c, 150.0, 5.0) + 26.0 * waves(c, 42.0, 9.0);
                let d = long.length();
                let crack = waves(c, 95.0, 1.0).abs() < 0.05;
                if d > r - if crack { 26.0 } else { 0.0 } || d < r - 90.0 {
                    return None;
                }
                Some(if crack {
                    p.neon_cyan
                } else if waves(c, 120.0, 8.0) > 0.3 {
                    dust
                } else if patch(c, 32.0, 4) < 0.35 {
                    old
                } else {
                    ice
                })
            });
            // Great crystals standing out of it.
            let mut rng = Rng::new(0x1CE);
            for _ in 0..26 {
                let way = v(
                    rng.range(-1.0, 1.0),
                    rng.range(-1.0, 1.0),
                    rng.range(-1.0, 1.0),
                )
                .normalize_or(Vec3::Y);
                let (a, b) = (way * 420.0, way * rng.range(590.0, 760.0));
                let room = Vec3::splat(40.0);
                let shard = if rng.unit() < 0.3 { p.glass_cyan } else { ice };
                g.shape(a.min(b) - room, a.max(b) + room, |c| {
                    (limb(c, a, b, 38.0, 2.0) < 0.0).then_some(shard)
                });
            }
            g
        },
        Vec3::ZERO,
        Motion::Spin(v(0.2, 1.0, 0.0).normalize(), 0.003),
    )];
    // Its tail: long veils blown away from it.
    for (k, (x, y)) in [(0.0, 0.0), (190.0, 90.0), (-210.0, 60.0), (60.0, -190.0)]
        .into_iter()
        .enumerate()
    {
        let mut veil = piece(
            move || {
                let (mut g, p) = grid(24.0);
                let paint = if k % 2 == 0 {
                    p.glass_cyan
                } else {
                    p.glass_teal
                };
                g.shape(v(-130.0, -130.0, 0.0), v(130.0, 130.0, 3_800.0), |c| {
                    let u = c.z / 3_800.0;
                    let r = 120.0 * (1.0 - u) + 12.0;
                    let on =
                        c.xy().length() < r && patch(c, 24.0, 60 + k as u32) < 0.10 * (1.0 - u);
                    on.then_some(paint)
                });
                g
            },
            v(x, y, 0.0),
            Motion::Still,
        );
        veil.at = veil
            .at
            .looking_to(v(-1.0 + x * 1e-3, -0.25 + y * 1e-3, 0.75), Vec3::Y);
        all.push(veil);
    }
    all
}

fn lighthouse(people: u64) -> Vec<Piece> {
    let mut all = vec![
        // Its rock, and its tower.
        piece(
            || {
                let (mut g, p) = grid(8.0);
                let stone = g.paint([0.2, 0.18, 0.17], Finish::Matte);
                g.shape(v(-290.0, -900.0, -290.0), v(290.0, -380.0, 290.0), |c| {
                    let u = (c.y + 900.0) / 480.0;
                    let r = 270.0 * u.clamp(0.0, 1.0).powf(0.7) + 34.0 * waves(c, 45.0, 2.0);
                    let top = -430.0 + 16.0 * waves(c.with_y(0.0), 50.0, 4.0);
                    (c.xz().length() < r && c.y < top).then_some(if c.y > top - 8.0 {
                        p.leaf2
                    } else {
                        stone
                    })
                });
                // The keeper's house, and those of who comes to remember.
                for k in 0..9 {
                    let a = k as f32 * 0.7 + 0.4;
                    let at = v(a.cos() * 165.0, -425.0, a.sin() * 165.0);
                    g.shape(at - v(16.0, 10.0, 16.0), at + v(16.0, 32.0, 16.0), |c| {
                        let up = c.y - at.y;
                        let roof = up > 16.0 && (c.x - at.x).abs() > 32.0 - up;
                        (!roof).then_some(if up > 16.0 {
                            p.plum
                        } else if patch(c, 8.0, k) < 0.3 {
                            p.neon_amber
                        } else {
                            p.white
                        })
                    });
                }
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        piece(
            || {
                let (mut g, p) = grid(8.0);
                let red = g.paint([0.5, 0.03, 0.03], Finish::Matte);
                g.shape(v(-96.0, -440.0, -96.0), v(96.0, 760.0, 96.0), |c| {
                    let d = c.xz().length();
                    let u = (c.y + 440.0) / 1_020.0;
                    if c.y > 580.0 {
                        // The lantern room, its columns, its dome.
                        let column = c.z.atan2(c.x).rem_euclid(TAU / 8.0) * d < 9.0;
                        let dome = v(c.x, (c.y - 676.0) * 1.1, c.z).length();
                        let floor = c.y < 592.0 && d < 92.0;
                        return if floor {
                            Some(p.dark_steel)
                        } else if c.y < 676.0 {
                            (column && (58.0..70.0).contains(&d)).then_some(p.chrome)
                        } else {
                            (dome < 74.0 || d < 5.0).then_some(p.dark_steel)
                        };
                    }
                    if d > 78.0 - 30.0 * u {
                        return None;
                    }
                    let turn = c.z.atan2(c.x) / TAU + c.y / 260.0;
                    let pane = c.y.rem_euclid(56.0) < 16.0
                        && c.z.atan2(c.x).rem_euclid(TAU / 6.0) * d < 10.0;
                    Some(if pane {
                        p.window
                    } else if turn.rem_euclid(1.0) < 0.5 {
                        p.white
                    } else {
                        red
                    })
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        piece(
            || lamp(36.0, [6.0, 4.6, 2.4]),
            v(0.0, 634.0, 0.0),
            Motion::Still,
        ),
    ];
    // A lantern for each who came: on a spiral round the tower.
    let count = people.clamp(24, 160);
    for k in 0..count {
        let u = k as f32 / count as f32;
        let a = u * TAU * 5.0;
        let far = 330.0 + 260.0 * u;
        let at = v(a.cos() * far, -330.0 + 900.0 * u, a.sin() * far);
        all.push(piece(
            || {
                let (mut g, p) = grid(3.0);
                let flame = g.paint([4.0, 1.9, 0.5], Finish::Glow);
                g.shape(Vec3::splat(-9.0), Vec3::splat(9.0), |c| {
                    let edge = c.abs().max_element();
                    (edge < 8.0).then_some(if c.y > 5.0 { p.bark } else { flame })
                });
                g
            },
            at,
            Motion::Bob(k as f32 * 1.7),
        ));
    }
    all
}

fn colossus() -> Vec<Piece> {
    let star = v(0.0, 1_010.0, 60.0);
    vec![
        piece(
            || {
                let (mut g, p) = grid(12.0);
                let marble = g.paint([0.62, 0.6, 0.56], Finish::Matte);
                let shade = g.paint([0.4, 0.38, 0.36], Finish::Matte);
                let gold = g.paint([0.8, 0.5, 0.14], Finish::Metal);
                // Facing +z, whence one comes: legs, hips, chest, neck, head, arms.
                let limbs = [
                    (v(-85.0, -900.0, 30.0), v(-80.0, -520.0, 40.0), 62.0, 74.0),
                    (v(-80.0, -520.0, 40.0), v(-60.0, -130.0, 0.0), 74.0, 104.0),
                    (v(95.0, -900.0, -50.0), v(80.0, -520.0, -10.0), 62.0, 74.0),
                    (v(80.0, -520.0, -10.0), v(60.0, -130.0, 0.0), 74.0, 104.0),
                    (v(0.0, -110.0, 0.0), v(0.0, 120.0, 5.0), 140.0, 128.0),
                    (v(0.0, 120.0, 5.0), v(0.0, 330.0, 0.0), 128.0, 168.0),
                    (v(-120.0, 390.0, 0.0), v(120.0, 390.0, 0.0), 84.0, 84.0),
                    (v(0.0, 420.0, 0.0), v(0.0, 560.0, 15.0), 56.0, 52.0),
                    (v(0.0, 580.0, 22.0), v(0.0, 660.0, 26.0), 78.0, 88.0),
                    (v(-190.0, 400.0, 0.0), v(-260.0, 640.0, 30.0), 64.0, 50.0),
                    (v(-260.0, 640.0, 30.0), v(-105.0, 890.0, 60.0), 50.0, 36.0),
                    (v(190.0, 400.0, 0.0), v(260.0, 640.0, 30.0), 64.0, 50.0),
                    (v(260.0, 640.0, 30.0), v(105.0, 890.0, 60.0), 50.0, 36.0),
                ];
                for (i, (a, b, ra, rb)) in limbs.into_iter().enumerate() {
                    let room = Vec3::splat(f32::max(ra, rb) + 12.0);
                    g.shape(a.min(b) - room, a.max(b) + room, |c| {
                        if limb(c, a, b, ra, rb) > 0.0 {
                            return None;
                        }
                        let seam = waves(c, 70.0, 6.0).abs() < 0.035;
                        let armour = matches!(i, 0 | 2 | 10 | 12) && c.y.rem_euclid(120.0) < 26.0;
                        Some(if seam {
                            p.neon_amber
                        } else if armour {
                            gold
                        } else if waves(c, 34.0, 2.0) > 0.5 {
                            shade
                        } else {
                            marble
                        })
                    });
                }
                // Its cloak, from its shoulders to its heels.
                g.shape(v(-330.0, -860.0, -240.0), v(330.0, 450.0, -20.0), |c| {
                    let u = (450.0 - c.y) / 1_310.0;
                    let wide = 170.0 + 150.0 * u;
                    let fold = (c.x / 26.0).sin() * 16.0 * (0.3 + u);
                    let at = -96.0 - 100.0 * u + fold + (c.x / wide).powi(2) * 70.0;
                    let on = c.x.abs() < wide && (c.z - at).abs() < 13.0;
                    let hem = u > 0.965 || c.x.abs() > wide - 16.0;
                    on.then_some(if hem { gold } else { p.deep_blue })
                });
                // Its crown, its eyes, its belt, its plinth.
                g.shape(v(-110.0, 690.0, -90.0), v(110.0, 800.0, 140.0), |c| {
                    let d = v(c.x, 0.0, c.z - 26.0).length();
                    let spike = (c.z - 26.0).atan2(c.x).rem_euclid(TAU / 9.0) * 90.0 < 30.0;
                    let top = if spike { 790.0 } else { 724.0 };
                    ((78.0..100.0).contains(&d) && c.y < top).then_some(gold)
                });
                for x in [-34.0, 34.0] {
                    g.fill(
                        v(x - 15.0, 628.0, 92.0),
                        v(x + 15.0, 646.0, 116.0),
                        p.neon_cyan,
                    );
                }
                g.shape(v(-150.0, -160.0, -150.0), v(150.0, -110.0, 150.0), |c| {
                    (134.0..152.0).contains(&c.xz().length()).then_some(gold)
                });
                g.shape(v(-300.0, -1_080.0, -260.0), v(300.0, -940.0, 260.0), |c| {
                    let step = ((c.y + 1_080.0) / 48.0).floor() * 36.0;
                    let edge = (300.0 - step - c.x.abs()).min(260.0 - step - c.z.abs());
                    (edge > 0.0).then_some(if edge < 14.0 && c.y.rem_euclid(48.0) > 34.0 {
                        p.neon_amber
                    } else {
                        p.plate2
                    })
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        piece(
            || lamp(92.0, [3.6, 3.9, 5.2]),
            star,
            Motion::Spin(Vec3::Y, 0.05),
        ),
        piece(
            || {
                let (mut g, p) = grid(6.0);
                g.shape(v(-170.0, -170.0, -9.0), v(170.0, 170.0, 9.0), |c| {
                    (154.0..168.0)
                        .contains(&c.xy().length())
                        .then_some(p.neon_cyan)
                });
                g
            },
            star,
            Motion::Spin(v(0.4, 1.0, 0.1).normalize(), 0.12),
        ),
    ]
}

// ---- Made and dropped ----

type Made = Vec<(Finish, Mesh)>;

/// The sight there now: its pieces still to make, those being made.
#[derive(Resource, Default)]
struct Scene {
    sight: Option<usize>,
    root: Option<Entity>,
    left: Vec<Piece>,
    making: Vec<(Task<Made>, Transform, Motion)>,
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A ring of the circuit, by its number.
#[derive(Component)]
struct Gate(usize);

/// The lighthouse's beams.
#[derive(Component)]
struct Beams;

/// At most so many pieces are made at once.
const AT_ONCE: usize = 2;

#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    mut scene: ResMut<Scene>,
    mut queue: ResMut<MeshQueue>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    session: Res<Session>,
    autopilot: Res<Autopilot>,
    frames: Res<Frames>,
    flown: Query<&Ship, With<Helmed>>,
) {
    let scene = &mut *scene;
    let wanted = flown.single().ok().and_then(|ship| {
        let going = ship.warp.map(|w| Frame::Beacon(w.to));
        let asked = autopilot
            .engaged()
            .then_some(autopilot.target)
            .flatten()
            .map(Frame::Beacon);
        let first = match going {
            Some(to) => Some(to),
            None => sight_of(ship.frame).map(|_| ship.frame).or(asked),
        };
        first.and_then(sight_of)
    });
    let there = wanted.and_then(|i| frames.beacons.get(&beacon_of(i)).copied());
    // (Taken down with its frame when the system shown changes.)
    let lost = scene.root.is_some_and(|r| commands.get_entity(r).is_err());
    if scene.sight != wanted || lost {
        if let Some(root) = scene.root.take()
            && let Ok(mut root) = commands.get_entity(root)
        {
            root.despawn();
        }
        *scene = Scene::default();
    }
    let (Some(sight), Some(frame)) = (wanted, there) else {
        return;
    };
    if scene.sight.is_none() {
        scene.sight = wanted;
        scene.left = pieces(sight, session.welcome.players);
        scene.left.reverse();
        let root = commands
            .spawn((
                InGame,
                Transform::default(),
                Visibility::default(),
                ChildOf(frame),
            ))
            .id();
        scene.root = Some(root);
        commands.entity(root).with_children(|root| {
            light_up(root, sight, &mut meshes, &mut materials);
        });
    }
    while scene.making.len() < AT_ONCE
        && let Some(Piece { make, at, motion }) = scene.left.pop()
    {
        let task = AsyncComputeTaskPool::get().spawn(async move { make().meshes() });
        scene.making.push((task, at, motion));
    }
    let Some(root) = scene.root else {
        return;
    };
    scene.making.retain_mut(|(task, at, motion)| {
        let Some(made) = block_on(future::poll_once(task)) else {
            return true;
        };
        let holder = commands
            .spawn((
                *at,
                *motion,
                Resting(*at),
                Visibility::default(),
                ChildOf(root),
            ))
            .id();
        for (finish, mesh) in made {
            queue.show(holder, finish, mesh);
        }
        false
    });
}

/// Where a piece is when nothing moves it.
#[derive(Component)]
struct Resting(Transform);

/// The floodlights of a sight, what drifts round it, and what is not made of voxels.
fn light_up(
    root: &mut ChildSpawnerCommands,
    sight: usize,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let far = SIGHTS[sight].stand;
    let tint = [
        (Color::srgb(1.0, 0.72, 0.5), Color::srgb(0.4, 0.55, 1.0)),
        (Color::srgb(0.8, 0.9, 1.0), Color::srgb(1.0, 0.6, 0.9)),
        (Color::srgb(0.45, 0.75, 1.0), Color::srgb(0.6, 0.4, 1.0)),
        (Color::srgb(1.0, 0.93, 0.78), Color::srgb(0.6, 0.8, 1.0)),
        (Color::srgb(1.0, 0.86, 0.62), Color::srgb(0.5, 0.65, 1.0)),
        (Color::srgb(0.8, 0.93, 1.0), Color::srgb(0.35, 0.6, 1.0)),
        (Color::srgb(1.0, 0.8, 0.55), Color::srgb(0.45, 0.55, 1.0)),
        (Color::srgb(1.0, 0.9, 0.76), Color::srgb(0.45, 0.6, 1.0)),
        (Color::srgb(1.0, 0.96, 0.9), Color::srgb(0.4, 0.62, 1.0)),
        (Color::srgb(1.0, 0.8, 0.7), Color::srgb(1.0, 0.2, 0.14)),
        (Color::srgb(1.0, 0.85, 0.6), Color::srgb(1.0, 0.45, 0.75)),
        (Color::srgb(0.6, 0.85, 1.0), Color::srgb(0.9, 0.45, 1.0)),
        (Color::srgb(1.0, 0.8, 0.5), Color::srgb(1.0, 0.5, 0.2)),
        (Color::srgb(0.6, 1.0, 0.75), Color::srgb(1.0, 0.5, 0.8)),
    ][sight % 14];
    let power = 6.0e10 * (far / 1_500.0).powi(2);
    for (way, color, share) in [
        (Vec3::new(0.7, 0.75, 1.0), tint.0, 1.0),
        (Vec3::new(-0.8, -0.3, -0.9), tint.1, 0.55),
    ] {
        root.spawn((
            PointLight {
                color,
                intensity: power * share,
                range: far * 3.0,
                radius: 40.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(way * far * 0.8),
        ));
    }
    // What drifts there: scraps of hulls, shards of ice.
    let drift = match sight {
        0 => Some(([0.16, 0.15, 0.15], 130, 1_700.0, 26.0)),
        5 => Some(([0.5, 0.66, 0.78], 150, 1_900.0, 44.0)),
        13 => Some(([0.12, 0.09, 0.07], 90, 1_700.0, 18.0)),
        _ => None,
    };
    if let Some((color, count, reach, size)) = drift {
        let mesh = meshes.add(crate::blocks::ball(1.0, 5, 0.4).mesh());
        let material = materials.add(StandardMaterial {
            base_color: Color::linear_rgb(color[0], color[1], color[2]),
            perceptual_roughness: 0.6,
            ..default()
        });
        let mut rng = Rng::new(0xD21F + sight as u64);
        for _ in 0..count {
            let way = Vec3::new(
                rng.range(-1.0, 1.0),
                rng.range(-0.45, 0.45),
                rng.range(-1.0, 1.0),
            )
            .normalize_or(Vec3::X);
            let big = rng.unit().powi(3) * size + 3.0;
            root.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(way * rng.range(reach * 0.35, reach))
                    .with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU)))
                    .with_scale(Vec3::new(big, big * rng.range(0.3, 0.9), big * 1.3)),
                bevy::light::NotShadowCaster,
            ));
        }
    }
    if sight == 1 {
        let ring = meshes.add(Torus::new(RING_RADIUS, RING_RADIUS + 3.5));
        for (i, (at, way)) in rings().into_iter().enumerate() {
            root.spawn((
                Gate(i),
                Mesh3d(ring.clone()),
                MeshMaterial3d(materials.add(StandardMaterial {
                    unlit: true,
                    ..default()
                })),
                // (A torus lies flat: stood up across the way.)
                Transform::from_translation(Vec3::from(at)).with_rotation(
                    Transform::default()
                        .looking_to(Vec3::from(way), Vec3::Y)
                        .rotation
                        * Quat::from_rotation_x(PI / 2.0),
                ),
                bevy::light::NotShadowCaster,
            ));
        }
    }
    if sight == 6 {
        let cone = meshes.add(Cone::new(190.0, 3_200.0).mesh().resolution(24));
        let material = materials.add(StandardMaterial {
            base_color: Color::linear_rgba(1.0, 0.75, 0.4, 0.05),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        root.spawn((
            Beams,
            Transform::from_xyz(0.0, 634.0, 0.0),
            Visibility::default(),
        ))
        .with_children(|beams| {
            for side in [1.0f32, -1.0] {
                beams.spawn((
                    Mesh3d(cone.clone()),
                    MeshMaterial3d(material.clone()),
                    // Its point at the lamp.
                    Transform::from_xyz(side * 1_600.0, 0.0, 0.0)
                        .with_rotation(Quat::from_rotation_z(side * PI / 2.0)),
                    bevy::light::NotShadowCaster,
                ));
            }
        });
    }
}

#[allow(clippy::type_complexity)]
fn moving(
    time: Res<Time>,
    session: Res<Session>,
    mut parts: Query<(&Motion, &Resting, &mut Transform), Without<Beams>>,
    mut beams: Query<&mut Transform, With<Beams>>,
    flown: Query<&Transform, (With<Helmed>, Without<Motion>, Without<Beams>)>,
) {
    if parts.is_empty() && beams.is_empty() {
        return;
    }
    let eye = flown.single().ok().map(|at| at.translation);
    // (The same for everyone; within what a float holds well.)
    let t = (session.universe_time(&time) % 40_000.0) as f32;
    for (motion, rest, mut at) in &mut parts {
        *at = match *motion {
            Motion::Still => continue,
            Motion::Spin(axis, rate) => Transform {
                rotation: Quat::from_axis_angle(axis, (t * rate) % TAU) * rest.0.rotation,
                ..rest.0
            },
            Motion::Round {
                far,
                high,
                rate,
                from,
            } => {
                let a = (t * rate + from) % TAU;
                Transform::from_xyz(far * a.cos(), high, far * a.sin())
                    .with_rotation(Quat::from_rotation_y((t * 0.1) % TAU))
            }
            Motion::Swim { whale, behind } => swim(whale, behind, t),
            Motion::Bob(phase) => Transform {
                translation: rest.0.translation
                    + Vec3::Y * 14.0 * (t * 0.35 + phase).sin()
                    + Vec3::X * 6.0 * (t * 0.21 + phase * 2.0).sin(),
                ..rest.0
            },
            Motion::Beat(every, late) => {
                let since = (t - late).rem_euclid(every) / every;
                let swell = (-since * 7.0).exp() * 0.09;
                rest.0
                    .with_scale(Vec3::new(1.0 + swell, 1.0 + swell * 0.4, 1.0 + swell))
            }
            Motion::Look => match eye {
                // (Its +z to the ship: where its pupil is.)
                Some(eye) if eye.length() > 1.0 => rest.0.looking_to(-eye, Vec3::Y),
                _ => rest.0,
            },
        };
    }
    for mut at in &mut beams {
        at.rotation = Quat::from_rotation_y((t * 0.35) % TAU);
    }
}

// ---- Found, gone round, raced ----

/// The sights the player has been to, and their best medal (0: gold).
#[derive(Resource, Default)]
pub struct Seen {
    pub all: BTreeSet<usize>,
    pub medal: Option<usize>,
    /// How long one has been at a sight not seen yet, seconds.
    since: f32,
}

impl Seen {
    /// How many of the wonders round the station.
    pub fn wonders(&self) -> usize {
        self.all.iter().filter(|i| **i < WONDERS).count()
    }
}

const RACE: [&str; 3] = ["race-gold", "race-silver", "race-bronze"];

pub fn medal_name(medal: usize) -> &'static str {
    [
        t("Gold", "Or"),
        t("Silver", "Argent"),
        t("Bronze", "Bronze"),
    ][medal.min(2)]
}

fn remember(session: Res<Session>, mut seen: ResMut<Seen>, mut race: ResMut<Race>) {
    let done = |id: &str| session.welcome.quests_done.iter().any(|q| q == id);
    *seen = Seen {
        all: (0..SIGHTS.len()).filter(|i| done(SIGHTS[*i].id)).collect(),
        medal: RACE.iter().position(|id| done(id)),
        since: 0.0,
    };
    *race = Race::default();
}

/// Where the ship flown is, at a sight: which, and its place there.
fn at_sight(flown: &Query<(&Ship, &Transform), With<Helmed>>) -> Option<(usize, Vec3)> {
    let (ship, at) = flown.single().ok()?;
    if ship.warp.is_some() {
        return None;
    }
    let sight = sight_of(ship.frame)?;
    Some((sight, at.translation))
}

fn discover(
    time: Res<Time>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    connection: Option<Res<Connection>>,
    mut seen: ResMut<Seen>,
    mut toasts: ResMut<Toasts>,
) {
    let new = at_sight(&flown)
        .filter(|(i, at)| !seen.all.contains(i) && at.length() < SIGHTS[*i].stand * 1.8);
    let Some((sight, _)) = new else {
        if seen.since != 0.0 {
            seen.since = 0.0;
        }
        return;
    };
    seen.since += time.delta_secs();
    if seen.since < 2.0 {
        return;
    }
    seen.since = 0.0;
    seen.all.insert(sight);
    if let Some(connection) = &connection {
        connection.send(ClientMessage::QuestDone {
            quest: SIGHTS[sight].id.to_string(),
        });
    }
    toasts.say(Toast {
        icon: ui::Icon::Star,
        kicker: if sight < WONDERS {
            t("WONDER DISCOVERED", "MERVEILLE DÉCOUVERTE")
        } else if sight < CONTACTS {
            t("SEAT OF A POWER", "SIÈGE D'UNE PUISSANCE")
        } else {
            t("YOU ARE NOT ALONE", "VOUS N'ÊTES PAS SEUL")
        },
        title: if sight < WONDERS {
            format!(
                "{}  ·  {}/{WONDERS}",
                SIGHTS[sight].name(french()),
                seen.wonders()
            )
        } else {
            SIGHTS[sight].name(french()).to_string()
        },
        color: ACCENT,
    });
}

/// The race under way: the next ring, since when, the last time done.
#[derive(Resource, Default)]
struct Race {
    next: usize,
    since: Option<f64>,
    last: Option<f32>,
    was: Option<Vec3>,
}

/// After so long, it is given up, seconds.
const TOO_LONG: f64 = 240.0;

/// Whether one went through a ring, going from one place to another.
fn through(ring: ([f32; 3], [f32; 3]), from: Vec3, to: Vec3) -> bool {
    let (middle, way) = (Vec3::from(ring.0), Vec3::from(ring.1));
    let (a, b) = ((from - middle).dot(way), (to - middle).dot(way));
    if (a < 0.0) == (b < 0.0) {
        return false;
    }
    let on = from.lerp(to, a / (a - b));
    on.distance(middle) < RING_RADIUS + 2.0
}

#[allow(clippy::too_many_arguments)]
fn race(
    time: Res<Time>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    connection: Option<Res<Connection>>,
    mut race: ResMut<Race>,
    mut seen: ResMut<Seen>,
    mut toasts: ResMut<Toasts>,
    gates: Query<(&Gate, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut shown: Local<Option<(usize, bool)>>,
) {
    let now = time.elapsed_secs_f64();
    let here = at_sight(&flown).filter(|(i, _)| *i == 1).map(|(_, at)| at);
    let Some(here) = here else {
        if race.was.is_some() {
            *race = Race::default();
        }
        *shown = None;
        return;
    };
    let was = race.was.replace(here).unwrap_or(here);
    let rings = rings();
    if race.since.is_some_and(|s| now - s > TOO_LONG) {
        race.since = None;
        race.next = 0;
    }
    // (Through the first again: from the start.)
    if through(rings[0], was, here) && race.next < RINGS {
        race.since = Some(now);
        race.next = 1;
    } else if race.since.is_some() && through(rings[race.next], was, here) {
        race.next += 1;
        if race.next == RINGS {
            let took = (now - race.since.take().unwrap_or(now)) as f32;
            race.next = 0;
            race.last = Some(took);
            let medal = MEDALS.iter().position(|m| took <= *m);
            if let Some(medal) = medal
                && seen.medal.is_none_or(|best| medal < best)
            {
                seen.medal = Some(medal);
                if let Some(connection) = &connection {
                    connection.send(ClientMessage::QuestDone {
                        quest: RACE[medal].to_string(),
                    });
                }
            }
            toasts.say(Toast {
                icon: ui::Icon::Star,
                kicker: t("CIRCUIT DONE", "CIRCUIT BOUCLÉ"),
                title: match medal {
                    Some(m) => format!("{took:.1} s  ·  {}", medal_name(m)),
                    None => format!("{took:.1} s"),
                },
                color: if medal.is_some() { WARM } else { GO },
            });
        }
    }
    // The next one stands out, those done are green.
    let state = (race.next, race.since.is_some());
    if *shown == Some(state) || gates.is_empty() {
        return;
    }
    *shown = Some(state);
    for (gate, material) in &gates {
        let color = if gate.0 == race.next {
            [5.0, 2.2, 0.3]
        } else if gate.0 < race.next {
            [0.1, 0.9, 0.3]
        } else {
            [0.15, 0.7, 1.1]
        };
        if let Some(mut material) = materials.get_mut(&material.0) {
            material.base_color = Color::linear_rgb(color[0], color[1], color[2]);
        }
    }
}

/// The sight to go to next: the first not seen yet after this one, else simply the next.
fn next_sight(seen: &BTreeSet<usize>, here: Option<usize>) -> usize {
    let n = WONDERS;
    let from = here.map_or(0, |i| i + 1);
    (0..n)
        .map(|k| (from + k) % n)
        .find(|i| !seen.contains(i) && Some(*i) != here)
        .unwrap_or(from % n)
}

/// G: on to the next sight, in autopilot, from any of them or while they are followed.
#[allow(clippy::too_many_arguments)]
fn onward(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    cosmos: Res<Cosmos>,
    passage: Res<Passage>,
    seen: Res<Seen>,
    journal: Option<Res<crate::journal::Journal>>,
    mut autopilot: ResMut<Autopilot>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
) {
    if !keys.just_pressed(KeyCode::KeyG) {
        return;
    }
    let Ok((ship, at)) = flown.single() else {
        return;
    };
    let here = sight_of(ship.frame);
    let followed = journal.is_some_and(|j| j.followed == Some(crate::journal::WONDERS));
    if (here.is_none() && !followed) || ship.warp.is_some() || cosmos.shown != nav::SOL {
        return;
    }
    let to = beacon_of(next_sight(&seen.all, here));
    let now = time.elapsed_secs_f64();
    crate::travel::set_off(
        &mut autopilot,
        &cosmos,
        &passage,
        to,
        Some((ship, at)),
        ship.frame,
        now,
    );
}

// ---- What is said of it ----

#[derive(Component)]
struct Card;

#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Kicker,
    Title,
    Story,
    Race,
    Next,
}

fn spawn_card(mut commands: Commands) {
    commands
        .spawn((
            InGame,
            Card,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                top: Val::Px(if crate::touch::on() { 60.0 } else { 150.0 }),
                width: Val::Px(320.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..ui::panel(UiRect::all(Val::Px(12.0)))
            },
            ui::veil(ACCENT),
        ))
        .with_children(|card| {
            card.spawn((Line::Kicker, ui::kicker("", ACCENT)));
            card.spawn((Line::Title, ui::label("", 19.0, 700, BRIGHT)));
            card.spawn((Line::Story, ui::label("", 13.0, 400, SOFT)));
            card.spawn((Line::Race, ui::label("", 15.0, 700, WARM)));
            card.spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    margin: UiRect::top(Val::Px(4.0)),
                    ..default()
                },
                children![(Line::Next, ui::label("", 13.0, 600, BRIGHT)),],
            ));
        });
}

#[allow(clippy::too_many_arguments)]
fn card(
    time: Res<Time>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    seen: Res<Seen>,
    race: Res<Race>,
    places: Res<crate::travel::NavPanel>,
    journal: Option<Res<crate::journal::Journal>>,
    mut cards: Query<&mut Visibility, With<Card>>,
    mut lines: Query<(&Line, &mut Text, &mut Node)>,
) {
    let Ok(mut visible) = cards.single_mut() else {
        return;
    };
    let here = at_sight(&flown).filter(|_| !places.open && journal.is_none_or(|j| !j.open));
    visible.set_if_neq(ui::shown(here.is_some()));
    let Some((sight, _)) = here else {
        return;
    };
    let about = &SIGHTS[sight];
    let next = &SIGHTS[next_sight(&seen.all, Some(sight))];
    for (line, mut text, mut node) in &mut lines {
        let said = match line {
            Line::Kicker if sight < WONDERS => format!(
                "{} {}/{WONDERS}",
                t("WONDERS", "MERVEILLES"),
                seen.wonders()
            ),
            Line::Kicker => mmo_protocol::powers::power_of(about.system()).map_or_else(
                || t("CONTACT", "CONTACT").to_string(),
                |p| p.name(french()).to_uppercase(),
            ),
            Line::Title => about.name(french()).to_string(),
            Line::Story => t(about.story.0, about.story.1).to_string(),
            Line::Race if sight == 1 => race_line(&race, &seen, time.elapsed_secs_f64()),
            Line::Race => String::new(),
            Line::Next if sight < WONDERS => {
                format!(
                    "{}{} : {}",
                    ui::press("G"),
                    t("Next", "Suivante"),
                    next.name(french())
                )
            }
            Line::Next => String::new(),
        };
        let display = if said.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        ui::set_text(&mut text, said);
    }
}

fn race_line(race: &Race, seen: &Seen, now: f64) -> String {
    if let Some(since) = race.since {
        return format!("{:.1} s  ·  {}/{RINGS}", now - since, race.next);
    }
    let [gold, silver, bronze] = MEDALS;
    let times = format!(
        "{} {gold:.0} s · {} {silver:.0} s · {} {bronze:.0} s",
        medal_name(0),
        medal_name(1),
        medal_name(2)
    );
    let start = t(
        "Fly through the amber ring: the clock starts.",
        "Traversez l'anneau ambre : le chrono part.",
    );
    match (race.last, seen.medal) {
        (Some(last), _) => format!("{} {last:.1} s\n{times}", t("Last:", "Dernier :")),
        (None, Some(best)) => format!(
            "{start}\n{} {}\n{times}",
            t("Your medal:", "Votre médaille :"),
            medal_name(best)
        ),
        _ => format!("{start}\n{times}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sight_is_made_of_enough_and_not_too_much() {
        for (i, sight) in SIGHTS.iter().enumerate() {
            let mut far = 0.0f32;
            let mut triangles = 0;
            let start = std::time::Instant::now();
            for piece in pieces(i, 40) {
                let at = piece.at;
                let grid = (piece.make)();
                let (min, max) = grid
                    .bounds()
                    .unwrap_or_else(|| panic!("{} is void", sight.en));
                far = far.max((at.translation + (min + max) / 2.0).length());
                triangles += grid
                    .meshes()
                    .iter()
                    .map(|(_, m)| m.indices().map_or(0, |i| i.len() / 3))
                    .sum::<usize>();
            }
            println!("{}: {triangles} triangles, {:?}", sight.en, start.elapsed());
            assert!(
                (2_000..900_000).contains(&triangles),
                "{}: {triangles}",
                sight.en
            );
            assert!(far < sight.stand, "{}", sight.en);
            // Ships stand clear of what is solid.
            let from = Vec3::new(0.0, sight.stand * 0.12, sight.stand);
            assert!(solid(i).iter().all(|(c, r)| c.distance(from) > r + 200.0));
        }
    }

    #[test]
    fn the_sights_are_told_by_their_frames() {
        let nav = nav::Nav::new();
        for i in 0..SIGHTS.len() {
            let beacon = nav.beacon(beacon_of(i)).unwrap();
            assert_eq!(beacon.anchor, Anchor::Sight(i));
            assert_eq!(sight_of(Frame::Beacon(beacon_of(i))), Some(i));
        }
        assert_eq!(sight_of(Frame::Beacon(0)), None);
        assert_eq!(sight_of(Frame::Station), None);
    }

    #[test]
    fn a_ring_is_gone_through_or_missed() {
        let ring = rings()[3];
        let (at, way) = (Vec3::from(ring.0), Vec3::from(ring.1));
        assert!(through(ring, at - way * 5.0, at + way * 5.0));
        assert!(!through(ring, at + way, at + way * 5.0));
        let aside = way.any_orthonormal_vector() * 100.0;
        assert!(!through(ring, at + aside - way, at + aside + way));
    }

    #[test]
    fn the_next_sight_is_one_not_seen() {
        let seen = BTreeSet::from([0, 1, 3]);
        assert_eq!(next_sight(&seen, Some(1)), 2);
        assert_eq!(next_sight(&seen, Some(2)), 4);
        assert_eq!(next_sight(&(0..8).collect(), Some(7)), 0);
    }
}
