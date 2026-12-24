//! The insides of the giant station round the deck ([`mmo_protocol::city`]): the halls near the
//! player are made in the background, each the same every time from its place, and dropped once
//! left. A garden, laboratories, a library, a market, farms, theatres... under lines of light, each
//! building with colours of its own, great panes along its outer walls; and the lifts.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use mmo_protocol::city::{self, Storey, buildings};
use mmo_protocol::deck::{Pose, Role, Tint};
use mmo_protocol::nav::Frame;
use mmo_protocol::procgen::Rng;

use super::futurist::{self, Paints};
use super::{Station, furniture, life};
use crate::player::{Footing, Player};
use crate::voxel::{Finish, Grid, Voxel, VoxelBody, hash};

/// A hall is made when the player is this near it, metres, and dropped beyond the second.
const NEAR: f32 = 34.0;
const FAR: f32 = 60.0;
/// From the floor to the ceiling.
const CEILING: f32 = 6.75;
/// Half the width of the ways left free across a hall.
const WAY: f32 = 3.5;

/// A hall: its building, its storey, its place there.
pub type Place = (usize, u16, [u16; 2]);

/// A hall drawn, one stands in.
#[derive(Component)]
pub struct Hall;

#[derive(Resource, Default)]
pub struct Halls {
    making: HashMap<Place, Task<Grid>>,
    made: HashMap<Place, Entity>,
    people: HashMap<usize, Handle<Mesh>>,
    skin: Option<Handle<StandardMaterial>>,
}

impl Halls {
    /// Whether the hall a place is in is still being made: nothing holds anyone there yet.
    pub fn awaited(&self, at: Vec3) -> bool {
        city::inside(at.to_array()).is_some_and(|hall| !self.made.contains_key(&hall))
    }
}

pub fn forget(mut halls: ResMut<Halls>) {
    *halls = Halls::default();
}

/// How far a point is from a hall (0 inside).
fn distance(hall: Place, at: Vec3) -> f32 {
    let building = &buildings()[hall.0];
    let Some(storey) = building.storey(hall.1) else {
        return f32::INFINITY;
    };
    let middle = Vec3::from(building.hall_middle(&storey, hall.2));
    let half = Vec2::from(storey.pitch()) / 2.0;
    let off = (at - middle).xz().abs() - half;
    // (Another storey is far.)
    off.max(Vec2::ZERO).length()
        + if (at.y - middle.y - 3.0).abs() > 6.0 {
            1e3
        } else {
            0.0
        }
}

#[allow(clippy::too_many_arguments)]
pub fn settle(
    mut commands: Commands,
    mut halls: ResMut<Halls>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    stations: Query<Entity, With<Station>>,
) {
    let (Ok((player, footing)), Ok(station)) = (players.single(), stations.single()) else {
        return;
    };
    let halls = &mut *halls;
    let at = player.translation;
    let here = (footing.frame == Frame::Station)
        .then(|| city::inside(at.to_array()))
        .flatten();
    let gone = |hall: &Place| here.is_none() || distance(*hall, at) > FAR;
    halls.making.retain(|hall, _| !gone(hall));
    halls.made.retain(|hall, entity| {
        let gone = gone(hall);
        if gone && let Ok(mut body) = commands.get_entity(*entity) {
            body.despawn();
        }
        !gone
    });
    let Some((building, k, [x, z])) = here else {
        return;
    };
    let Some(storey) = buildings()[building].storey(k) else {
        return;
    };
    // The one the player is in first, then those round it, a few at a time.
    let mut wanted: Vec<Place> = (-1i32..=1)
        .flat_map(|dx| (-1i32..=1).map(move |dz| [i32::from(x) + dx, i32::from(z) + dz]))
        .filter(|c| (0..2).all(|a| (0..i32::from(storey.halls[a])).contains(&c[a])))
        .map(|c| (building, k, c.map(|v| v as u16)))
        .filter(|hall| distance(*hall, at) < NEAR)
        .collect();
    wanted.sort_by(|a, b| distance(*a, at).total_cmp(&distance(*b, at)));
    for hall in wanted {
        if halls.making.len() < 2
            && !halls.made.contains_key(&hall)
            && !halls.making.contains_key(&hall)
        {
            let task = AsyncComputeTaskPool::get().spawn(async move { build(hall, &storey) });
            halls.making.insert(hall, task);
        }
    }
    let done: Vec<(Place, Grid)> = halls
        .making
        .iter_mut()
        .filter_map(|(hall, task)| Some((*hall, block_on(future::poll_once(task))?)))
        .collect();
    let skin = halls
        .skin
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                perceptual_roughness: 0.7,
                ..default()
            })
        })
        .clone();
    for (hall, grid) in done {
        halls.making.remove(&hall);
        let middle = Vec3::from(buildings()[building].hall_middle(&storey, hall.2));
        let half = Vec2::from(storey.pitch()) / 2.0;
        let entity = commands
            .spawn((
                Hall,
                VoxelBody::new(grid),
                Transform::from_translation(middle),
                Visibility::default(),
                ChildOf(station),
            ))
            .with_children(|inside| {
                let glow = tone(hall.0);
                for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                    inside.spawn((
                        PointLight {
                            color: glow,
                            intensity: 420_000.0 * (half.x * half.y / 676.0).clamp(0.2, 1.4),
                            range: half.max_element() * 1.3 + 6.0,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_xyz(x * half.x, 5.0, z * half.y),
                    ));
                }
                let mut rng = Rng::new(seed(hall) ^ 0x9E0);
                for i in 0..(rng.unit() * 6.0) as usize {
                    let look = (rng.next_u64() % LOOKS as u64) as usize;
                    let mesh = halls
                        .people
                        .entry(look)
                        .or_insert_with(|| meshes.add(someone(look)))
                        .clone();
                    // By the ways, out of them.
                    let along = rng.range(5.0, half.min_element().max(6.0) - 1.0);
                    let sides = [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)][i % 4];
                    let (a, b) = (along * sides.0, 2.9 * sides.1);
                    let place = if i % 2 == 0 {
                        Vec3::new(a, 0.0, b)
                    } else {
                        Vec3::new(b, 0.0, a)
                    };
                    if place.x.abs() > half.x - 1.0 || place.z.abs() > half.y - 1.0 {
                        continue;
                    }
                    inside.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(skin.clone()),
                        Transform::from_translation(place)
                            .with_rotation(Quat::from_rotation_y(rng.range(-3.1, 3.1)))
                            .with_scale(Vec3::splat(rng.range(0.95, 1.05))),
                        bevy::light::NotShadowCaster,
                    ));
                }
            })
            .id();
        halls.made.insert(hall, entity);
    }
}

/// How many people there are to see, all told: each is drawn many times.
const LOOKS: usize = 18;

fn someone(look: usize) -> Mesh {
    let role = [
        Role::Scientist,
        Role::Resident,
        Role::Technician,
        Role::Steward,
        Role::Explorer,
        Role::Medic,
    ][look % 6];
    let pose = [Pose::Standing, Pose::Talking, Pose::Working][look / 6 % 3];
    life::body(role, pose, look)
}

fn seed((building, storey, hall): Place) -> u64 {
    u64::from(hash(
        IVec3::new(building as i32, i32::from(storey), 7),
        u32::from(hall[0]) * 1_000 + u32::from(hall[1]),
    ))
}

/// The light of a building.
fn tone(building: usize) -> Color {
    [
        Color::srgb(0.9, 0.95, 1.0),
        Color::srgb(1.0, 0.92, 0.8),
        Color::srgb(0.85, 1.0, 0.95),
        Color::srgb(1.0, 0.88, 0.95),
        Color::srgb(0.88, 0.92, 1.0),
    ][building % 5]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Concourse,
    Garden,
    Homes,
    Laboratory,
    Library,
    Observatory,
    Market,
    Museum,
    Works,
    Infirmary,
    Farm,
    Archive,
    Lounge,
    Theatre,
}

const KINDS: [Kind; 14] = [
    Kind::Concourse,
    Kind::Garden,
    Kind::Homes,
    Kind::Laboratory,
    Kind::Library,
    Kind::Observatory,
    Kind::Market,
    Kind::Museum,
    Kind::Works,
    Kind::Infirmary,
    Kind::Farm,
    Kind::Archive,
    Kind::Lounge,
    Kind::Theatre,
];

/// A hall's voxels, the middle of its floor at the origin.
fn build(hall: Place, storey: &Storey) -> Grid {
    let mut grid = Grid::new(0.25);
    let p = Paints::new(&mut grid);
    let pane = grid.paint_rgba([0.45, 0.75, 1.0, 0.07], Finish::Glass);
    let mut rng = Rng::new(seed(hall));
    // The hall stands among others of its kind: a storey is a quarter of its building's life.
    let of_storey = hash(IVec3::new(hall.0 as i32, i32::from(hall.1) / 2, 3), 5) as usize;
    let kind = if rng.unit() < 0.45 {
        KINDS[of_storey % KINDS.len()]
    } else {
        *rng.pick(&KINDS)
    };
    let neon = [p.neon_cyan, p.neon_amber, p.neon_green, p.neon_magenta][hall.0 % 4];
    let (ground, inlay) = match kind {
        Kind::Garden | Kind::Farm => (p.pale, p.seam),
        Kind::Works | Kind::Archive => (p.graphite, p.steel),
        Kind::Library | Kind::Theatre => (p.midnight, p.trim),
        Kind::Museum | Kind::Observatory => (p.onyx, p.chrome),
        _ => [(p.panel, p.seam), (p.plate, p.seam), (p.carbon, p.steel)][hall.0 % 3],
    };
    let half = Vec2::from(storey.pitch()) / 2.0;
    let v = Vec3::new;
    // (To the next voxel: no gap to the hall beside.)
    let edge = (half * 4.0).ceil() / 4.0;
    grid.shape(v(-edge.x, -0.5, -edge.y), v(edge.x, 0.0, edge.y), |c| {
        let (x, z) = (c.x.abs(), c.z.abs());
        let way = x.min(z);
        let out = (half - Vec2::new(x, z)).min_element();
        Some(if c.y < -0.25 {
            p.dark_steel
        } else if (WAY - 0.25..WAY).contains(&way) && out > 1.0 {
            neon
        } else if way < WAY || out < 1.0 {
            p.pale
        } else if x.rem_euclid(4.0) < 0.25 || z.rem_euclid(4.0) < 0.25 {
            inlay
        } else {
            ground
        })
    });
    // The ceiling: beams, and lines of light between.
    grid.shape(v(-edge.x, CEILING, -edge.y), v(edge.x, 7.25, edge.y), |c| {
        let (x, z) = (c.x.abs(), c.z.abs());
        let beam = x.rem_euclid(8.0) < 0.5 || z.rem_euclid(8.0) < 0.5;
        if c.y < 7.0 {
            return beam.then_some(p.steel);
        }
        let light = (3.75..4.25).contains(&x.rem_euclid(8.0)) && z.rem_euclid(8.0) > 1.5;
        Some(if light && !beam {
            p.light
        } else {
            p.dark_steel
        })
    });
    walls(&mut grid, &p, pane, neon, hall, storey);
    let lift = storey.has_lift(hall.2);
    if lift {
        booth(&mut grid, &p, Vec3::ZERO, CEILING);
    } else if half.min_element() > 8.0 {
        match rng.next_u64() % 3 {
            0 => futurist::armillary(&mut grid, &p, Vec2::ZERO),
            1 => furniture::holo(&mut grid, &p, Vec2::ZERO, 1.5),
            _ => futurist::urn(&mut grid, &p, Vec2::ZERO, 1.5),
        }
    }
    // What stands in it: in its four corners, between the ways.
    let (lo, hi) = (Vec2::splat(WAY + 0.75), half - 1.75);
    if (hi - lo).min_element() < 3.0 {
        return grid;
    }
    for sign in [
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(-1.0, -1.0),
    ] {
        let (a, b) = (lo * sign, hi * sign);
        furnish(&mut grid, &p, kind, a.min(b), a.max(b), sign, &mut rng);
    }
    grid
}

/// The walls: great panes on the outside, wide openings between one hall and the next.
fn walls(grid: &mut Grid, p: &Paints, pane: Voxel, neon: Voxel, hall: Place, storey: &Storey) {
    let half = Vec2::from(storey.pitch()) / 2.0;
    for axis in 0..2 {
        for side in [-1.0f32, 1.0] {
            let at = hall.2[axis];
            let outer = if side < 0.0 {
                at == 0
            } else {
                at + 1 == storey.halls[axis]
            };
            // Half a metre within the hall, along its edge.
            let (d, l) = (half[axis], half[1 - axis]);
            let (near, far) = (d - 0.5, (d * 4.0).ceil() / 4.0);
            let place = |across: f32, y: f32, along: f32| {
                if axis == 0 {
                    Vec3::new(across, y, along)
                } else {
                    Vec3::new(along, y, across)
                }
            };
            let (a, b) = (place(near * side, 0.0, -l), place(far * side, 7.0, l));
            grid.shape(a.min(b), a.max(b), |c| {
                let (across, along) = if axis == 0 {
                    (c.x.abs(), c.z)
                } else {
                    (c.z.abs(), c.x)
                };
                let post = along.abs().rem_euclid(5.0) < 0.5 || along.abs() > l - 0.75;
                if outer {
                    return if c.y < 1.0 {
                        Some(p.panel)
                    } else if c.y < 1.25 {
                        Some(neon)
                    } else if c.y > 6.25 || post {
                        Some(p.chrome)
                    } else {
                        (across < near + 0.25).then_some(pane)
                    };
                }
                // Between halls: piers, open from one to the next, a lintel lit over them.
                let pier = along.abs() > l - 3.0
                    || (along.abs() > WAY + 1.0 && along.abs().rem_euclid(9.0) < 1.0);
                if pier {
                    Some(if along.abs().rem_euclid(1.0) < 0.25 {
                        p.steel
                    } else {
                        p.panel
                    })
                } else if c.y > 5.5 {
                    Some(if c.y < 5.75 { neon } else { p.gunmetal })
                } else {
                    None
                }
            });
        }
    }
}

/// A lift: a round cabin of chrome and light, its door toward +z, `height` metres high.
pub fn booth(grid: &mut Grid, p: &Paints, at: Vec3, height: f32) {
    let reach = Vec3::new(1.5, height, 1.5);
    grid.shape(at - reach.with_y(0.0), at + reach, |c| {
        let d = c - at;
        let r = d.xz().length();
        if r > 1.5 {
            return None;
        }
        let door = d.z > 0.0 && d.x.abs() < 0.75 && d.y < 2.5;
        if r < 1.2 {
            return (d.y < 0.25 || (d.y > 2.5 && d.y < 2.75)).then_some(p.light);
        }
        if door {
            return (d.y > 0.25).then_some(p.midnight);
        }
        Some(match d.y {
            y if (2.75..3.0).contains(&y) || y < 0.25 => p.neon_cyan,
            y if y > height - 0.5 => p.chrome,
            _ if (d.z.atan2(d.x) * 8.0 / std::f32::consts::PI).rem_euclid(2.0) < 0.5 => p.chrome,
            _ => p.gunmetal,
        })
    });
}

/// One corner of a hall, between two corners of its floor; `sign` tells which it is.
fn furnish(grid: &mut Grid, p: &Paints, kind: Kind, lo: Vec2, hi: Vec2, sign: Vec2, rng: &mut Rng) {
    let size = hi - lo;
    let middle = (lo + hi) / 2.0;
    // Toward the middle of the hall, along z.
    let inward = Vec2::new(0.0, -sign.y);
    let tints = [Tint::Cyan, Tint::Green, Tint::Magenta, Tint::Amber];
    let tint = *rng.pick(&tints);
    // Places in rows, so far apart, with room all round each.
    let spots = |dx: f32, dz: f32| {
        let (nx, nz) = ((size.x / dx).floor() as i32, (size.y / dz).floor() as i32);
        (0..nx).flat_map(move |i| {
            (0..nz).map(move |k| {
                let step = Vec2::new(size.x / nx as f32, size.y / nz as f32);
                lo + step * (Vec2::new(i as f32, k as f32) + 0.5)
            })
        })
    };
    let rect = |at: Vec2, half: Vec2| (at - half, at + half);
    match kind {
        Kind::Concourse => {
            for (i, at) in spots(6.0, 6.0).enumerate() {
                if i % 2 == 0 {
                    futurist::urn(grid, p, at, 1.25);
                } else {
                    futurist::bench(grid, p, at, rng.unit() < 0.5);
                }
            }
        }
        Kind::Garden => {
            for (i, at) in spots(5.5, 5.5).enumerate() {
                match (i + rng.unit().round() as usize) % 4 {
                    0 => futurist::urn(grid, p, at, 1.75),
                    1 => futurist::bench(grid, p, at, i % 2 == 0),
                    _ => {
                        let (a, b) = rect(at, Vec2::new(1.75, 1.75));
                        furniture::plot(grid, p, a, b);
                    }
                }
            }
        }
        Kind::Homes => {
            // Cabins side by side, their doors toward the way.
            let wide = 5.5;
            let n = (size.x / wide).floor().max(1.0);
            for i in 0..n as i32 {
                let x0 = lo.x + size.x / n * i as f32;
                let x1 = x0 + size.x / n;
                let deep = size.y.min(8.0);
                let (z0, z1) = if sign.y > 0.0 {
                    (hi.y - deep, hi.y)
                } else {
                    (lo.y, lo.y + deep)
                };
                let front = if sign.y > 0.0 { z0 } else { z1 };
                let door = (x0 + x1) / 2.0;
                grid.shape(Vec3::new(x0, 0.0, z0), Vec3::new(x1, 3.25, z1), |c| {
                    let wall = (c.x - x0).min(x1 - c.x).min(c.z - z0).min(z1 - c.z);
                    if wall > 0.25 {
                        return (c.y > 3.0).then_some(p.dark_steel);
                    }
                    if (c.z - front).abs() < 0.25 && (c.x - door).abs() < 0.9 && c.y < 2.5 {
                        return None;
                    }
                    Some(if c.y > 3.0 {
                        p.chrome
                    } else if (2.5..2.75).contains(&c.y) {
                        p.neon_amber
                    } else {
                        p.panel
                    })
                });
                let back = middle.with_y(if sign.y > 0.0 { z1 - 1.75 } else { z0 + 1.75 });
                let (a, b) = rect(back.with_x(x0 + 1.25), Vec2::new(0.75, 1.25));
                furniture::cot(grid, p, a, b);
                let (a, b) = rect(back.with_x(x1 - 1.0), Vec2::new(0.5, 0.75));
                furniture::table(grid, p, a, b, 0.75);
            }
        }
        Kind::Laboratory => {
            for (i, at) in spots(4.5, 4.5).enumerate() {
                match i % 3 {
                    0 => furniture::tank(grid, p, at, 0.75, 3.0, tints[(i / 3) % 4]),
                    1 => furniture::console(grid, p, at, inward),
                    _ => {
                        let (a, b) = rect(at, Vec2::new(1.25, 0.5));
                        furniture::table(grid, p, a, b, 1.0);
                    }
                }
            }
        }
        Kind::Library | Kind::Archive => {
            let high = if kind == Kind::Archive { 4.5 } else { 3.0 };
            for (i, at) in spots(7.0, 3.5).enumerate() {
                if kind == Kind::Library && i % 5 == 4 {
                    furniture::sofa(grid, p, at, inward);
                } else {
                    let (a, b) = rect(at, Vec2::new(2.5, 0.5));
                    furniture::rack(grid, p, a, b, high, tint);
                }
            }
        }
        Kind::Observatory => {
            if size.min_element() > 8.0 {
                furniture::telescope(grid, p, middle);
            } else {
                furniture::holo(grid, p, middle, 1.0);
            }
            for x in [-1.0, 1.0] {
                let at = middle + Vec2::new(x * (size.x / 2.0 - 1.5), size.y / 2.0 - 1.0);
                furniture::console(grid, p, at, Vec2::NEG_Y);
            }
        }
        Kind::Market => {
            for (i, at) in spots(6.0, 6.0).enumerate() {
                if i % 3 == 2 {
                    let (a, b) = rect(at, Vec2::splat(0.75));
                    furniture::table(grid, p, a, b, 0.75);
                } else {
                    let (a, b) = rect(at, Vec2::new(1.5, 0.75));
                    futurist::kiosk(grid, p, a, b, inward);
                }
            }
        }
        Kind::Museum => {
            for (i, at) in spots(7.0, 7.0).enumerate() {
                match i % 3 {
                    0 => futurist::statue(grid, p, at, 1.5, 1.5, inward),
                    1 => furniture::holo(grid, p, at, 1.25),
                    _ => futurist::armillary(grid, p, at),
                }
            }
        }
        Kind::Works => {
            for (i, at) in spots(6.0, 5.0).enumerate() {
                let half = Vec2::new(rng.range(1.25, 2.25), 1.25);
                let (a, b) = rect(at, half);
                if i % 4 == 3 {
                    furniture::console(grid, p, at, inward);
                } else {
                    furniture::machine(grid, p, a, b, rng.range(1.75, 4.0));
                }
            }
        }
        Kind::Infirmary => {
            for (i, at) in spots(4.0, 4.5).enumerate() {
                if i % 5 == 4 {
                    furniture::tank(grid, p, at, 0.5, 2.25, Tint::Green);
                } else {
                    let (a, b) = rect(at, Vec2::new(0.5, 1.25));
                    furniture::cot(grid, p, a, b);
                }
            }
        }
        Kind::Farm => {
            for (i, at) in spots(size.x, 3.5).enumerate() {
                if i % 4 == 3 {
                    for x in [-0.3, 0.0, 0.3] {
                        let at = at + Vec2::X * x * size.x;
                        furniture::tank(grid, p, at, 0.75, 3.5, Tint::Green);
                    }
                } else {
                    let (a, b) = rect(at, Vec2::new(size.x / 2.0 - 1.0, 0.9));
                    furniture::plot(grid, p, a, b);
                }
            }
        }
        Kind::Lounge => {
            for at in spots(6.5, 6.5) {
                let (a, b) = rect(at, Vec2::splat(0.75));
                furniture::table(grid, p, a, b, 0.5);
                furniture::sofa(grid, p, at + Vec2::new(0.0, 2.0), Vec2::NEG_Y);
                furniture::sofa(grid, p, at - Vec2::new(0.0, 2.0), Vec2::Y);
            }
        }
        Kind::Theatre => {
            let far = if sign.y > 0.0 { hi.y - 0.5 } else { lo.y + 0.5 };
            let (a, b) = rect(
                middle.with_y(far),
                Vec2::new((size.x / 2.0 - 1.0).min(7.0), 0.25),
            );
            furniture::screen(grid, p, a, b, 5.5);
            for at in spots(4.0, 3.0) {
                if (at.y - far).abs() > 4.0 {
                    furniture::sofa(grid, p, at, Vec2::new(0.0, sign.y));
                }
            }
        }
    }
}

/// The lights of the deck are out of sight from in there: whether a place is in a hall.
pub fn within(at: Vec3) -> bool {
    city::inside(at.to_array()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In every kind of hall, one walks from the lift to each of its sides.
    #[test]
    fn one_steps_out_of_the_lift_and_crosses_the_halls() {
        let mut crossed = 0;
        for (b, building) in buildings().iter().enumerate().step_by(5) {
            for k in (0..building.storeys).step_by(building.storeys as usize / 3 + 1) {
                let storey = building.storey(k).unwrap();
                let hall = (b, k, storey.halls.map(|n| n / 2));
                let grid = build(hall, &storey);
                let clear = |x: f32, z: f32| {
                    let at = Vec3::new(x, 0.0, z);
                    !grid.solid_in(
                        at + Vec3::new(-0.35, 0.02, -0.35),
                        at + Vec3::new(0.35, 1.8, 0.35),
                    ) && grid
                        .floor_under(at.xz() - 0.35, at.xz() + 0.35, 0.3, -0.3)
                        .is_some()
                };
                let half = Vec2::from(storey.pitch()) / 2.0;
                assert!(clear(0.0, 2.3), "{} {k}", building.en);
                if half.min_element() > 6.0 {
                    let mut z = 2.3;
                    while z < half.y - 1.0 {
                        assert!(clear(0.0, z), "{} {k} at {z}", building.en);
                        z += 0.5;
                    }
                    for x in [-half.x + 1.0, half.x - 1.0] {
                        assert!(clear(x, 2.3), "{} {k} at {x}", building.en);
                    }
                }
                crossed += 1;
            }
        }
        assert!(crossed > 20);
    }
}
