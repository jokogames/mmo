//! What stands far from the station: the powers' own places (the Assembly's house, the Command's
//! citadel, the merry worlds' brewery) and those of the three peoples who are not of the Earth.

use super::*;

/// How far round the angle of a place is, 0 to 1, about the height's axis.
fn round_share(c: Vec3) -> f32 {
    c.z.atan2(c.x).rem_euclid(TAU) / TAU
}

/// The house of the Assembly: a bowl of seats open to the stars, its lectern, its twelve lamps, the
/// ring of its worlds.
pub fn assembly() -> Vec<Piece> {
    let mut all = vec![
        piece(
            || {
                let (mut g, p) = grid(9.0);
                g.shape(v(-720.0, -330.0, -720.0), v(720.0, 330.0, 720.0), |c| {
                    let d = c.xz().length();
                    if !(110.0..700.0).contains(&d) {
                        return None;
                    }
                    // Twelve tiers, each higher; aisles between the worlds' benches.
                    let tier = ((d - 110.0) / 46.0).floor();
                    let top = -190.0 + tier * tier * 2.6;
                    let under = top - 46.0 - tier * 3.0;
                    let share = (round_share(c) * 12.0).fract();
                    // (Open toward who comes.)
                    let gate = c.z > 0.0 && c.x.abs() < 74.0;
                    if gate {
                        return (c.y < -186.0 && c.y > -222.0).then_some(p.deep_blue);
                    }
                    if !(0.035..0.965).contains(&share) {
                        return (c.y > under && c.y < top - 18.0).then_some(p.neon_cyan);
                    }
                    let seat = (d - 110.0) % 46.0;
                    if c.y > under && c.y < top {
                        return Some(if c.y < under + 10.0 {
                            p.steel
                        } else if seat > 34.0 {
                            p.trim
                        } else {
                            p.white
                        });
                    }
                    // The backs of the benches, a lamp here and there on the desks.
                    (seat > 36.0 && c.y < top + 13.0 && c.y > under).then_some(
                        if patch(c, 9.0, 4) < 0.14 {
                            p.window
                        } else {
                            p.deep_blue
                        },
                    )
                });
                // The rim, and the ribs that hold the bowl.
                g.shape(v(-790.0, -420.0, -790.0), v(790.0, 200.0, 790.0), |c| {
                    let d = c.xz().length();
                    let share = (round_share(c) * 24.0).fract();
                    let curve = 120.0 + (c.y + 420.0) / 560.0 * 640.0;
                    let rib = share < 0.09 && (d - curve).abs() < 16.0 && c.y < 140.0;
                    let rim = (712.0..760.0).contains(&d) && (118.0..150.0).contains(&c.y);
                    let gate = c.z > 0.0 && c.x.abs() < 90.0;
                    if gate {
                        None
                    } else if rim {
                        Some(if d > 750.0 { p.neon_cyan } else { p.white })
                    } else {
                        rib.then_some(p.chrome)
                    }
                });
                // The lectern, on its island.
                g.shape(v(-90.0, -330.0, -90.0), v(90.0, -60.0, 90.0), |c| {
                    let d = c.xz().length();
                    let island = c.y < -170.0 && d < 84.0 - (-170.0 - c.y) * 0.45;
                    let desk = c.y < -110.0 && c.y >= -170.0 && d < 22.0;
                    if island {
                        Some(if d > 70.0 { p.neon_amber } else { p.panel })
                    } else {
                        desk.then_some(p.bark)
                    }
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        // The Earth, over the lectern, for nobody to forget where they come from.
        piece(
            || {
                let (mut g, p) = grid(6.0);
                let sea = g.paint([0.05, 0.3, 1.2], Finish::Glow);
                let land = g.paint([0.25, 0.95, 0.35], Finish::Glow);
                let ice = g.paint([1.3, 1.4, 1.5], Finish::Glow);
                g.shape(Vec3::splat(-120.0), Vec3::splat(120.0), |c| {
                    let d = c.length();
                    let on = (108.0..116.0).contains(&d) && (c.y / 6.0) as i32 % 2 == 0;
                    on.then_some(if c.y.abs() > 98.0 {
                        ice
                    } else if waves(c, 38.0, 1.4) > 0.16 {
                        land
                    } else {
                        sea
                    })
                });
                g.fill(v(-3.0, -190.0, -3.0), v(3.0, 190.0, 3.0), p.chrome);
                g
            },
            v(0.0, 130.0, 0.0),
            Motion::Spin(Vec3::Y, 0.06),
        ),
        piece(
            || {
                let (mut g, p) = grid(9.0);
                g.shape(v(-960.0, -14.0, -960.0), v(960.0, 14.0, 960.0), |c| {
                    let d = c.xz().length();
                    (930.0..952.0).contains(&d).then_some(
                        if (round_share(c) * 60.0).fract() < 0.2 {
                            p.neon_cyan
                        } else {
                            p.chrome
                        },
                    )
                });
                g
            },
            v(0.0, 150.0, 0.0),
            Motion::Spin(v(0.18, 1.0, 0.0).normalize(), 0.012),
        ),
    ];
    // A lamp for each of the twelve worlds, each its own colour.
    const WORLDS: [[f32; 3]; 12] = [
        [1.4, 1.2, 1.1],
        [2.6, 2.0, 0.9],
        [0.4, 1.4, 3.2],
        [3.2, 0.9, 0.4],
        [2.4, 1.5, 0.9],
        [2.8, 2.3, 1.2],
        [0.9, 2.4, 2.6],
        [0.4, 0.8, 3.4],
        [2.2, 1.6, 1.4],
        [2.0, 2.2, 2.6],
        [2.6, 1.2, 0.8],
        [2.2, 2.4, 3.0],
    ];
    for (k, color) in WORLDS.into_iter().enumerate() {
        let from = k as f32 / 12.0 * TAU;
        let size = [
            20.0, 26.0, 27.0, 23.0, 54.0, 48.0, 36.0, 35.0, 16.0, 16.0, 16.0, 16.0,
        ][k];
        all.push(piece(
            move || lamp(size, color),
            Vec3::ZERO,
            round(1_120.0, 150.0 + 40.0 * (k as f32).sin(), 0.012, from),
        ));
    }
    all
}

/// The citadel: a star of six bastions, its spire, its fleet in ranks.
pub fn citadel() -> Vec<Piece> {
    let mut all = vec![
        piece(
            || {
                let (mut g, p) = grid(10.0);
                let iron = g.paint([0.055, 0.052, 0.055], Finish::Metal);
                let plate = g.paint([0.11, 0.1, 0.1], Finish::Matte);
                let red = g.paint([4.2, 0.35, 0.2], Finish::Glow);
                g.shape(v(-760.0, -300.0, -760.0), v(760.0, 170.0, 760.0), |c| {
                    let d = c.xz().length();
                    // The star: how far its wall is in that direction.
                    let a = (round_share(c) * 6.0).fract() - 0.5;
                    let point = 1.0 - a.abs() * 2.0;
                    let wall = 330.0 + 400.0 * point.powf(1.6);
                    let slope = (c.y + 300.0).max(0.0) * 0.16;
                    let edge = wall - slope;
                    let below = c.y < -60.0;
                    let edge = if below {
                        edge * (1.0 + (c.y + 60.0) / 300.0 * 0.75)
                    } else {
                        edge
                    };
                    if d > edge || c.y > 60.0 + 70.0 * point {
                        return None;
                    }
                    let skin = edge - d < 24.0 || c.y > 40.0 + 70.0 * point;
                    if !skin {
                        return (c.y > 20.0).then_some(iron);
                    }
                    let band = c.y.rem_euclid(90.0);
                    Some(if band < 10.0 && !below {
                        red
                    } else if a.abs() < 0.03 {
                        p.steel
                    } else if patch(c, 10.0, 8) < 0.02 {
                        p.neon_amber
                    } else if patch(c, 50.0, 3) < 0.4 {
                        plate
                    } else {
                        iron
                    })
                });
                // The spire, blade upon blade, and its fellow below.
                g.shape(v(-150.0, 60.0, -150.0), v(150.0, 1_180.0, 150.0), |c| {
                    let u = (c.y - 60.0) / 1_120.0;
                    let r = 140.0 * (1.0 - u).powf(1.25) + 6.0;
                    let cross = (c.x.abs().min(c.z.abs())) < r * 0.34;
                    let on = c.x.abs().max(c.z.abs()) < r && (cross || u < 0.16);
                    on.then_some(if (c.y / 10.0) as i32 % 12 == 0 {
                        red
                    } else if c.x.abs().max(c.z.abs()) > r - 12.0 {
                        iron
                    } else {
                        plate
                    })
                });
                g.shape(v(-90.0, -960.0, -90.0), v(90.0, -290.0, 90.0), |c| {
                    let u = (-290.0 - c.y) / 670.0;
                    (c.xz().length() < 84.0 * (1.0 - u) + 5.0).then_some(
                        if (c.y / 10.0) as i32 % 9 == 0 {
                            red
                        } else {
                            iron
                        },
                    )
                });
                // The gate, toward who comes, and the sword over it.
                g.shape(v(-90.0, -60.0, 420.0), v(90.0, 330.0, 760.0), |c| {
                    let off = c.z - 470.0;
                    let blade = off.abs() < 12.0
                        && ((c.x.abs() < 13.0 && c.y > 60.0)
                            || (c.x.abs() < 66.0 && (236.0..258.0).contains(&c.y))
                            || (c.x.abs() < 20.0 && c.y > 306.0));
                    blade.then_some(p.chrome)
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        // The great dish that watches, turning.
        piece(
            || {
                let (mut g, p) = grid(8.0);
                let iron = g.paint([0.09, 0.085, 0.09], Finish::Metal);
                g.shape(v(-330.0, -18.0, -330.0), v(330.0, 18.0, 330.0), |c| {
                    let d = c.xz().length();
                    let arm = c.x.abs().min(c.z.abs()) < 14.0 && d < 316.0 && d > 40.0;
                    let ring = (292.0..320.0).contains(&d);
                    (arm || ring).then_some(if ring && (round_share(c) * 36.0).fract() < 0.25 {
                        p.red_light
                    } else {
                        iron
                    })
                });
                g
            },
            v(0.0, 520.0, 0.0),
            Motion::Spin(Vec3::Y, 0.09),
        ),
    ];
    // Forty ships in ranks: wedges, five abreast, in eight files on either side.
    for k in 0..40u32 {
        let (rank, file) = (k / 5, k % 5);
        let side = if rank % 2 == 0 { 1.0 } else { -1.0 };
        let at = v(
            side * (980.0 + file as f32 * 190.0),
            330.0 - (rank / 2) as f32 * 210.0,
            520.0 - file as f32 * 230.0,
        );
        all.push(piece(warship, at, Motion::Bob(0.0)));
    }
    all
}

/// One of the Command's warships: a wedge, a tower, three engines, its nose toward +z.
fn warship() -> Grid {
    let (mut g, p) = grid(6.0);
    let iron = g.paint([0.1, 0.095, 0.1], Finish::Metal);
    let red = g.paint([4.2, 0.35, 0.2], Finish::Glow);
    g.shape(v(-60.0, -30.0, -110.0), v(60.0, 50.0, 116.0), |c| {
        let u = (c.z + 110.0) / 226.0;
        let wide = 54.0 * (1.0 - u).powf(0.8) + 5.0;
        let high = 20.0 * (1.0 - u * 0.75);
        let hull = c.x.abs() < wide && c.y.abs() < high * (1.0 - c.x.abs() / wide * 0.6);
        let tower = c.x.abs() < 12.0 && (-80.0..-40.0).contains(&c.z) && c.y > 0.0 && c.y < 46.0;
        let engine = c.z < -98.0 && (c.x.abs() - 28.0).abs() < 9.0 && c.y.abs() < 8.0;
        if engine {
            Some(p.neon_amber)
        } else if tower && c.y > 34.0 && c.z > -48.0 {
            Some(p.window)
        } else if hull || tower {
            Some(if c.y.abs() < 3.0 && c.x.abs() > wide - 7.0 {
                red
            } else {
                iron
            })
        } else {
            None
        }
    });
    g
}

/// The brewery: a tankard a kilometre high, its stills, its barrels on their way.
pub fn brewery() -> Vec<Piece> {
    let mut all = vec![
        piece(
            || {
                let (mut g, p) = grid(9.0);
                let beer = g.paint([1.7, 0.72, 0.07], Finish::Glow);
                let bubble = g.paint([2.6, 1.7, 0.5], Finish::Glow);
                let foam = g.paint([0.92, 0.88, 0.78], Finish::Matte);
                let cream = g.paint([0.78, 0.7, 0.55], Finish::Matte);
                let copper = g.paint([0.72, 0.28, 0.1], Finish::Metal);
                g.shape(v(-420.0, -500.0, -420.0), v(420.0, 560.0, 420.0), |c| {
                    let d = c.xz().length();
                    // Facets, as thick glass has.
                    let share = (round_share(c) * 14.0).fract();
                    let facet = 330.0 + 12.0 * (share * PI).sin();
                    if c.y < -440.0 {
                        return (d < 372.0).then_some(copper);
                    }
                    if c.y < 330.0 {
                        if d > facet || d < facet - 22.0 {
                            return None;
                        }
                        let hoop = [-300.0, 230.0].iter().any(|h: &f32| (c.y - h).abs() < 16.0);
                        return Some(if hoop || share < 0.08 {
                            copper
                        } else if patch(c, 18.0, 6) < 0.09 {
                            bubble
                        } else {
                            beer
                        });
                    }
                    // The foam, over the brim.
                    let puff = 34.0 * waves(c, 60.0, 3.0) + 20.0 * waves(c, 24.0, 1.0);
                    let dome = v(c.x * 0.52, (c.y - 330.0) * 0.98, c.z * 0.52).length();
                    let inside = dome < 172.0 + puff;
                    let drip = d < 362.0 && c.y < 350.0;
                    (inside || drip).then_some(if waves(c, 30.0, 5.0) > 0.4 {
                        cream
                    } else {
                        foam
                    })
                });
                // Down its side, a little.
                g.shape(v(-380.0, -120.0, -380.0), v(380.0, 340.0, 380.0), |c| {
                    let long = 60.0 + 400.0 * patch(v(round_share(c) * 22.0, 0.0, 0.0), 1.0, 9);
                    let edge = c.xz().length();
                    let on = (340.0..366.0).contains(&edge) && c.y > 340.0 - long * 0.7;
                    (on && patch(v(round_share(c) * 22.0, 0.0, 0.0), 1.0, 2) < 0.45).then_some(foam)
                });
                // The handle.
                g.shape(v(300.0, -330.0, -60.0), v(660.0, 290.0, 60.0), |c| {
                    let q = v((c.x - 340.0) / 1.05, c.y + 20.0, 0.0).length();
                    let on = (q - 235.0).hypot(c.z) < 44.0 && c.x > 330.0;
                    on.then_some(if c.z.abs() < 10.0 {
                        p.neon_amber
                    } else {
                        copper
                    })
                });
                g
            },
            Vec3::ZERO,
            Motion::Still,
        ),
        // The garland: lamps of every colour on a ring.
        piece(
            || {
                let (mut g, p) = grid(8.0);
                let pink = g.paint([3.0, 0.4, 1.8], Finish::Glow);
                g.shape(v(-900.0, -70.0, -900.0), v(900.0, 70.0, 900.0), |c| {
                    let d = c.xz().length();
                    let swag = -46.0 + 92.0 * ((round_share(c) * 24.0).fract() - 0.5).abs();
                    let share = round_share(c) * 120.0;
                    let line = (d - 860.0).abs() < 7.0 && (c.y - swag).abs() < 6.0;
                    let bulb = share.fract() < 0.42 && (d - 860.0).abs() < 14.0;
                    let bulb = bulb && (c.y - swag + 14.0).abs() < 12.0;
                    if bulb {
                        Some(match share as u32 % 4 {
                            0 => p.neon_amber,
                            1 => pink,
                            2 => p.neon_cyan,
                            _ => p.neon_green,
                        })
                    } else {
                        line.then_some(p.bark)
                    }
                });
                g
            },
            v(0.0, 160.0, 0.0),
            Motion::Spin(v(0.1, 1.0, 0.06).normalize(), 0.03),
        ),
    ];
    // The stills round it, joined by their necks.
    for k in 0..4 {
        let a = k as f32 * TAU / 4.0 + 0.6;
        all.push(piece(
            move || {
                let (mut g, p) = grid(7.0);
                let copper = g.paint([0.72, 0.28, 0.1], Finish::Metal);
                g.shape(v(-120.0, -160.0, -120.0), v(120.0, 260.0, 120.0), |c| {
                    let d = c.xz().length();
                    let pot = v(c.x, (c.y + 30.0) * 0.9, c.z).length() < 112.0;
                    let neck = c.y > 40.0 && d < 40.0 - (c.y - 40.0) * 0.13;
                    (pot || neck).then_some(if (c.y + 30.0).abs() < 6.0 {
                        p.neon_amber
                    } else if c.y.rem_euclid(49.0) < 7.0 {
                        p.chrome
                    } else {
                        copper
                    })
                });
                g
            },
            v(a.cos() * 620.0, -210.0, a.sin() * 620.0),
            Motion::Still,
        ));
    }
    // The barrels, in a long line round and down.
    for k in 0..26 {
        let from = k as f32 / 26.0 * TAU;
        all.push(piece(
            barrel,
            Vec3::ZERO,
            round(1_180.0, -260.0 + 90.0 * (from * 2.0).sin(), 0.05, from),
        ));
    }
    all
}

pub fn barrel() -> Grid {
    let (mut g, p) = grid(5.0);
    let wood = g.paint([0.34, 0.16, 0.06], Finish::Matte);
    let wood2 = g.paint([0.26, 0.12, 0.045], Finish::Matte);
    g.shape(v(-36.0, -45.0, -36.0), v(36.0, 45.0, 36.0), |c| {
        let r = 33.0 - (c.y / 45.0).powi(2) * 9.0;
        let hoop = (c.y.abs() - 24.0).abs() < 4.0;
        (c.xz().length() < r).then_some(if hoop {
            p.chrome
        } else if (round_share(c) * 16.0) as i32 % 2 == 0 {
            wood
        } else {
            wood2
        })
    });
    g
}

/// The choir: crystals in two clusters, one for each of the two stars, each ringing at its beat.
pub fn choir() -> Vec<Piece> {
    let mut all = Vec::new();
    for heart in 0..2u32 {
        let side = if heart == 0 { -1.0 } else { 1.0 };
        let color = [[0.5, 2.0, 3.4], [2.8, 0.7, 3.0]][heart as usize];
        for k in 0..9u32 {
            let a = k as f32 * 2.399_963;
            let far = 60.0 * (k as f32).sqrt();
            let tall = 560.0 - 46.0 * k as f32;
            let lean = v(a.cos() * 0.1 * far / 60.0, 1.0, a.sin() * 0.1 * far / 60.0);
            let at = v(
                side * 420.0 + a.cos() * far * 1.3,
                -120.0,
                a.sin() * far * 1.3,
            );
            // The first beats slowly for eyes to see it, the other every 2.77 s, as they do.
            let beat = [1.385, 2.773][heart as usize];
            let mut one = piece(
                move || crystal(tall, 58.0 - 3.0 * k as f32, color, k),
                at,
                Motion::Beat(beat, k as f32 * 0.07),
            );
            one.at.rotation = Quat::from_rotation_arc(Vec3::Y, lean.normalize());
            all.push(one);
        }
    }
    // The string between the two: what they sing on.
    for k in 0..15 {
        let u = k as f32 / 14.0 * 2.0 - 1.0;
        let at = v(u * 420.0, 330.0 - 190.0 * u * u, 0.0);
        let size = 13.0 + 11.0 * (1.0 - u.abs());
        all.push(piece(
            move || {
                let mix = (u + 1.0) / 2.0;
                lamp(size, [0.7 + 2.2 * mix, 2.0 - 1.2 * mix, 3.2])
            },
            at,
            Motion::Beat(2.773, u.abs() * 0.5),
        ));
    }
    // Their shards, singing round.
    for k in 0..18u32 {
        let from = k as f32 / 18.0 * TAU;
        all.push(piece(
            move || crystal(90.0, 15.0, [1.2, 1.6, 3.0], 20 + k),
            Vec3::ZERO,
            round(1_050.0, 120.0 * (from * 3.0).sin(), 0.02, from),
        ));
    }
    all
}

/// A crystal standing on its point: six-sided, lit from within along its edges.
fn crystal(tall: f32, wide: f32, color: [f32; 3], seed: u32) -> Grid {
    let (mut g, _) = grid((wide / 7.0).max(3.0));
    let glow = g.paint(color, Finish::Glow);
    let deep = g.paint(color.map(|c| c * 0.09 + 0.01), Finish::Polished);
    let pale = g.paint(color.map(|c| c * 0.22 + 0.05), Finish::Polished);
    let (lo, hi) = (-tall * 0.5, tall * 0.5);
    g.shape(v(-wide, lo, -wide), v(wide, hi, wide), |c| {
        let u = (c.y - lo) / tall;
        let room = (u / 0.24).min((1.0 - u) / 0.34).min(1.0) * wide;
        let share = (round_share(c) * 6.0).fract() - 0.5;
        let flat = c.xz().length() * (share * PI / 3.0).cos();
        if flat > room * 0.87 {
            return None;
        }
        let ring = (c.y - lo).rem_euclid(tall / 7.0) < tall / 60.0;
        Some(if share.abs() > 0.42 || ring {
            glow
        } else if patch(c, wide * 0.5, seed) < 0.4 {
            pale
        } else {
            deep
        })
    });
    g
}

/// The eye: rings within rings round a pupil, steles round them.
pub fn eye() -> Vec<Piece> {
    let mut all = vec![piece(
        || {
            let (mut g, _) = grid(8.0);
            let gold = g.paint([3.2, 1.9, 0.55], Finish::Glow);
            let ember = g.paint([1.4, 0.42, 0.08], Finish::Glow);
            let black = g.paint([0.004, 0.004, 0.006], Finish::Polished);
            g.shape(v(-270.0, -270.0, -90.0), v(270.0, 270.0, 120.0), |c| {
                let d = c.xy().length();
                let a = c.y.atan2(c.x);
                // A lens: black in the middle, its iris in threads round it.
                let front = 90.0 * (1.0 - (d / 262.0).powi(2)).max(0.0).sqrt();
                if d > 258.0 || c.z > front || c.z < front - 22.0 {
                    return None;
                }
                let slit = (c.x / 46.0).powi(2) + (c.y / 150.0).powi(2) < 1.0;
                Some(if slit {
                    black
                } else if (a * 26.0 + d * 0.05).sin() > 0.35 - d / 900.0 {
                    gold
                } else if (a * 41.0 - d * 0.03).sin() > 0.3 {
                    ember
                } else {
                    black
                })
            });
            g
        },
        Vec3::ZERO,
        Motion::Look,
    )];
    for (k, (radius, thick, rate)) in [
        (340.0f32, 26.0f32, 0.05f32),
        (450.0, 20.0, -0.035),
        (580.0, 30.0, 0.022),
        (760.0, 24.0, -0.014),
    ]
    .into_iter()
    .enumerate()
    {
        let axis = [
            v(1.0, 0.25, 0.0),
            v(0.2, 1.0, 0.1),
            v(0.8, -0.7, 0.2),
            v(0.05, 1.0, 0.3),
        ][k];
        all.push(piece(
            move || {
                let (mut g, p) = grid(9.0);
                let basalt = g.paint([0.05, 0.048, 0.055], Finish::Polished);
                let word = g.paint([2.6, 1.5, 0.45], Finish::Glow);
                let r = radius + thick;
                g.shape(v(-r, -r, -thick), v(r, r, thick), |c| {
                    let d = c.xy().length();
                    if (d - radius).abs() > thick * 0.8 || c.z.abs() > thick * 0.7 {
                        return None;
                    }
                    // Written all over, in a hand nobody reads.
                    let a = c.y.atan2(c.x) * radius / 27.0;
                    let sign = patch(v(a.floor(), k as f32, 0.0), 1.0, 5);
                    let line = (d - radius).abs() < thick * 0.34 && sign < 0.55;
                    Some(if line && a.fract().abs() < 0.6 {
                        word
                    } else if (a / 9.0).fract().abs() < 0.08 {
                        p.chrome
                    } else {
                        basalt
                    })
                });
                g
            },
            Vec3::ZERO,
            Motion::Spin(axis.normalize(), rate),
        ));
    }
    // One stele for each thing they saw to its end.
    for k in 0..44u32 {
        let from = k as f32 * 2.399_963;
        let far = 960.0 + 260.0 * ((k * 37 % 17) as f32 / 17.0);
        let high = ((k * 53 % 29) as f32 / 29.0 - 0.5) * 760.0;
        all.push(piece(
            move || {
                let (mut g, _) = grid(6.0);
                let basalt = g.paint([0.05, 0.048, 0.055], Finish::Polished);
                let word = g.paint([2.2, 1.3, 0.4], Finish::Glow);
                let tall = 60.0 + (k * 29 % 60) as f32;
                g.shape(v(-21.0, -tall, -9.0), v(21.0, tall, 9.0), |c| {
                    let text = c.z.abs() > 5.0
                        && c.x.abs() < 14.0
                        && c.y.rem_euclid(18.0) < 6.0
                        && patch(c, 6.0, k) < 0.6;
                    Some(if text { word } else { basalt })
                });
                g
            },
            Vec3::ZERO,
            round(far, high, 0.006, from),
        ));
    }
    all
}

/// The garden: living lanterns, their threads under them, round the great seed.
pub fn garden() -> Vec<Piece> {
    let mut all = vec![piece(
        || {
            let (mut g, p) = grid(8.0);
            let husk = g.paint([0.16, 0.09, 0.05], Finish::Matte);
            let moss = g.paint([0.06, 0.2, 0.08], Finish::Matte);
            let sap = g.paint([0.6, 3.0, 1.1], Finish::Glow);
            g.shape(v(-230.0, -330.0, -230.0), v(230.0, 330.0, 230.0), |c| {
                // Open like a pod: its ribs, and what grows within.
                let u = c.y / 320.0;
                let r = 200.0 * (1.0 - u * u).max(0.0).sqrt() * (1.0 - 0.25 * u);
                let d = c.xz().length();
                let rib = ((round_share(c) + c.y / 2_600.0) * 9.0).fract();
                if (r - 20.0..r).contains(&d) && rib < 0.46 {
                    return Some(if rib < 0.07 {
                        sap
                    } else if waves(c, 40.0, 2.0) > 0.2 {
                        moss
                    } else {
                        husk
                    });
                }
                let heart = v(c.x, c.y * 0.62, c.z).length() + 13.0 * waves(c, 22.0, 4.0);
                (heart < 92.0).then_some(if heart > 82.0 && patch(c, 16.0, 3) < 0.4 {
                    p.leaf2
                } else {
                    sap
                })
            });
            g
        },
        Vec3::ZERO,
        Motion::Spin(Vec3::Y, 0.02),
    )];
    for k in 0..22u32 {
        let from = k as f32 * 2.399_963;
        let u = (k * 7 % 22) as f32 / 22.0;
        let size = 46.0 + 58.0 * ((k * 13 % 11) as f32 / 11.0);
        let color = [
            [0.4, 2.6, 1.6],
            [2.8, 1.1, 2.0],
            [2.8, 1.8, 0.6],
            [0.8, 1.6, 3.2],
        ][k as usize % 4];
        let at = v(
            from.cos() * (380.0 + 640.0 * u),
            (u - 0.5) * 900.0 * if k % 2 == 0 { 1.0 } else { -0.7 },
            from.sin() * (380.0 + 640.0 * u),
        );
        all.push(piece(
            move || gardener(size, color, k),
            at,
            Motion::Bob(k as f32 * 2.1),
        ));
    }
    // What they sow: seeds going out in a long curl.
    for k in 0..30u32 {
        let from = k as f32 / 30.0 * TAU;
        all.push(piece(
            || lamp(8.0, [1.0, 3.0, 1.4]),
            Vec3::ZERO,
            round(
                300.0 + 24.0 * k as f32,
                -260.0 + 18.0 * k as f32,
                0.04,
                from * 2.0,
            ),
        ));
    }
    all
}

/// One of them: a bell of skin lit from within, its threads trailing.
fn gardener(size: f32, color: [f32; 3], seed: u32) -> Grid {
    let (mut g, _) = grid((size / 11.0).max(4.0));
    let skin = g.paint(color.map(|c| c * 0.14 + 0.02), Finish::Polished);
    let vein = g.paint(color, Finish::Glow);
    let heart = g.paint(color.map(|c| c * 1.4), Finish::Glow);
    let long = size * 3.6;
    g.shape(v(-size, -long, -size), v(size, size, size), |c| {
        let d = c.xz().length();
        if c.y > -size * 0.25 {
            let r = v(c.x, c.y * 1.15, c.z).length();
            if r < size * 0.3 {
                return Some(heart);
            }
            let shell = (size * 0.84..size).contains(&r);
            let line = (round_share(c) * 12.0).fract() < 0.16;
            return shell.then_some(if line || c.y < -size * 0.12 {
                vein
            } else {
                skin
            });
        }
        // Eight threads, waving as they go down, some shorter.
        let k = (round_share(c) * 8.0).floor();
        let a = (k + 0.5) / 8.0 * TAU + 0.35 * (c.y / size * 2.2 + k + seed as f32).sin();
        let far = size * (0.62 + 0.12 * (c.y / size * 1.7).sin());
        let to = v(a.cos() * far, 0.0, a.sin() * far);
        let ends = -long * (0.55 + 0.45 * patch(v(k, 0.0, 0.0), 1.0, seed));
        let thick = size * 0.085;
        (c.y > ends && (c.with_y(0.0) - to).length() < thick && d > 0.0).then_some(
            if (c.y / size * 3.0).fract().abs() < 0.3 {
                vein
            } else {
                skin
            },
        )
    });
    g
}
