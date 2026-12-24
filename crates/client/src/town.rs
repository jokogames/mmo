//! Merrynight, the party city ([`mmo_protocol::town`]), as one walks in it: a golden tree of
//! saucers in the middle, a square round it, eight avenues, and between them the great wheel, the
//! tavern, the palace of chance, the stage, the carousel, the old quarter. Built in the background,
//! plot by plot, from half-metre voxels, once the player is on its ground or on the way down.
//!
//! What one does there: drink (the view sways), go up in the great wheel, ask one's fortune.
//! Fireworks go up all night, and it is always night.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::ClientMessage;
use mmo_protocol::deck::{Pose, Role};
use mmo_protocol::nav::{Frame, Site};
use mmo_protocol::town::{self, RADIUS};

use crate::hud::{Toast, Toasts};
use crate::lang::t;
use crate::net::Connection;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::station::futurist::Paints;
use crate::station::halls::Hall;
use crate::system::SystemThing;
use crate::ui::{self, BRIGHT, GO, WARM};
use crate::voxel::{Finish, Grid, VoxelBody, hash};
use crate::{InGame, Screen, Session};

pub struct TownPlugin;

impl Plugin for TownPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Town>()
            .init_resource::<Night>()
            .add_systems(OnEnter(Screen::Playing), (remember, spawn_hint))
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (settle, turn, dance, fireworks, amuse, ride)
                    .chain()
                    .in_set(Step::Late)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                PostUpdate,
                sway.after(crate::player::follow_camera)
                    .before(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// It is built once the player's ground is this near its middle, metres, and dropped beyond.
const NEAR: f64 = 12_000.0;
/// The paving's height: a step up from the ground.
const FLOOR: f32 = 0.5;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

// ---- The plan ----

/// A plot: what makes it, how far from the middle, and which way (radians, 0 toward +z). Its own
/// -z looks at the middle.
struct Plot {
    make: fn() -> Grid,
    far: f32,
    way: f32,
}

const EIGHTH: f32 = TAU / 8.0;
/// Between two avenues.
const fn between(k: f32) -> f32 {
    (k + 0.5) * EIGHTH
}

const WHEEL: (f32, f32) = (92.0, between(0.0));
const TAVERN: (f32, f32) = (86.0, between(1.0));
const PALACE: (f32, f32) = (88.0, between(2.0));
const STAGE: (f32, f32) = (92.0, between(3.0));
const CAROUSEL: (f32, f32) = (84.0, between(5.0));

const PLOTS: [Plot; 8] = [
    Plot {
        make: golden_tree,
        far: 0.0,
        way: 0.0,
    },
    Plot {
        make: wheel_stand,
        far: WHEEL.0,
        way: WHEEL.1,
    },
    Plot {
        make: tavern,
        far: TAVERN.0,
        way: TAVERN.1,
    },
    Plot {
        make: palace,
        far: PALACE.0,
        way: PALACE.1,
    },
    Plot {
        make: stage,
        far: STAGE.0,
        way: STAGE.1,
    },
    Plot {
        make: old_quarter,
        far: 88.0,
        way: between(4.0),
    },
    Plot {
        make: carousel_stand,
        far: CAROUSEL.0,
        way: CAROUSEL.1,
    },
    Plot {
        make: arcades,
        far: 86.0,
        way: between(6.0),
    },
];

fn spot(far: f32, way: f32) -> Transform {
    Transform::from_xyz(way.sin() * far, 0.0, way.cos() * far)
        .with_rotation(Quat::from_rotation_y(way))
}

/// A place of a plot, in the city.
fn at_plot((far, way): (f32, f32), p: Vec3) -> Vec3 {
    spot(far, way).transform_point(p)
}

fn grid() -> (Grid, Paints) {
    let mut grid = Grid::with_origin(0.5, Vec3::ZERO);
    let p = Paints::new(&mut grid);
    (grid, p)
}

fn dice(c: Vec3, size: f32, seed: u32) -> f32 {
    (hash((c / size).floor().as_ivec3(), seed) % 1_000) as f32 / 1_000.0
}

/// The four colours of its lamps.
fn neon(p: &Paints, k: i32) -> u8 {
    [p.neon_amber, p.neon_magenta, p.neon_cyan, p.neon_green][k.rem_euclid(4) as usize]
}

/// The paving of an eighth of the city: the square, the canal round it, the avenues.
fn paving(eighth: usize) -> Grid {
    let (mut g, p) = grid();
    let stone = g.paint([0.2, 0.17, 0.2], Finish::Polished);
    let stone2 = g.paint([0.14, 0.12, 0.15], Finish::Polished);
    let water = g.paint([0.01, 0.16, 0.3], Finish::Polished);
    let gold = g.paint([0.8, 0.5, 0.14], Finish::Metal);
    let from = eighth as f32 * EIGHTH;
    // (Its box: the wedge's corners.)
    let (mut lo, mut hi) = (Vec3::ZERO, Vec3::ZERO);
    for k in 0..=4 {
        let a = from + k as f32 / 4.0 * EIGHTH;
        let c = v(a.sin(), 0.0, a.cos()) * (RADIUS + 1.0);
        lo = lo.min(c);
        hi = hi.max(c);
    }
    g.shape(lo, hi.with_y(FLOOR), |c| {
        let d = c.xz().length();
        let a = c.x.atan2(c.z).rem_euclid(TAU);
        if d > RADIUS || (a / EIGHTH) as usize % 8 != eighth {
            return None;
        }
        // How far from the middle of the nearest avenue.
        let off = (a / EIGHTH).round() * EIGHTH - a;
        let aside = (d * off.sin()).abs();
        if (47.0..52.0).contains(&d) && aside > 5.0 {
            return Some(water);
        }
        if (46.5..52.5).contains(&d) && aside > 4.5 {
            return Some(p.neon_cyan);
        }
        if d > 30.0 && (aside - 5.0).abs() < 0.3 && (d * 0.25).fract() < 0.5 {
            return Some(p.neon_amber);
        }
        if d < 46.0 {
            // The square: a sun, its rays in two stones.
            let ray = (a / TAU * 32.0 + d * 0.04).fract() < 0.5;
            let ring = (d % 11.0) < 0.6;
            return Some(if ring {
                gold
            } else if ray {
                stone
            } else {
                stone2
            });
        }
        Some(if dice(c, 2.0, 3) < 0.5 { stone } else { stone2 })
    });
    g
}

/// The golden tree: a trunk, and saucers one over the other, each with its lights.
fn golden_tree() -> Grid {
    let (mut g, p) = grid();
    let gold = g.paint([0.95, 0.58, 0.14], Finish::Metal);
    let bronze = g.paint([0.45, 0.24, 0.07], Finish::Metal);
    let lamp = g.paint([3.0, 2.0, 0.7], Finish::Glow);
    g.shape(v(-14.0, FLOOR, -14.0), v(14.0, 126.0, 14.0), |c| {
        let d = c.xz().length();
        let a = c.x.atan2(c.z);
        // Its roots spread at the foot, its trunk is twisted.
        let foot = 6.5 * (-(c.y - FLOOR) / 5.0).exp();
        let twist = 0.8 * (a * 5.0 + c.y * 0.09).sin();
        let r = 5.0 - c.y * 0.022 + foot + twist;
        (d < r && d > r - 1.5).then_some(if (a * 5.0 + c.y * 0.09).sin() > 0.93 {
            lamp
        } else if (c.y / 6.0).fract() < 0.1 {
            bronze
        } else {
            gold
        })
    });
    for (k, (high, wide, aside)) in [
        (24.0f32, 21.0f32, v(3.0, 0.0, 2.0)),
        (44.0, 25.0, v(-4.0, 0.0, 1.0)),
        (66.0, 21.0, v(3.0, 0.0, -4.0)),
        (86.0, 16.0, v(-2.0, 0.0, -2.0)),
        (103.0, 12.0, Vec3::ZERO),
    ]
    .into_iter()
    .enumerate()
    {
        let mid = aside.with_y(high);
        let room = v(wide + 1.0, 9.0, wide + 1.0);
        g.shape(mid - room, mid + room, |c| {
            let q = c - mid;
            let d = q.xz().length();
            let u = d / wide;
            if u > 1.0 {
                return None;
            }
            let bowl = -5.0 * (1.0 - u * u).sqrt();
            let a = (q.x.atan2(q.z) / TAU + 0.5) * wide * 4.0;
            if u > 0.95 && q.y.abs() < 1.0 {
                return Some(neon(&p, k as i32 + a as i32 / 6));
            }
            if (q.y - bowl).abs() < 0.8 {
                return Some(if (d * 0.4).fract() < 0.18 { lamp } else { gold });
            }
            if q.y.abs() < 0.4 {
                return Some(bronze);
            }
            // A dome of glass over each, its ribs.
            let dome = 6.5 * (1.0 - (u / 0.8).powi(2)).max(0.0).sqrt();
            (u < 0.8 && (q.y - dome).abs() < 0.5).then_some(if (a * 0.25).fract() < 0.16 {
                gold
            } else {
                p.window
            })
        });
    }
    // At its top, a star.
    let top = v(0.0, 128.0, 0.0);
    g.shape(top - Vec3::splat(9.0), top + Vec3::splat(9.0), |c| {
        let q = (c - top).abs();
        let spike = q.x * q.y * q.z.max(0.4) + q.x * q.y + q.y * q.z + q.x * q.z;
        (spike < 5.0 && q.length() < 8.5).then_some(lamp)
    });
    // Round its foot, four counters under their awnings.
    for k in 0..4 {
        let a = k as f32 * PI / 2.0 + EIGHTH;
        let at = v(a.sin(), 0.0, a.cos()) * 17.0;
        g.shape(at - v(3.0, 0.0, 3.0), at + v(3.0, 5.0, 3.0), |c| {
            let q = c - at;
            let d = q.xz().length();
            let bar = (2.0..2.7).contains(&d) && (FLOOR..1.6).contains(&c.y);
            let top = (1.8..2.9).contains(&d) && (1.5..2.0).contains(&c.y);
            let post = d < 0.4 && c.y < 4.5;
            let roof = (c.y - (4.6 - d * 0.35)).abs() < 0.4 && d < 3.0;
            if top {
                Some(p.bark)
            } else if bar {
                Some(neon(&p, k))
            } else if roof {
                let stripe = (q.x.atan2(q.z) / TAU * 12.0).rem_euclid(2.0) < 1.0;
                Some(if stripe { p.neon_magenta } else { p.white })
            } else {
                post.then_some(p.chrome)
            }
        });
    }
    g
}

/// How high the great wheel's hub is, and how far its cabins are from it.
const HUB: f32 = 41.0;
const SPOKE: f32 = 35.0;
const CABINS: usize = 12;
/// How fast it turns, radians a second.
const TURN: f32 = 0.05;

/// What holds the great wheel: two pairs of legs, a platform.
fn wheel_stand() -> Grid {
    let (mut g, p) = grid();
    g.shape(v(-24.0, FLOOR, -8.0), v(24.0, HUB + 2.0, 8.0), |c| {
        let u = ((c.y - FLOOR) / (HUB - FLOOR)).clamp(0.0, 1.0);
        let leg = (c.x.abs() - 21.0 * (1.0 - u)).abs() < 1.0;
        let side = (c.z.abs() - 5.5).abs() < 0.8;
        let brace = side && c.x.abs() < 21.0 * (1.0 - u) && (c.y - FLOOR).rem_euclid(12.0) < 0.6;
        if side && leg {
            Some(if (c.y * 0.5).fract() < 0.25 {
                p.neon_magenta
            } else {
                p.white
            })
        } else if brace {
            Some(p.chrome)
        } else {
            ((c.y - HUB).hypot(c.x) < 1.3).then_some(p.chrome)
        }
    });
    // The platform, a step up, and its booth.
    g.shape(v(-7.0, FLOOR, -5.0), v(7.0, 1.0, 5.0), |c| {
        Some(if c.x.abs() > 6.4 || c.z.abs() > 4.4 {
            p.neon_amber
        } else {
            p.plate
        })
    });
    g.shape(v(8.5, FLOOR, -12.0), v(12.5, 5.0, -8.0), |c| {
        let q = v(c.x - 10.5, c.y, c.z + 10.0);
        let wall = q.x.abs().max(q.z.abs()) > 1.5;
        let window = (1.8..3.2).contains(&c.y) && q.x.abs().min(q.z.abs()) < 1.0;
        let roof = c.y > 3.9 && q.x.abs() + q.z.abs() < (5.0 - c.y) * 3.6;
        if roof {
            Some(p.neon_magenta)
        } else {
            (wall && c.y < 4.0 && q.x.abs().max(q.z.abs()) < 2.0).then_some(if window {
                p.window
            } else {
                p.white
            })
        }
    });
    g
}

/// The great tavern: a hall one walks into, its tables, its counter, its barrels to the roof.
fn tavern() -> Grid {
    let (mut g, p) = grid();
    let beam = g.paint([0.13, 0.06, 0.03], Finish::Matte);
    let wall = g.paint([0.62, 0.52, 0.36], Finish::Matte);
    let wood = g.paint([0.34, 0.17, 0.07], Finish::Matte);
    let tile = g.paint([0.3, 0.05, 0.04], Finish::Matte);
    let beer = g.paint([2.2, 1.0, 0.12], Finish::Glow);
    let (hx, hz, eaves) = (17.0, 12.0, 8.0);
    g.shape(
        v(-hx - 1.5, FLOOR, -hz - 1.5),
        v(hx + 1.5, 21.0, hz + 1.5),
        |c| {
            let roof = eaves + (hz + 1.5 - c.z.abs()) * 0.85;
            if (c.y - roof).abs() < 0.6 {
                return Some(if (c.x * 0.5).fract().abs() < 0.12 {
                    beam
                } else {
                    tile
                });
            }
            let (ax, az) = (c.x.abs(), c.z.abs());
            if ax > hx || az > hz || c.y > roof {
                return None;
            }
            let skin = ax > hx - 0.6 || az > hz - 0.6;
            if !skin {
                // Beams across, lamps hanging from them.
                let across = (c.x.rem_euclid(8.0) - 4.0).abs() < 0.4;
                let lamp = across && (c.z.rem_euclid(8.0) - 4.0).abs() < 0.6;
                return if across && (eaves - 0.6..eaves).contains(&c.y) {
                    Some(beam)
                } else {
                    (lamp && (eaves - 2.2..eaves - 1.2).contains(&c.y)).then_some(p.neon_amber)
                };
            }
            // Three doors toward the square, without leaves: it never closes.
            let door =
                c.z < 0.0 && c.y < 4.5 && [0.0, -10.0, 10.0].iter().any(|d| (c.x - d).abs() < 2.0);
            if door {
                return None;
            }
            let post = c.x.rem_euclid(4.0) < 0.5 && az > hz - 0.6 || (c.y - 5.0).abs() < 0.3;
            let pane = c.y > 5.5 && c.y < 7.5 && c.x.rem_euclid(4.0) > 1.5;
            Some(if post {
                beam
            } else if pane && az > hz - 0.6 {
                p.window
            } else {
                wall
            })
        },
    );
    // The counter, at the back, and the wall of barrels behind it.
    g.shape(v(-13.0, FLOOR, 5.0), v(13.0, 1.8, 6.5), |c| {
        Some(if c.y > 1.4 { p.bark } else { wood })
    });
    g.shape(v(-14.0, FLOOR, 8.5), v(14.0, 7.5, 11.3), |c| {
        let q = v(
            c.x.rem_euclid(3.5) - 1.75,
            (c.y - 0.5).rem_euclid(3.5) - 1.75,
            0.0,
        );
        let d = q.length();
        (d < 1.7).then_some(if d < 0.4 && c.z < 9.0 {
            beer
        } else if d > 1.3 {
            p.chrome
        } else {
            wood
        })
    });
    // Long tables and benches, tankards on them.
    for x in [-12.0, -4.0, 4.0, 12.0] {
        g.shape(v(x - 2.0, FLOOR, -7.0), v(x + 2.0, 2.0, 2.0), |c| {
            let q = (c.x - x).abs();
            let table = q < 1.0 && (1.0..1.5).contains(&c.y);
            let foot = q < 0.5 && c.y < 1.0 && (c.z.rem_euclid(4.0) - 2.0).abs() < 0.5;
            let bench = (1.5..2.0).contains(&q) && c.y < 1.0;
            let mug = c.y >= 1.5 && q < 1.0 && dice(c, 0.5, 5) < 0.09;
            if mug {
                Some(beer)
            } else {
                (table || foot || bench).then_some(wood)
            }
        });
    }
    // The sign over the doors: a tankard of light.
    g.shape(v(-3.0, 8.5, -14.5), v(4.0, 16.0, -13.0), |c| {
        let body = c.x.abs() < 2.2 && (9.0..14.0).contains(&c.y);
        let foam = (c.x.abs() < 2.7) && (14.0..15.5).contains(&c.y);
        let handle = (c.x - 2.4).hypot(c.y - 11.5);
        if foam {
            Some(p.light)
        } else if body {
            Some(beer)
        } else {
            (c.x > 2.0 && (1.0..1.7).contains(&handle)).then_some(p.neon_amber)
        }
    });
    g
}

/// The palace of chance: a flight of steps, columns of light, a dome; its wheel hangs before it.
fn palace() -> Grid {
    let (mut g, p) = grid();
    let velvet = g.paint([0.22, 0.01, 0.05], Finish::Matte);
    let gold = g.paint([0.85, 0.52, 0.12], Finish::Metal);
    g.shape(v(-20.0, FLOOR, -14.0), v(20.0, 32.0, 14.0), |c| {
        let (ax, az) = (c.x.abs(), c.z.abs());
        // Steps up to its floor, all along the front.
        let steps = ((c.z + 14.0) * 0.5).floor() * 0.5 + FLOOR + 0.5;
        if c.z < -8.0 {
            let column = (c.x.rem_euclid(5.0) - 2.5).abs() < 0.8 && (c.z + 9.5).abs() < 0.8;
            if c.y < steps.min(2.5) {
                return Some(if (c.y * 2.0).fract() < 0.5 {
                    velvet
                } else {
                    gold
                });
            }
            if ax < 19.0 && (13.0..15.0).contains(&c.y) && c.z > -11.5 {
                return Some(if (c.x * 0.5).rem_euclid(1.0) < 0.5 {
                    p.neon_amber
                } else {
                    gold
                });
            }
            // (Where the wheel is, no column.)
            return (column && ax > 5.5 && ax < 19.0 && c.y < 13.0).then_some(
                if (c.y + c.x).rem_euclid(4.0) < 1.0 {
                    p.neon_magenta
                } else {
                    p.white
                },
            );
        }
        let dome = v(c.x * 0.72, (c.y - 14.0) * 0.9, c.z * 1.0).length();
        if c.y > 14.0 {
            return (11.6..12.6).contains(&dome).then_some(
                if (c.x.atan2(c.z) / TAU * 24.0).rem_euclid(1.0) < 0.14 {
                    gold
                } else {
                    p.glass_magenta
                },
            );
        }
        if ax > 19.0 || az > 13.0 {
            return None;
        }
        if c.y < 2.5 {
            return Some(velvet);
        }
        let skin = ax > 18.0 || c.z > 12.0 || c.z < -7.0;
        let door = c.z < -7.0 && c.y < 7.0 && (6.0..11.0).contains(&ax);
        if !skin {
            // Tables of play, a chandelier.
            let q = v(ax - 9.0, 0.0, c.z - 2.0).length();
            let table = q < 2.4 && (3.5..4.0).contains(&c.y) || q < 0.8 && c.y < 3.5;
            let lamp = c.xz().length() < 3.0 && (10.5..11.5).contains(&c.y);
            return if table {
                Some(if q > 1.9 { gold } else { p.leaf })
            } else {
                lamp.then_some(p.light)
            };
        }
        if door {
            return None;
        }
        Some(if c.y > 12.5 || (c.x + c.z).rem_euclid(6.0) < 0.6 {
            gold
        } else {
            velvet
        })
    });
    g
}

/// The stage: boards, its arch of lamps, the great screen behind.
fn stage() -> Grid {
    let (mut g, p) = grid();
    let boards = g.paint([0.08, 0.05, 0.05], Finish::Polished);
    let glow = [
        g.paint([2.8, 0.4, 1.6], Finish::Glow),
        g.paint([0.4, 0.9, 3.0], Finish::Glow),
        g.paint([2.8, 1.5, 0.3], Finish::Glow),
    ];
    g.shape(v(-20.0, FLOOR, -9.0), v(20.0, 25.0, 13.0), |c| {
        let d = v(c.x, (c.y - 2.0) * 1.05, 0.0).length();
        // The boards, two steps up at both ends.
        let up = ((20.0 - c.x.abs()) * 0.8).floor() * 0.5 + FLOOR + 0.5;
        if c.y < up.min(2.0) && c.z < 11.0 {
            return Some(if c.z < -8.4 { p.neon_amber } else { boards });
        }
        // Shell upon shell, each a colour of lamps.
        for (k, r) in [21.0f32, 19.0, 17.0].into_iter().enumerate() {
            let z = -2.0 + k as f32 * 4.5;
            if (r - 0.9..r).contains(&d) && (c.z - z).abs() < 1.6 {
                let lamp = (c.x.atan2(c.y) * 16.0).rem_euclid(1.0) < 0.5;
                return Some(if lamp { glow[k] } else { p.dark_steel });
            }
        }
        // The screen: bars that dance, still.
        let screen = c.z > 11.0 && c.z < 12.0 && c.x.abs() < 14.0 && (3.0..15.0).contains(&c.y);
        screen.then_some({
            let bar = 5.0 + 9.0 * dice(v(c.x, 0.0, 0.0), 2.0, 9);
            let edge = c.x.abs() > 13.4 || !(3.6..14.4).contains(&c.y);
            if edge {
                p.chrome
            } else if c.y < bar && c.x.rem_euclid(2.0) > 0.5 {
                glow[(c.y / 4.5) as usize % 3]
            } else {
                p.midnight
            }
        })
    });
    g
}

/// The old quarter: tall leaning houses, their lit windows, their lanterns.
fn old_quarter() -> Grid {
    let (mut g, p) = grid();
    let slate = g.paint([0.05, 0.06, 0.1], Finish::Matte);
    let walls = [
        g.paint([0.2, 0.19, 0.26], Finish::Matte),
        g.paint([0.26, 0.2, 0.2], Finish::Matte),
        g.paint([0.16, 0.2, 0.22], Finish::Matte),
    ];
    let warm = g.paint([2.2, 1.35, 0.5], Finish::Glow);
    for (k, (x, z, half, high)) in [
        (-16.0f32, -8.0f32, 4.0f32, 22.0f32),
        (-6.0, 2.0, 5.0, 34.0),
        (6.0, -6.0, 4.0, 18.0),
        (15.0, 3.0, 4.5, 27.0),
        (-17.0, 8.0, 4.5, 16.0),
        (4.0, 11.0, 4.0, 24.0),
        (17.0, -11.0, 3.0, 14.0),
    ]
    .into_iter()
    .enumerate()
    {
        house(
            &mut g,
            &p,
            (x, z),
            half,
            high,
            (walls[k % 3], slate, warm),
            k as u32,
        );
    }
    g
}

/// A house: walls, windows (some lit), a steep roof, a lantern by its door.
fn house(
    g: &mut Grid,
    p: &Paints,
    (x, z): (f32, f32),
    half: f32,
    high: f32,
    (wall, slate, warm): (u8, u8, u8),
    seed: u32,
) {
    let tip = half * 2.4;
    let room = half + 0.5;
    g.shape(
        v(x - room, FLOOR, z - room - 0.5),
        v(x + room, high + tip, z + room),
        |c| {
            let (qx, qz) = (c.x - x, c.z - z);
            let far = qx.abs().max(qz.abs());
            if c.y > high {
                let edge = (half + 0.5) * (1.0 - (c.y - high) / tip);
                return (far < edge && far > edge - 1.2).then_some(slate);
            }
            let lantern = (qx - 1.5).abs() < 0.5 && qz < -half && (3.0..4.0).contains(&c.y);
            if lantern {
                return Some(p.neon_amber);
            }
            if far > half || far < half - 0.6 {
                return None;
            }
            let along = if qx.abs() > qz.abs() { qz } else { qx };
            let pane = along.rem_euclid(2.5) > 1.4 && c.y.rem_euclid(4.0) > 2.0 && c.y > 4.0;
            let door = qz < 0.0 && qx.abs() < 1.0 && c.y < 3.0;
            let timber = c.y.rem_euclid(4.0) < 0.5 || far > half - 0.1 && along.abs() > half - 0.5;
            Some(if door {
                p.bark
            } else if pane {
                let cell = v(
                    (along / 2.5).floor() + if qx > 0.0 { 9.0 } else { 0.0 },
                    (c.y / 4.0).floor(),
                    if qz > 0.0 { 7.0 } else { 0.0 },
                );
                if dice(cell, 1.0, seed + 40) < 0.62 {
                    warm
                } else {
                    p.midnight
                }
            } else if timber {
                p.bark
            } else {
                wall
            })
        },
    );
}

/// The round floor of the carousel, its axle, its roof.
fn carousel_stand() -> Grid {
    let (mut g, p) = grid();
    let gold = g.paint([0.85, 0.52, 0.12], Finish::Metal);
    g.shape(v(-15.0, FLOOR, -15.0), v(15.0, 14.0, 15.0), |c| {
        let d = c.xz().length();
        let share = (c.x.atan2(c.z) / TAU + 0.5) * 24.0;
        if c.y < 1.0 {
            return (d < 13.0).then_some(if d > 12.4 { p.neon_amber } else { p.bark });
        }
        if c.y > 7.5 {
            let roof = 8.0 + (14.0 - d) * 0.4;
            let hem = d > 13.4 && d < 14.2 && c.y < 8.8;
            return if hem {
                Some(neon(&p, share as i32))
            } else {
                (d < 14.0 && (c.y - roof).abs() < 0.5).then_some(if share as i32 % 2 == 0 {
                    p.neon_magenta
                } else {
                    p.white
                })
            };
        }
        (d < 2.5).then_some(if (c.y + share).fract() < 0.3 {
            gold
        } else {
            p.glass_cyan
        })
    });
    // Two lower rides beside it: cups.
    for x in [-19.0f32, 19.0] {
        for z in [-8.0f32, 8.0] {
            g.shape(v(x - 2.5, FLOOR, z - 2.5), v(x + 2.5, 2.5, z + 2.5), |c| {
                let d = (c.x - x).hypot(c.z - z);
                let r = 1.2 + (c.y - FLOOR) * 0.55;
                (d < r && d > r - 0.7 || d < 1.4 && c.y < 1.0).then_some(if c.y > 2.0 {
                    p.neon_cyan
                } else {
                    p.white
                })
            });
        }
    }
    g
}

/// The arcades: a hall open on its sides, machines in rows, signs on its roof.
fn arcades() -> Grid {
    let (mut g, p) = grid();
    g.shape(v(-19.0, FLOOR, -11.0), v(19.0, 18.0, 11.0), |c| {
        let (ax, az) = (c.x.abs(), c.z.abs());
        if (7.0..8.0).contains(&c.y) {
            let edge = ax > 18.0 || az > 10.0;
            return Some(if edge {
                neon(&p, (c.x + c.z) as i32 / 3)
            } else {
                p.dark_steel
            });
        }
        if c.y >= 8.0 {
            // Its signs: shapes of light, one after the other.
            if (c.z + 9.5).abs() > 0.5 {
                return None;
            }
            let k = ((c.x + 19.0) / 7.6).floor();
            let q = v((c.x + 19.0).rem_euclid(7.6) - 3.8, c.y - 12.0, 0.0);
            let on = match k as i32 {
                0 => (2.0..3.0).contains(&q.length()),
                1 => (q.x.abs() + q.y.abs() - 2.8).abs() < 0.6,
                2 => q.x.abs() < 0.7 && q.y.abs() < 3.2 || q.y.abs() < 0.7 && q.x.abs() < 3.2,
                3 => (q.x.abs().max(q.y.abs()) - 2.4).abs() < 0.5,
                _ => q.y > -2.5 && (q.x.abs() * 1.7 + q.y - 2.6).abs() < 0.8,
            };
            return on.then(|| neon(&p, k as i32));
        }
        let pillar = (c.x.rem_euclid(9.0) - 4.5).abs() < 0.6 && (az - 9.5).abs() < 0.6;
        if pillar {
            return Some(p.chrome);
        }
        // The machines, back to back, their screens lit.
        let row = (c.z.rem_euclid(6.0) - 3.0).abs();
        let machine = row < 1.0 && c.x.rem_euclid(2.5) < 1.6 && ax < 15.0 && az < 9.0;
        (machine && c.y < 3.2).then_some(if row > 0.5 && (1.8..2.7).contains(&c.y) {
            neon(&p, (c.x / 2.5).floor() as i32 + (c.z / 6.0).floor() as i32)
        } else {
            p.carbon
        })
    });
    g
}

/// The houses of the outer ring, for an eighth of it: as many fronts, gates over the avenues.
fn outskirts(eighth: usize) -> Grid {
    let (mut g, p) = grid();
    let slate = g.paint([0.07, 0.05, 0.1], Finish::Matte);
    let walls = [
        g.paint([0.3, 0.12, 0.12], Finish::Matte),
        g.paint([0.14, 0.2, 0.3], Finish::Matte),
        g.paint([0.3, 0.24, 0.1], Finish::Matte),
        g.paint([0.18, 0.12, 0.28], Finish::Matte),
    ];
    let warm = g.paint([2.2, 1.35, 0.5], Finish::Glow);
    for k in 0..7u32 {
        let seed = eighth as u32 * 7 + k;
        let a = eighth as f32 * EIGHTH + (k as f32 + 1.0) / 8.0 * EIGHTH;
        let far = 131.0 + (hash(IVec3::splat(seed as i32), 2) % 6) as f32;
        let half = 4.0 + (seed * 5 % 3) as f32 * 0.5;
        let high = 9.0 + (hash(IVec3::splat(seed as i32), 3) % 14) as f32;
        let at = (
            (a.sin() * far * 2.0).round() / 2.0,
            (a.cos() * far * 2.0).round() / 2.0,
        );
        let paints = (walls[seed as usize % 4], slate, warm);
        house(&mut g, &p, at, half, high, paints, seed);
    }
    g
}

/// The gate over an avenue: an arch of lamps.
fn gate() -> Grid {
    let (mut g, p) = grid();
    g.shape(v(-9.0, FLOOR, -1.0), v(9.0, 14.0, 1.0), |c| {
        let q = (c.x / 0.68).hypot(c.y);
        (11.0..12.6).contains(&q).then(|| {
            if c.z.abs() > 0.5 {
                neon(&p, (c.x.atan2(c.y) * 9.0) as i32)
            } else {
                p.chrome
            }
        })
    });
    g
}

/// The great wheel itself, as it turns: its rims, its spokes, its lamps.
fn wheel() -> Grid {
    let (mut g, p) = grid();
    let r = SPOKE + 1.0;
    g.shape(v(-r, -r, -3.0), v(r, r, 3.0), |c| {
        let d = c.xy().length();
        let side = (2.0..3.0).contains(&c.z.abs());
        let share = c.y.atan2(c.x) / TAU * CABINS as f32;
        let off = (share - share.round()) / CABINS as f32 * TAU * d;
        let rim = (d - SPOKE).abs() < 0.8 || (d - SPOKE * 0.6).abs() < 0.4;
        let spoke = off.abs() < 0.5 && d < SPOKE;
        let axle = d < 1.6;
        if axle {
            return Some(p.neon_amber);
        }
        (side && (rim || spoke)).then_some(if rim && (share * 6.0).rem_euclid(1.0) < 0.4 {
            neon(&p, (share * 6.0).floor() as i32)
        } else if spoke && (d * 0.25).fract() < 0.3 {
            p.neon_magenta
        } else {
            p.white
        })
    });
    g
}

/// A cabin: a round basket, its bench, its little roof. Its floor at y = 0.
fn cabin(k: usize) -> Grid {
    let mut g = Grid::with_origin(0.25, Vec3::ZERO);
    let p = Paints::new(&mut g);
    g.shape(v(-1.8, -0.25, -1.8), v(1.8, 3.5, 1.8), |c| {
        let d = c.xz().length();
        let post = d > 1.3 && d < 1.7 && (c.x.abs() - c.z.abs()).abs() < 0.3;
        let roof = c.y > 2.6 && d < (3.5 - c.y) * 2.0;
        if c.y < 0.0 {
            (d < 1.7).then_some(p.chrome)
        } else if roof {
            Some(neon(&p, k as i32))
        } else if c.y < 0.8 && (1.4..1.75).contains(&d) {
            Some(p.white)
        } else {
            (post && c.y < 2.7).then_some(p.chrome)
        }
    });
    g
}

/// The wheel of fortune: a disc in twelve colours, its lamps, standing up (its face to -z).
fn fortune() -> Grid {
    let mut g = Grid::with_origin(0.25, Vec3::ZERO);
    let p = Paints::new(&mut g);
    let gold = g.paint([0.85, 0.52, 0.12], Finish::Metal);
    let red = g.paint([0.9, 0.05, 0.12], Finish::Glow);
    let blue = g.paint([0.08, 0.2, 1.1], Finish::Glow);
    g.shape(v(-5.0, -5.0, -0.5), v(5.0, 5.0, 0.5), |c| {
        let d = c.xy().length();
        let share = (c.y.atan2(c.x) / TAU).rem_euclid(1.0) * 12.0;
        if d > 4.9 {
            return None;
        }
        Some(if d > 4.4 {
            if share.fract() < 0.3 { p.light } else { gold }
        } else if d < 0.8 || share.fract() * d < 0.25 {
            gold
        } else {
            [red, p.white, blue, p.neon_amber][share as usize % 4]
        })
    });
    g
}

/// What goes round on the carousel: little rockets, their noses along the way.
fn mount(k: usize) -> Grid {
    let mut g = Grid::with_origin(0.25, Vec3::ZERO);
    let p = Paints::new(&mut g);
    g.shape(v(-1.0, -1.0, -2.2), v(1.0, 3.8, 2.2), |c| {
        let u = (c.z + 2.2) / 4.4;
        let r = 0.75 * (1.0 - (1.0 - u * 1.4).max(0.0).powi(2)).max(0.0).sqrt();
        let fin = u > 0.8 && c.y.abs().min(c.x.abs()) < 0.2 && c.xy().length() < 1.0;
        let pole = c.xz().length() < 0.2 && c.y > 0.0;
        if pole {
            Some(p.chrome)
        } else if fin {
            Some(p.neon_amber)
        } else {
            (c.xy().length() < r).then_some(if (c.z * 1.2).rem_euclid(1.0) < 0.4 {
                neon(&p, k as i32)
            } else {
                p.white
            })
        }
    });
    g
}

/// The airship that goes round over the city: its envelope, its cabin, its lamps.
fn airship() -> Grid {
    let mut g = Grid::with_origin(1.0, Vec3::ZERO);
    let p = Paints::new(&mut g);
    let silk = g.paint([0.5, 0.05, 0.16], Finish::Polished);
    let gold = g.paint([0.85, 0.52, 0.12], Finish::Metal);
    let word = g.paint([3.0, 2.0, 0.6], Finish::Glow);
    g.shape(v(-11.0, -15.0, -28.0), v(11.0, 11.0, 28.0), |c| {
        let r = v(c.x / 10.0, c.y / 10.0, c.z / 26.0).length();
        if r < 1.0 {
            if r < 0.86 {
                return None;
            }
            let rib = (c.x.atan2(c.y) / TAU * 16.0).rem_euclid(1.0) < 0.12;
            let band = c.y.abs() < 2.0 && c.z.abs() < 16.0 && c.z.rem_euclid(5.0) < 3.0;
            return Some(if band {
                word
            } else if rib {
                gold
            } else {
                silk
            });
        }
        let cabin = c.x.abs() < 3.0 && c.z.abs() < 8.0 && (-14.0..-10.0).contains(&c.y);
        let fin = c.z > 18.0 && c.x.abs().min(c.y.abs()) < 1.0 && c.xy().length() < 9.0;
        if cabin {
            Some(if (-13.0..-11.0).contains(&c.y) {
                p.window
            } else {
                gold
            })
        } else {
            fin.then_some(p.neon_magenta)
        }
    });
    g
}

// ---- Built, dropped ----

#[derive(Clone, Copy)]
enum Moves {
    Wheel,
    Cabin(usize),
    Mount(usize),
    Fortune,
    Airship,
}

/// A part that moves.
#[derive(Component)]
struct Moving(Moves);

enum What {
    Stands,
    Moves(Moves),
}

type Build = Box<dyn FnOnce() -> Grid + Send + Sync>;

fn parts() -> Vec<(Build, Transform, What)> {
    let mut all: Vec<(Build, Transform, What)> = Vec::new();
    for k in 0..8 {
        all.push((
            Box::new(move || paving(k)),
            Transform::IDENTITY,
            What::Stands,
        ));
    }
    for Plot { make, far, way } in PLOTS {
        all.push((Box::new(make), spot(far, way), What::Stands));
    }
    for k in 0..8 {
        all.push((
            Box::new(move || outskirts(k)),
            Transform::IDENTITY,
            What::Stands,
        ));
        all.push((Box::new(gate), spot(140.0, k as f32 * EIGHTH), What::Stands));
    }
    let mut moves = |make: Build, m: Moves| {
        all.push((make, place_of(m, 0.0, 0.0), What::Moves(m)));
    };
    moves(Box::new(wheel), Moves::Wheel);
    for k in 0..CABINS {
        moves(Box::new(move || cabin(k)), Moves::Cabin(k));
    }
    for k in 0..8 {
        moves(Box::new(move || mount(k)), Moves::Mount(k));
    }
    moves(Box::new(fortune), Moves::Fortune);
    moves(Box::new(airship), Moves::Airship);
    all
}

/// Where a moving part is in the city, as the universe's clock goes; `turned`: the fortune wheel.
fn place_of(what: Moves, t: f32, turned: f32) -> Transform {
    let on = |plot: (f32, f32), local: Transform| spot(plot.0, plot.1) * local;
    match what {
        Moves::Wheel => on(
            WHEEL,
            Transform::from_xyz(0.0, HUB, 0.0).with_rotation(Quat::from_rotation_z(turn_at(t))),
        ),
        Moves::Cabin(k) => on(WHEEL, Transform::from_translation(cabin_at(k, t))),
        Moves::Mount(k) => {
            let a = (t * 0.35 + k as f32 / 8.0 * TAU) % TAU;
            let high = 2.6 + 0.6 * (t * 1.4 + k as f32 * 2.3).sin();
            on(
                CAROUSEL,
                Transform::from_xyz(9.0 * a.sin(), high, 9.0 * a.cos())
                    .with_rotation(Quat::from_rotation_y(a - PI / 2.0)),
            )
        }
        Moves::Fortune => on(
            PALACE,
            Transform::from_xyz(0.0, 8.5, -10.5).with_rotation(Quat::from_rotation_z(turned)),
        ),
        Moves::Airship => {
            let a = (t * 0.02) % TAU;
            Transform::from_xyz(
                a.sin() * 105.0,
                92.0 + 4.0 * (t * 0.13).sin(),
                a.cos() * 105.0,
            )
            .with_rotation(Quat::from_rotation_y(a - PI / 2.0))
        }
    }
}

fn turn_at(t: f32) -> f32 {
    (t * TURN) % TAU
}

/// Where a cabin's floor is, on the wheel's plot.
fn cabin_at(k: usize, t: f32) -> Vec3 {
    let a = turn_at(t) + k as f32 / CABINS as f32 * TAU;
    v(a.cos() * SPOKE, HUB + a.sin() * SPOKE - 3.4, 0.0)
}

/// The city there now.
#[derive(Resource, Default)]
struct Town {
    site: Option<Frame>,
    root: Option<Entity>,
    /// The city's own frame in the root's.
    place: Transform,
    left: Vec<(Build, Transform, What)>,
    making: Option<(Task<Grid>, Transform, What)>,
}

fn forget(mut town: ResMut<Town>, mut night: ResMut<Night>) {
    *town = Town::default();
    *night = Night::default();
}

#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    mut town: ResMut<Town>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let town = &mut *town;
    let frame = crate::caves::ground_frame(&flown, &walkers).filter(|frame| {
        // (Only on a new ground is it worked out.)
        if town.site == Some(*frame) {
            return true;
        }
        let Frame::Ground { body, .. } = *frame else {
            return false;
        };
        cosmos.nav.system_of(*frame) == cosmos.shown
            && cosmos.nav.body(body).is_some_and(|(_, _, terrain)| {
                let up = Site::new(terrain, *frame).up();
                town::away(&terrain, up).is_some_and(|far| far < NEAR)
            })
    });
    let lost = town.root.is_some_and(|r| commands.get_entity(r).is_err());
    if town.site != frame || lost {
        if let Some(root) = town.root.take()
            && let Ok(mut root) = commands.get_entity(root)
        {
            root.despawn();
        }
        *town = Town::default();
    }
    let Some(frame) = frame else {
        return;
    };
    if town.site.is_none() {
        let Frame::Ground { body, .. } = frame else {
            return;
        };
        let Some((_, _, terrain)) = cosmos.nav.body(body) else {
            return;
        };
        let Some((at, turn)) = Site::new(terrain, frame).seen_from_here(town::placed().frame)
        else {
            return;
        };
        town.site = Some(frame);
        town.place = Transform::from_translation(Vec3::from_array(at))
            .with_rotation(Quat::from_array(turn).normalize());
        town.left = parts();
        town.left.reverse();
        let (at, turn) = cosmos.nav.frame_at(frame, session.universe_time(&time));
        let root = commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id();
        town.root = Some(root);
        let place = town.place;
        commands.entity(root).with_children(|root| {
            light_up(root, place, &mut meshes, &mut materials);
            people(root, place, &mut meshes, &mut materials);
        });
    }
    let Some(root) = town.root else {
        return;
    };
    if town.making.is_none()
        && let Some((make, at, what)) = town.left.pop()
    {
        let task = AsyncComputeTaskPool::get().spawn(async move { make() });
        town.making = Some((task, at, what));
    }
    let done = (town.making.as_mut()).and_then(|(task, ..)| block_on(future::poll_once(task)));
    if let Some(grid) = done
        && let Some((_, at, what)) = town.making.take()
    {
        let mut part = commands.spawn((
            VoxelBody::new(grid),
            town.place * at,
            Visibility::default(),
            ChildOf(root),
        ));
        match what {
            What::Stands => part.insert(Hall),
            What::Moves(what) => part.insert(Moving(what)),
        };
    }
}

/// Its lamps that light the ground, and the beams that sweep the sky, seen from far.
fn light_up(
    root: &mut ChildSpawnerCommands,
    place: Transform,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let lamp = |at: Vec3, color: Color, power: f32, range: f32| {
        (
            PointLight {
                color,
                intensity: power,
                range,
                radius: 0.5,
                shadow_maps_enabled: false,
                ..default()
            },
            place * Transform::from_translation(at),
        )
    };
    let amber = Color::srgb(1.0, 0.75, 0.4);
    let pink = Color::srgb(1.0, 0.4, 0.75);
    let blue = Color::srgb(0.4, 0.65, 1.0);
    root.spawn(lamp(v(0.0, 34.0, 0.0), amber, 5.0e7, 190.0));
    for (plot, high, color) in [
        (WHEEL, 14.0, pink),
        (TAVERN, 5.0, amber),
        (PALACE, 8.0, pink),
        (STAGE, 10.0, blue),
        ((88.0, between(4.0)), 12.0, amber),
        (CAROUSEL, 6.0, amber),
        ((86.0, between(6.0)), 5.0, blue),
    ] {
        root.spawn(lamp(at_plot(plot, v(0.0, high, -6.0)), color, 1.4e7, 75.0));
    }
    let cone = meshes.add(Cone::new(26.0, 700.0).mesh().resolution(20));
    for (k, color) in [
        LinearRgba::rgb(1.0, 0.6, 0.2),
        LinearRgba::rgb(1.0, 0.25, 0.7),
        LinearRgba::rgb(0.25, 0.6, 1.0),
        LinearRgba::rgb(0.4, 1.0, 0.6),
    ]
    .into_iter()
    .enumerate()
    {
        let material = materials.add(StandardMaterial {
            base_color: Color::LinearRgba(color.with_alpha(0.035)),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        let at = spot(118.0, between(k as f32 * 2.0)).translation;
        root.spawn((
            Beam(k as f32),
            place * Transform::from_translation(at),
            Visibility::default(),
        ))
        .with_children(|beam| {
            beam.spawn((
                Mesh3d(cone.clone()),
                MeshMaterial3d(material),
                Transform::from_xyz(0.0, 350.0, 0.0).with_rotation(Quat::from_rotation_x(PI)),
                bevy::light::NotShadowCaster,
            ));
        });
    }
}

#[derive(Component)]
struct Beam(f32);

/// Someone who dances, or cheers: from where, how.
#[derive(Component)]
struct Dancer {
    at: Transform,
    phase: f32,
    lively: f32,
}

/// The crowd: on the square, before the stage and on it, in the tavern, by the wheel.
fn people(
    root: &mut ChildSpawnerCommands,
    place: Transform,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let material = materials.add(StandardMaterial {
        perceptual_roughness: 0.7,
        ..default()
    });
    const ROLES: [Role; 6] = [
        Role::Resident,
        Role::Steward,
        Role::Explorer,
        Role::Technician,
        Role::Scientist,
        Role::Medic,
    ];
    let mut bodies: HashMap<(usize, bool), Handle<Mesh>> = HashMap::new();
    for (i, (at, facing, lively)) in crowd().into_iter().enumerate() {
        let (look, talks) = (i % 12, i % 3 == 0);
        let mesh = bodies.entry((look, talks)).or_insert_with(|| {
            let pose = if talks { Pose::Talking } else { Pose::Standing };
            meshes.add(crate::station::life::body(ROLES[look % 6], pose, look % 6))
        });
        let at =
            place * Transform::from_translation(at).with_rotation(Quat::from_rotation_y(facing));
        root.spawn((
            Dancer {
                at,
                phase: i as f32 * 1.37,
                lively,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            at,
            bevy::light::NotShadowCaster,
        ));
    }
}

/// Where each stands, which way they look, how lively they are.
fn crowd() -> Vec<(Vec3, f32, f32)> {
    let mut all = Vec::new();
    for i in 0..44u32 {
        let a = i as f32 * 2.399_963;
        let far = 24.0 + 20.0 * ((i * 17 % 44) as f32 / 44.0);
        // In little groups, looking at one another.
        all.push((
            v(a.sin() * far, FLOOR, a.cos() * far),
            a * 3.0,
            0.3 + (i % 4) as f32 * 0.2,
        ));
    }
    let face_out = |plot: (f32, f32)| plot.1 + PI;
    for i in 0..30u32 {
        let (row, file) = (i / 10, i % 10);
        let at = v(
            file as f32 * 2.6 - 11.7 + (row % 2) as f32 * 1.2,
            FLOOR,
            -13.0 - row as f32 * 2.4,
        );
        all.push((at_plot(STAGE, at), face_out(STAGE), 1.0));
    }
    for i in 0..5 {
        let at = v(i as f32 * 4.0 - 8.0, 2.0, -3.0 - (i % 2) as f32 * 2.0);
        all.push((at_plot(STAGE, at), STAGE.1, 1.6));
    }
    for i in 0..10u32 {
        let at = v(
            [-8.0, 0.0, 8.0][i as usize % 3] + 0.4 * (i as f32).sin(),
            FLOOR,
            -6.0 + (i / 3) as f32 * 2.6,
        );
        all.push((at_plot(TAVERN, at), i as f32 * 1.9, 0.25));
    }
    for i in 0..3 {
        let at = v(i as f32 * 6.0 - 6.0, FLOOR, 7.6);
        all.push((at_plot(TAVERN, at), TAVERN.1, 0.15));
    }
    all
}

fn dance(
    time: Res<Time>,
    eyes: Query<&GlobalTransform, With<MainCamera>>,
    mut dancers: Query<(&Dancer, &GlobalTransform, &mut Transform, &mut Visibility)>,
    mut beams: Query<(&Beam, &mut Transform), Without<Dancer>>,
) {
    let t = time.elapsed_secs();
    for (beam, mut at) in &mut beams {
        let (a, b) = (t * 0.23 + beam.0 * 1.7, t * 0.17 + beam.0);
        at.rotation = Quat::from_rotation_x(0.32 * a.sin()) * Quat::from_rotation_z(0.32 * b.cos());
    }
    let Ok(eye) = eyes.single() else {
        return;
    };
    for (dancer, seen_at, mut at, mut seen) in &mut dancers {
        let near = seen_at.translation().distance_squared(eye.translation()) < 130.0 * 130.0;
        seen.set_if_neq(ui::shown(near));
        if !near {
            continue;
        }
        // On the beat, all of them; each their own way.
        let beat = t * TAU * 1.05;
        let hop = (beat + (dancer.phase % 0.6)).sin().max(0.0) * 0.16 * dancer.lively;
        let turn = 0.5 * (beat * 0.25 + dancer.phase).sin() * dancer.lively;
        let lean = 0.09 * (beat * 0.5 + dancer.phase).sin() * dancer.lively.min(1.0);
        *at = dancer.at
            * Transform::from_xyz(0.0, hop, 0.0)
                .with_rotation(Quat::from_rotation_y(turn) * Quat::from_rotation_z(lean));
    }
}

fn turn(
    time: Res<Time>,
    session: Res<Session>,
    town: Res<Town>,
    night: Res<Night>,
    mut moving: Query<(&Moving, &mut Transform)>,
) {
    if moving.is_empty() {
        return;
    }
    let t = clock(&session, &time);
    for (what, mut at) in &mut moving {
        *at = town.place * place_of(what.0, t, night.turned);
    }
}

/// The universe's clock, within what a float holds well: the wheel turns alike for everyone.
fn clock(session: &Session, time: &Time) -> f32 {
    let whole = f64::from(TAU / TURN) * 40.0;
    session.universe_time(time).rem_euclid(whole) as f32
}

// ---- Fireworks ----

#[derive(Component)]
struct Spark {
    velocity: Vec3,
    age: f32,
    lasts: f32,
}

const COLORS: [[f32; 3]; 6] = [
    [6.0, 3.6, 1.0],
    [6.0, 0.9, 3.4],
    [1.0, 3.6, 6.5],
    [1.4, 6.0, 2.2],
    [6.0, 1.2, 0.7],
    [4.6, 4.2, 5.6],
];
const SPARKS: usize = 46;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fireworks(
    mut commands: Commands,
    time: Res<Time>,
    town: Res<Town>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut kit: Local<Option<(Handle<Mesh>, Vec<Handle<StandardMaterial>>)>>,
    mut next: Local<(f32, u32)>,
    mut sparks: Query<(Entity, &mut Spark, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.1);
    for (entity, mut spark, mut at) in &mut sparks {
        spark.age += dt;
        if spark.age > spark.lasts {
            commands.entity(entity).despawn();
            continue;
        }
        let slowed = (-1.3 * dt).exp();
        spark.velocity = spark.velocity * slowed - Vec3::Y * 5.0 * dt;
        at.translation += spark.velocity * dt;
        at.scale = Vec3::splat(1.0 - (spark.age / spark.lasts).powi(2));
    }
    // (Once the city is built.)
    let Some(root) = town.root.filter(|_| town.left.is_empty()) else {
        return;
    };
    next.0 -= dt;
    if next.0 > 0.0 {
        return;
    }
    next.1 = next.1.wrapping_add(1);
    let n = next.1 as i32;
    let draw = |k: i32| (hash(IVec3::new(n, k, 7), 11) % 1_000) as f32 / 1_000.0;
    // Every so often, a bouquet.
    next.0 = if n % 24 > 17 {
        0.35
    } else {
        1.3 + 2.4 * draw(0)
    };
    let (mesh, colors) = kit.get_or_insert_with(|| {
        let colors = COLORS
            .iter()
            .map(|c| {
                materials.add(StandardMaterial {
                    base_color: Color::linear_rgb(c[0], c[1], c[2]),
                    unlit: true,
                    ..default()
                })
            })
            .collect();
        (
            meshes.add(Sphere::new(0.55).mesh().ico(1).expect("few")),
            colors,
        )
    });
    let a = draw(1) * TAU;
    let far = 40.0 + 120.0 * draw(2);
    let from = v(a.sin() * far, 130.0 + 70.0 * draw(3), a.cos() * far);
    let (one, two) = ((draw(4) * 6.0) as usize % 6, (draw(5) * 6.0) as usize % 6);
    let ring = draw(6) < 0.3;
    let tilt = Quat::from_euler(EulerRot::XYZ, draw(7) * 2.0, 0.0, draw(8) * 2.0);
    let power = 30.0 + 22.0 * draw(9);
    commands.entity(root).with_children(|root| {
        for k in 0..SPARKS {
            let u = (k as f32 + 0.5) / SPARKS as f32;
            let b = k as f32 * 2.399_963;
            let way = if ring {
                tilt * v((u * TAU).cos(), 0.0, (u * TAU).sin())
            } else {
                let y = 1.0 - 2.0 * u;
                let r = (1.0 - y * y).sqrt();
                v(r * b.cos(), y, r * b.sin())
            };
            root.spawn((
                Spark {
                    velocity: town.place.rotation * way * power,
                    age: 0.0,
                    lasts: 1.7 + 0.9 * (k % 5) as f32 / 5.0,
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(colors[if k % 3 == 0 { two } else { one }].clone()),
                town.place * Transform::from_translation(from),
                bevy::light::NotShadowCaster,
            ));
        }
    });
}

// ---- A night out ----

/// Told to the server once done.
const DONE: [&str; 3] = ["merry-beer", "merry-wheel", "merry-fortune"];

#[derive(Resource, Default)]
pub struct Night {
    /// A pint, the great wheel, one's fortune: done once.
    pub done: [bool; 3],
    /// How much was drunk, and is still felt.
    drunk: f32,
    pints: usize,
    /// In a cabin of the wheel, or on the way down from it.
    ride: Option<Ride>,
    /// The fortune wheel: how far turned, how fast, whether one waits for its word.
    turned: f32,
    spin: f32,
    asked: bool,
}

#[derive(Clone, Copy)]
enum Ride {
    Cabin(usize),
    Down,
}

impl Night {
    pub fn riding(&self) -> bool {
        self.ride.is_some()
    }
}

/// Whether the player is up in the great wheel: they do not walk.
pub fn riding(night: Option<Res<Night>>) -> bool {
    night.is_some_and(|n| n.riding())
}

fn remember(session: Res<Session>, mut night: ResMut<Night>) {
    let done = |id: &str| session.welcome.quests_done.iter().any(|q| q == id);
    *night = Night {
        done: DONE.map(done),
        ..default()
    };
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Drink,
    Board,
    Leave,
    Fortune,
}

/// Where one boards the great wheel, on its platform.
const BOARD: Vec3 = Vec3::new(0.0, 1.0, -4.0);

/// What there is to do where one stands, in the city's own frame.
fn act_at(at: Vec3) -> Option<Act> {
    if at.y > 8.0 {
        return None;
    }
    let near = |p: Vec3, reach: f32| at.with_y(0.0).distance(p.with_y(0.0)) < reach;
    let bar = (0..4).any(|k| {
        let a = k as f32 * PI / 2.0 + EIGHTH;
        near(v(a.sin(), 0.0, a.cos()) * 17.0, 4.6)
    }) || (-2..=2).any(|k| near(at_plot(TAVERN, v(k as f32 * 5.0, 0.0, 4.0)), 2.9));
    if bar {
        Some(Act::Drink)
    } else if near(at_plot(WHEEL, BOARD), 5.0) {
        Some(Act::Board)
    } else if near(at_plot(PALACE, v(0.0, 0.0, -14.0)), 6.0) {
        Some(Act::Fortune)
    } else {
        None
    }
}

#[derive(Component)]
struct Hint;
#[derive(Component)]
struct HintText;

fn spawn_hint(mut commands: Commands) {
    commands.spawn((
        InGame,
        Hint,
        ui::Asks(KeyCode::KeyE),
        Visibility::Hidden,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(58.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
            },
            ui::paper(WARM),
            children![
                ui::small_key("E"),
                (HintText, ui::label("", 14.0, 600, BRIGHT)),
            ],
        )],
    ));
}

const TOASTS: [(&str, &str); 7] = [
    (
        "Night lager: cold, golden, gone.",
        "Blonde de nuit : fraîche, dorée, déjà finie.",
    ),
    (
        "The abbey's triple. The monks were right.",
        "La triple de l'abbaye. Les moines avaient raison.",
    ),
    (
        "Volcano stout: it still smokes.",
        "Stout des volcans : elle fume encore.",
    ),
    (
        "Wild lambic. Your left eye closes by itself.",
        "Lambic sauvage. Votre œil gauche se ferme tout seul.",
    ),
    (
        "You explain the Big Rip to the barman. He nods.",
        "Vous expliquez le Big Rip au barman. Il hoche la tête.",
    ),
    (
        "The barman explains the Big Rip to you. It is better.",
        "Le barman vous explique le Big Rip. C'est mieux.",
    ),
    (
        "Ice bock. The ground is moving, or it is you.",
        "Bock de glace. Le sol bouge, ou c'est vous.",
    ),
];

const FORTUNES: [(&str, &str); 12] = [
    (
        "You will find what you look for in the last place you look.",
        "Vous trouverez ce que vous cherchez au dernier endroit où vous chercherez.",
    ),
    (
        "A crystal is thinking of you. It takes its time.",
        "Un cristal pense à vous. Il prend son temps.",
    ),
    (
        "Beware of the third asteroid.",
        "Méfiez-vous du troisième astéroïde.",
    ),
    (
        "The house always wins. The house is you.",
        "La maison gagne toujours. La maison, c'est vous.",
    ),
    (
        "Someone lights a lantern for you at the lighthouse.",
        "Quelqu'un allume une lanterne pour vous, au phare.",
    ),
    (
        "Love, wealth, health: pick two, come back tomorrow.",
        "Amour, richesse, santé : choisissez-en deux, revenez demain.",
    ),
    (
        "A great door will open. Mind the step.",
        "Une grande porte s'ouvrira. Attention à la marche.",
    ),
    (
        "Your ship finds you talk too much.",
        "Votre vaisseau trouve que vous parlez trop.",
    ),
    (
        "An old eye sees you far, very far away.",
        "Un vieil œil vous voit loin, très loin.",
    ),
    (
        "What tears apart may be sown again.",
        "Ce qui se déchire peut se ressemer.",
    ),
    (
        "Free drink! (All drinks are free.)",
        "Un verre offert ! (Tous les verres sont offerts.)",
    ),
    (
        "The wheel has nothing to say. That is rare.",
        "La roue n'a rien à dire. C'est rare.",
    ),
];

#[allow(clippy::too_many_arguments)]
fn amuse(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    session: Res<Session>,
    town: Res<Town>,
    helm: Res<Helm>,
    typing: Res<crate::typing::Typing>,
    compas: Option<Res<crate::compas::Compas>>,
    connection: Option<Res<Connection>>,
    mut night: ResMut<Night>,
    mut toasts: ResMut<Toasts>,
    players: Query<&Transform, With<Player>>,
    mut hints: Query<&mut Visibility, With<Hint>>,
    mut texts: Query<&mut Text, With<HintText>>,
) {
    let dt = time.delta_secs().min(0.1);
    if night.drunk > 0.0 {
        night.drunk = (night.drunk - dt / 25.0).max(0.0);
    }
    let night = &mut *night;
    let finished = |night: &mut Night, k: usize| {
        if !night.done[k] {
            night.done[k] = true;
            if let Some(connection) = &connection {
                connection.send(ClientMessage::QuestDone {
                    quest: DONE[k].to_string(),
                });
            }
        }
    };
    if night.spin != 0.0 {
        night.turned = (night.turned + night.spin * dt) % TAU;
        night.spin *= (-0.55 * dt).exp();
        if night.spin.abs() < 0.12 {
            night.spin = 0.0;
        }
    } else if night.asked {
        night.asked = false;
        // The one under the pointer, at the top.
        let share = (0.25 - night.turned / TAU).rem_euclid(1.0) * 12.0;
        let (en, fr) = FORTUNES[share as usize % FORTUNES.len()];
        toasts.say(Toast {
            icon: ui::Icon::Star,
            kicker: t("THE WHEEL SAYS", "LA ROUE DIT"),
            title: t(en, fr).to_string(),
            color: WARM,
        });
        finished(night, 2);
    }
    let free = helm.ship.is_none()
        && typing.0.is_none()
        && compas.is_none_or(|c| !c.active)
        && town.root.is_some();
    let here = players
        .single()
        .ok()
        .filter(|_| free)
        .map(|at| (town.place.compute_affine().inverse()).transform_point3(at.translation));
    let act = match night.ride {
        Some(Ride::Cabin(_)) => Some(Act::Leave),
        Some(Ride::Down) => None,
        None => here.and_then(act_at),
    }
    .filter(|act| *act != Act::Fortune || (night.spin == 0.0 && !night.asked));
    for mut hint in &mut hints {
        hint.set_if_neq(ui::shown(act.is_some()));
    }
    let Some(act) = act else {
        return;
    };
    for mut text in &mut texts {
        let said = match act {
            Act::Drink => t("Have a pint", "Boire une pinte"),
            Act::Board => t("Go up in the great wheel", "Monter dans la grande roue"),
            Act::Leave => t("Get off", "Descendre"),
            Act::Fortune => t("Ask your fortune", "Tirer la bonne aventure"),
        };
        ui::set_text(&mut text, said);
    }
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    match act {
        Act::Drink => {
            let (en, fr) = TOASTS[night.pints % TOASTS.len()];
            night.pints += 1;
            night.drunk = (night.drunk + 1.0).min(6.0);
            toasts.say(Toast {
                icon: ui::Icon::Star,
                kicker: t("CHEERS!", "SANTÉ !"),
                title: t(en, fr).to_string(),
                color: WARM,
            });
            finished(night, 0);
        }
        Act::Board => {
            // The cabin nearest the ground.
            let now = clock(&session, &time);
            let lowest = (0..CABINS)
                .min_by(|a, b| cabin_at(*a, now).y.total_cmp(&cabin_at(*b, now).y))
                .unwrap_or(0);
            night.ride = Some(Ride::Cabin(lowest));
            finished(night, 1);
        }
        Act::Leave => night.ride = Some(Ride::Down),
        Act::Fortune => {
            // (How hard one pulls: as the clock falls.)
            night.spin = 7.0 + (session.universe_time(&time) * 7.3).fract() as f32 * 5.0;
            night.asked = true;
        }
    }
    let whole = night.done.iter().all(|d| *d);
    if whole && act != Act::Leave && night.pints == 1 && act == Act::Drink {
        toasts.say(Toast {
            icon: ui::Icon::Star,
            kicker: t("MERRYNIGHT", "NUIT-BLANCHE"),
            title: t("You have seen it all. Stay.", "Vous avez tout vu. Restez.").into(),
            color: GO,
        });
    }
}

/// Up in the wheel, the player goes with their cabin; then back down to its foot.
fn ride(
    time: Res<Time>,
    session: Res<Session>,
    town: Res<Town>,
    mut night: ResMut<Night>,
    mut players: Query<(&mut Player, &mut Transform)>,
) {
    let Some(ride) = night.ride else {
        return;
    };
    let Ok((mut player, mut at)) = players.single_mut() else {
        return;
    };
    if town.root.is_none() {
        night.ride = None;
        return;
    }
    let (to, speed) = match ride {
        Ride::Cabin(k) => (cabin_at(k, clock(&session, &time)) + Vec3::Y * 0.02, 7.0),
        Ride::Down => (BOARD, 7.5),
    };
    let to = town.place.transform_point(at_plot(WHEEL, to));
    let off = to - at.translation;
    let step = speed * time.delta_secs().min(0.05);
    player.velocity = Vec3::ZERO;
    player.grounded = true;
    if off.length() <= step {
        at.translation = to;
        if matches!(ride, Ride::Down) {
            night.ride = None;
        }
    } else {
        at.translation += off.normalize() * step;
    }
}

/// What was drunk, felt: the view leans one way, then the other.
fn sway(
    time: Res<Time>,
    night: Res<Night>,
    helm: Option<Res<Helm>>,
    mut cameras: Query<&mut Transform, With<MainCamera>>,
) {
    if night.drunk <= 0.0 || helm.is_some_and(|h| h.ship.is_some()) {
        return;
    }
    let t = time.elapsed_secs();
    let much = night.drunk.min(6.0) / 6.0;
    let roll = 0.16 * much * ((t * 0.9).sin() + 0.4 * (t * 1.7).sin());
    let pitch = 0.05 * much * (t * 1.1 + 1.0).sin();
    for mut camera in &mut cameras {
        camera.rotation *= Quat::from_rotation_z(roll) * Quat::from_rotation_x(pitch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_city_is_built_and_stays_in_its_ground() {
        let start = std::time::Instant::now();
        let mut most = std::time::Duration::ZERO;
        let mut triangles = 0;
        for (make, at, what) in parts() {
            let one = std::time::Instant::now();
            let grid = make();
            let (min, max) = grid.bounds().expect("nothing void");
            if matches!(what, What::Stands) {
                assert!(min.y >= 0.0, "{min}");
                let far = (at.translation + (min + max) / 2.0).xz().length();
                assert!(far < RADIUS + 5.0, "{far}");
            }
            most = most.max(one.elapsed());
            triangles += grid
                .meshes()
                .iter()
                .map(|(_, m)| m.indices().map_or(0, |i| i.len() / 3))
                .sum::<usize>();
        }
        println!("{triangles} triangles, {:?}, one {most:?}", start.elapsed());
        assert!(triangles < 1_500_000, "{triangles}");
    }

    #[test]
    fn one_can_get_to_everything_there_is_to_do() {
        // Standing where each is, one is in no wall.
        let blocks: Vec<(Grid, Transform)> = parts()
            .into_iter()
            .filter(|(_, _, w)| matches!(w, What::Stands))
            .map(|(make, at, _)| (make(), at))
            .collect();
        for (p, act) in [
            (at_plot(TAVERN, v(0.0, FLOOR + 0.1, 3.5)), Act::Drink),
            (at_plot(WHEEL, BOARD + Vec3::Y * 0.1), Act::Board),
            (at_plot(PALACE, v(0.0, FLOOR + 0.1, -15.0)), Act::Fortune),
            (v(0.0, FLOOR + 0.1, 40.0), Act::Leave),
        ] {
            let found = act_at(p);
            assert!(found == Some(act) || (act == Act::Leave && found.is_none()));
            for (grid, at) in &blocks {
                let p = at.compute_affine().inverse().transform_point3(p);
                let room = v(0.3, 0.0, 0.3);
                assert!(
                    !grid.solid_in(p - room, p + room + Vec3::Y * 1.7),
                    "{p} is in a wall"
                );
            }
        }
    }

    #[test]
    fn a_cabin_comes_down_to_the_platform() {
        let lowest = (0..CABINS)
            .map(|k| cabin_at(k, 12.0).y)
            .fold(f32::INFINITY, f32::min);
        assert!((1.0..6.0).contains(&lowest), "{lowest}");
    }
}
