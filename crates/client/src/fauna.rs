//! The life of the worlds beyond the solar system: from little crawlers to giants of eighty metres,
//! of species each world has of its own. They go about their business and take no notice of anyone.
//!
//! Nothing of it is stored or sent: species come from the world's seed, who lives where from the
//! ground's columns, and where each creature is from the universe clock. So everyone sees the same
//! creatures at the same places.
//!
//! The ground is cut into territories of three sizes, for the small, the middling and the giants;
//! those around the view that have a herd show it. Creatures are made of blocks, their parts (legs,
//! necks, tails) moved by what they do.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use mmo_protocol::PlanetKind;
use mmo_protocol::nav::{self, Frame, Site, Way};
use mmo_protocol::procgen::Rng;
use mmo_protocol::terrain::Terrain;

use crate::blocks::Blocks;
use crate::graphics::{Graphics, Param};
use crate::player::{Footing, Player};
use crate::ship::{Helmed, Ship};
use crate::sky::MainCamera;
use crate::space::{Cosmos, Rails, Step, WorldPos, dquat, dvec};
use crate::system::SystemThing;
use crate::{InGame, Screen, Session};

pub struct FaunaPlugin;

impl Plugin for FaunaPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Fauna>()
            .add_systems(OnExit(Screen::Playing), forget)
            .add_systems(
                Update,
                (settle, live)
                    .chain()
                    .in_set(Step::Late)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// The three sizes of creatures: how wide their territories are (the power of two of columns, half
/// a metre each), how far they are seen, how many territories in a hundred have some, how many
/// live together at most, and how many species a world has.
struct Class {
    span: u32,
    seen: f32,
    peopled: u64,
    herd: u64,
    species: usize,
}

const CLASSES: [Class; 3] = [
    Class {
        span: 7,
        seen: 150.0,
        peopled: 62,
        herd: 6,
        species: 13,
    },
    Class {
        span: 9,
        seen: 900.0,
        peopled: 42,
        herd: 5,
        species: 12,
    },
    Class {
        span: 12,
        seen: 6_500.0,
        peopled: 38,
        herd: 3,
        species: 8,
    },
];

/// How a body is built.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Plan {
    /// Low, on many legs.
    Crawler,
    /// Legless, a chain of rings.
    Worm,
    /// On four legs, its head low.
    Grazer,
    /// On four tall legs, its neck higher still.
    Tower,
    /// On two long legs.
    Strider,
    /// Under a dome of shell.
    Shell,
    /// Adrift over the ground, a bag of gas, its threads hanging.
    Drifter,
    /// On wings, high over the ground.
    Flyer,
    /// Upright on two great hind legs, going by leaps.
    Hopper,
    /// A small body high on eight long legs.
    Spider,
    /// Wide and flat under its shell, two claws before it, eyes on stalks.
    Crab,
}

/// What moves a part of a body.
#[derive(Component, Clone, Copy, Debug)]
enum Moves {
    Still,
    /// A leg: when in the stride it swings (0 to 1), and how far.
    Leg {
        when: f32,
        swing: f32,
        long: f32,
    },
    /// A head or a neck: how much it nods.
    Head(f32),
    /// The ring of a chain: how far behind the head.
    Ring(f32),
    Tail,
    /// A thread hanging: its own moment.
    Thread(f32),
    /// A wing: which side it is on, and how quick it beats (radians a second).
    Wing {
        side: f32,
        rate: f32,
    },
}

/// A part of a body, in its voxels: where it is held, its blocks (and those that glow).
struct Limb {
    at: Vec3,
    moves: Moves,
    mesh: Handle<Mesh>,
    glow: Option<Handle<Mesh>>,
}

/// One species of a world.
pub struct Species {
    pub plan: Plan,
    pub name: String,
    /// From nose to tail, metres.
    pub long: f32,
    /// How high its back is, metres.
    pub tall: f32,
    /// How fast it goes, metres a second.
    pace: f32,
    /// Metres in a voxel of it.
    voxel: f32,
    /// How far it goes in one stride, metres.
    stride: f32,
    /// How high it leaps, metres (none but for those that hop).
    hop: f32,
    limbs: Vec<Limb>,
}

/// One creature: who it is, and where it lives.
#[derive(Component)]
pub struct Creature {
    pub class: usize,
    species: usize,
    /// Its home in the site's frame, and how the home is turned there.
    home: Vec3,
    turn: Quat,
    /// How wide it roams, metres, and the moments of its way.
    roams: f32,
    moments: [f64; 5],
    /// Where it is in its stride, and the last place it was drawn at.
    stride: f32,
    last: Vec2,
    grown: f32,
    /// How high the ground was at its front and back, and when it was looked at.
    ground: [f32; 2],
    looked: f64,
    heading: Option<f32>,
    fresh: bool,
}

/// A limb, and the creature it is of.
#[derive(Component)]
struct LimbOf(Entity);

type Den = (usize, u8, u32, u32);

/// The life around the player: the site it is seen from, and the dens shown.
#[derive(Resource, Default)]
pub struct Fauna {
    site: Option<Site>,
    root: Option<Entity>,
    dens: HashMap<Den, Vec<Entity>>,
    /// The species of the world whose beacon it is.
    known: Option<(u16, [Vec<Species>; 3])>,
    matter: Option<[Handle<StandardMaterial>; 2]>,
}

impl Fauna {
    pub fn species(&self, creature: &Creature) -> Option<&Species> {
        self.known.as_ref()?.1[creature.class].get(creature.species)
    }
}

impl Creature {
    /// Its own size against its species'.
    pub fn grown(&self) -> f32 {
        self.grown
    }
}

fn forget(mut fauna: ResMut<Fauna>) {
    // (Its entities go with the game's.)
    *fauna = Fauna::default();
}

/// Whether a world has life: those beyond the solar system that have a ground.
pub fn lives(system: usize, terrain: &Terrain) -> bool {
    system != nav::SOL && terrain.landable()
}

/// Who lives around the view is there, and nobody else.
#[allow(clippy::too_many_arguments)]
fn settle(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    cosmos: Res<Cosmos>,
    graphics: Res<Graphics>,
    mut fauna: ResMut<Fauna>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    roots: Query<&GlobalTransform>,
    flown: Query<&Ship, With<Helmed>>,
    walkers: Query<&Footing, With<Player>>,
) {
    let fauna = &mut *fauna;
    // The ground one is on, or about to land on.
    let frame = match flown.single() {
        Ok(ship) => match ship.warp.map(|w| w.way) {
            Some(Way::Land { site } | Way::Climb { site }) => Some(site),
            Some(Way::Boost) => None,
            None => Some(ship.frame),
        },
        Err(_) => walkers.single().ok().map(|f| f.frame),
    };
    let share = graphics.pick(Param::Life, &[0.0, 0.5, 1.0, 1.6]);
    let world = frame.and_then(|frame| match frame {
        Frame::Ground { body, .. } if share > 0.0 => {
            let (system, _, terrain) = cosmos.nav.body(body)?;
            (system == cosmos.shown && lives(system, &terrain)).then_some((body, frame, terrain))
        }
        _ => None,
    });
    let seen_from = fauna.site.as_ref().map(|s| s.frame);
    if seen_from != world.map(|w| w.1) || graphics.is_changed() {
        if let Some(root) = fauna.root.take() {
            commands.entity(root).try_despawn();
        }
        fauna.dens.clear();
        fauna.site = world.map(|(_, frame, terrain)| Site::new(terrain, frame));
    }
    let Some((body, frame, terrain)) = world else {
        return;
    };
    if fauna.known.as_ref().is_none_or(|(of, _)| *of != body) {
        fauna.known = Some((body, species_of(&terrain, &mut meshes)));
    }
    let matter = fauna
        .matter
        .get_or_insert_with(|| {
            [
                materials.add(StandardMaterial {
                    perceptual_roughness: 0.85,
                    reflectance: 0.25,
                    ..default()
                }),
                materials.add(StandardMaterial {
                    unlit: true,
                    ..default()
                }),
            ]
        })
        .clone();
    let universe = session.universe_time(&time);
    let root = *fauna.root.get_or_insert_with(|| {
        let (at, turn) = cosmos.nav.frame_at(frame, universe);
        commands
            .spawn((
                InGame,
                SystemThing,
                Rails::Frame(frame),
                WorldPos(dvec(at)),
                Transform::from_rotation(dquat(turn)),
                Visibility::default(),
            ))
            .id()
    });
    let (Ok(camera), Ok(place)) = (cameras.single(), roots.get(root)) else {
        // (Placed at the next frame.)
        return;
    };
    let (Some(site), Some((_, known))) = (&fauna.site, &fauna.known) else {
        return;
    };
    let eye = place
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    if eye.length() > 30_000.0 {
        return;
    }
    let Frame::Ground { face, cell, .. } = site.frame_under(eye.x, eye.z) else {
        return;
    };
    let mut wanted = HashSet::new();
    for (class, c) in CLASSES.iter().enumerate() {
        let wide = (1u32 << c.span) as f32 * 0.5;
        let reach = (c.seen / wide).ceil() as i64;
        let den = cell.map(|v| i64::from(v >> c.span));
        let dens = i64::from(Terrain::columns(terrain.deepest()) >> c.span);
        for i in -reach..=reach {
            for j in -reach..=reach {
                let (a, b) = (den[0] + i, den[1] + j);
                let far = ((i * i + j * j) as f32).sqrt() * wide;
                if a >= 0 && b >= 0 && a < dens && b < dens && far <= c.seen + wide {
                    wanted.insert((class, face, a as u32, b as u32));
                }
            }
        }
    }
    fauna.dens.retain(|den, herd| {
        let keep = wanted.contains(den);
        if !keep {
            for creature in herd.drain(..) {
                commands.entity(creature).try_despawn();
            }
        }
        keep
    });
    // A few dens a frame.
    let mut new = 0;
    for den in wanted {
        if fauna.dens.contains_key(&den) {
            continue;
        }
        let herd: Vec<Entity> = herd_of(den, &terrain, site, known, share)
            .into_iter()
            .map(|creature| {
                let species = &known[creature.class][creature.species];
                spawn(&mut commands, root, creature, species, &matter)
            })
            .collect();
        if !herd.is_empty() {
            new += 1;
        }
        fauna.dens.insert(den, herd);
        if new >= 6 {
            break;
        }
    }
}

/// Who lives in a den.
fn herd_of(
    (class, face, i, j): Den,
    terrain: &Terrain,
    site: &Site,
    known: &[Vec<Species>; 3],
    share: f32,
) -> Vec<Creature> {
    let Frame::Ground { body, .. } = site.frame else {
        return Vec::new();
    };
    let c = &CLASSES[class];
    let seed = terrain.seed
        ^ (u64::from(i) << 32 | u64::from(j)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ ((class as u64) << 8 | u64::from(face)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    let mut rng = Rng::new(seed);
    if rng.next_u64() % 100 >= (c.peopled as f32 * share) as u64 {
        return Vec::new();
    }
    let species = (rng.next_u64() % known[class].len() as u64) as usize;
    let of = &known[class][species];
    let many = 1 + rng.next_u64() % c.herd;
    let wide = 1u32 << c.span;
    let mut spot = || (wide / 4) + (rng.next_u64() % u64::from(wide / 2)) as u32;
    let cell = [(i << c.span) + spot(), (j << c.span) + spot()];
    let Some((home, turn)) = site.seen_from_here(Frame::Ground { body, face, cell }) else {
        return Vec::new();
    };
    let roams = wide as f32 * 0.5 * rng.range(0.16, 0.3);
    // A herd goes about together: one way for all, each beside it.
    let ways = [0; 5].map(|_| rng.range64(0.0, std::f64::consts::TAU));
    let room = of.long.max(of.tall * 0.6) * 1.3;
    (0..many)
        .map(|k| {
            let a = k as f32 * 2.4 + rng.unit();
            let r = room * (k as f32).sqrt() * rng.range(0.9, 1.5);
            let mut moments = ways;
            moments[4] += rng.range64(-0.25, 0.25);
            Creature {
                class,
                species,
                home: Vec3::from_array(home)
                    + Quat::from_array(turn) * Vec3::new(a.cos() * r, 0.0, a.sin() * r),
                turn: Quat::from_array(turn).normalize(),
                roams,
                moments,
                stride: rng.unit(),
                last: Vec2::ZERO,
                // The young keep near.
                grown: if k > 0 && rng.unit() < 0.3 {
                    rng.range(0.4, 0.6)
                } else {
                    rng.range(0.85, 1.15)
                },
                ground: [0.0; 2],
                looked: f64::NEG_INFINITY,
                heading: None,
                fresh: true,
            }
        })
        .collect()
}

fn spawn(
    commands: &mut Commands,
    root: Entity,
    creature: Creature,
    species: &Species,
    matter: &[Handle<StandardMaterial>; 2],
) -> Entity {
    let small = creature.class == 0;
    let scale = species.voxel * creature.grown;
    let body = commands
        .spawn((
            creature,
            ChildOf(root),
            Transform::from_scale(Vec3::splat(scale)),
            Visibility::Hidden,
        ))
        .id();
    for limb in &species.limbs {
        let mut part = commands.spawn((
            LimbOf(body),
            limb.moves,
            Held(limb.at),
            ChildOf(body),
            Mesh3d(limb.mesh.clone()),
            MeshMaterial3d(matter[0].clone()),
            Transform::from_translation(limb.at),
        ));
        if small {
            part.insert(NotShadowCaster);
        }
        if let Some(glow) = &limb.glow {
            part.with_child((
                NotShadowCaster,
                Mesh3d(glow.clone()),
                MeshMaterial3d(matter[1].clone()),
            ));
        }
    }
    body
}

/// Where a limb is held, in its body's voxels.
#[derive(Component)]
struct Held(Vec3);

/// Where a creature is from its home at a moment, as it goes about: now on its way, now nearly
/// still.
fn wander(moments: &[f64; 5], roams: f32, pace: f32, at: f64) -> Vec2 {
    let turn = f64::from(pace / roams.max(0.1)) * 0.8;
    // It goes, then rests, several times along its way.
    let rest = turn * 2.6;
    let t = at - 0.92 / rest * (rest * at + moments[4]).sin();
    let s = |k: f64, m: usize| ((turn * k * t + moments[m]) % std::f64::consts::TAU).sin() as f32;
    Vec2::new(
        s(1.0, 0) + 0.45 * s(1.83, 1),
        s(0.87, 2) + 0.45 * s(2.17, 3),
    ) * roams
        * 0.7
}

/// Everyone goes about: placed on the ground by the universe clock, limbs moving as they go.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn live(
    time: Res<Time>,
    session: Res<Session>,
    fauna: Res<Fauna>,
    mut creatures: Query<(Entity, &mut Creature, &mut Transform, &mut Visibility), Without<Ship>>,
    mut limbs: Query<(&LimbOf, &Moves, &Held, &mut Transform), (Without<Creature>, Without<Ship>)>,
    cameras: Query<&GlobalTransform, With<MainCamera>>,
    roots: Query<&GlobalTransform>,
    builds: Query<(&Ship, &Transform)>,
    mut strides: Local<HashMap<Entity, (f32, f32)>>,
) {
    let (Some(site), Some(root), Some((_, known))) = (&fauna.site, fauna.root, &fauna.known) else {
        return;
    };
    let (Ok(camera), Ok(place)) = (cameras.single(), roots.get(root)) else {
        return;
    };
    let eye = place
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    let universe = session.universe_time(&time);
    let dt = time.delta_secs().max(1e-4);
    // What was built there, and the ships: they go round.
    let built: Vec<(Vec2, f32)> = builds
        .iter()
        .filter(|(s, _)| s.frame == site.frame && s.warp.is_none())
        .map(|(s, at)| (at.translation.xz(), s.extent))
        .collect();
    strides.clear();
    for (entity, mut creature, mut at, mut seen) in &mut creatures {
        let creature = &mut *creature;
        let species = &known[creature.class][creature.species];
        let off = wander(&creature.moments, creature.roams, species.pace, universe);
        let mut spot = (creature.home + creature.turn * Vec3::new(off.x, 0.0, off.y)).xz();
        let half = species.long * creature.grown * 0.5;
        for (other, room) in &built {
            let apart = spot - *other;
            let least = room + half + 1.0;
            if apart.length() < least {
                spot = *other + apart.normalize_or(Vec2::X) * least;
            }
        }
        let far = (spot - eye.xz()).length();
        let visible = far < CLASSES[creature.class].seen;
        let gone = if creature.fresh {
            Vec2::ZERO
        } else {
            spot - creature.last
        };
        creature.last = spot;
        let speed = gone.length() / dt;
        // The way it goes, eased; a while ago when it first shows.
        let ahead = if creature.fresh || gone.length() < 1e-5 {
            let soon = wander(
                &creature.moments,
                creature.roams,
                species.pace,
                universe + 0.5,
            ) - off;
            (creature.turn * Vec3::new(soon.x, 0.0, soon.y)).xz()
        } else {
            gone
        };
        if ahead.length() > 1e-5 {
            let want = (-ahead.x).atan2(-ahead.y);
            let now = creature.heading.unwrap_or(want);
            let turn = (want - now + PI).rem_euclid(TAU) - PI;
            let quick = 1.0 - (-dt * 2.5 / (1.0 + species.long * 0.06)).exp();
            creature.heading = Some(now + turn * quick);
        }
        let heading = creature.heading.unwrap_or(0.0);
        // The ground is looked at again as it goes, less often far off.
        let every = 0.12 + f64::from(far) * 0.000_6;
        let stale = universe - creature.looked > every || creature.fresh;
        if visible && stale {
            let nose = Vec2::new(-heading.sin(), -heading.cos()) * half * 0.7;
            let eased = if creature.fresh { 1.0 } else { 0.5 };
            for (k, p) in [spot + nose, spot - nose].into_iter().enumerate() {
                let high = site.height(p.x, p.y);
                creature.ground[k] += (high - creature.ground[k]) * eased;
            }
            creature.looked = universe;
        }
        creature.stride =
            (creature.stride + speed * dt / (species.stride * creature.grown)).fract();
        let [front, back] = creature.ground;
        let slope = ((front - back) / (half * 1.4)).atan().clamp(-0.6, 0.6);
        let aloft = matches!(species.plan, Plan::Drifter | Plan::Flyer);
        let slope = if aloft { 0.0 } else { slope };
        // (Voxels of the ground half a metre high: eased over.)
        let y = front.midpoint(back);
        let high = if creature.fresh {
            y
        } else {
            at.translation.y + (y - at.translation.y) * (1.0 - (-dt * 6.0).exp())
        };
        // Those that hop leap at each stride, the higher the quicker they go.
        let leap = if species.hop > 0.0 {
            let go = (speed / species.pace.max(0.01)).min(1.0);
            (creature.stride * PI).sin().abs() * species.hop * creature.grown * go
        } else {
            0.0
        };
        at.translation = Vec3::new(spot.x, high + leap, spot.y);
        at.rotation = Quat::from_rotation_y(heading) * Quat::from_rotation_x(slope);
        creature.fresh = creature.fresh && !visible;
        seen.set_if_neq(if visible && !creature.fresh {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if visible && far < species.long * 90.0 + 60.0 {
            let effort = (speed / species.pace.max(0.01)).min(1.4);
            strides.insert(entity, (creature.stride, effort));
        }
    }
    let t = (universe % 100_000.0) as f32;
    for (of, moves, held, mut at) in &mut limbs {
        let Some(&(stride, effort)) = strides.get(&of.0) else {
            continue;
        };
        let own = of.0.index_u32() as f32 * 1.7;
        let go = effort.min(1.0);
        let mut to = Transform::from_translation(held.0);
        match *moves {
            Moves::Still => to.translation.y += (t * 1.3 + own).sin() * 0.12,
            Moves::Leg { when, swing, long } => {
                let a = (stride + when) * TAU;
                to.rotation = Quat::from_rotation_x(a.sin() * swing * go);
                to.translation.y += a.cos().max(0.0) * long * 0.14 * go;
            }
            Moves::Head(nod) => {
                let slow = (t * 0.35 + own).sin();
                to.rotation = Quat::from_rotation_y((t * 0.23 + own).sin() * 0.3)
                    * Quat::from_rotation_x(slow * nod * (1.0 - 0.5 * go));
            }
            Moves::Ring(behind) => {
                let a = stride * TAU - behind * 0.9;
                to.translation.x += a.sin() * (0.4 + behind * 0.12) * (0.3 + go);
                to.translation.y += (a * 2.0).sin().max(0.0) * 0.5 * go;
            }
            Moves::Tail => {
                to.rotation = Quat::from_rotation_y(
                    (t * 0.9 + own).sin() * 0.22 + (stride * TAU).sin() * 0.2 * go,
                );
            }
            Moves::Wing { side, rate } => {
                to.rotation = Quat::from_rotation_z(side * ((t * rate + own).sin() * 0.6 + 0.12));
            }
            Moves::Thread(k) => {
                to.rotation = Quat::from_rotation_x((t * 0.7 + k).sin() * 0.16 + 0.14 * go)
                    * Quat::from_rotation_z((t * 0.53 + k * 1.7).sin() * 0.16);
            }
        }
        *at = to;
    }
}

/// A body being shaped, in voxels: its blocks and those that glow.
struct Clay {
    skin: Blocks,
    glow: Blocks,
    lit: bool,
}

/// The colours of a species, and how they lie on it.
#[derive(Clone, Copy)]
struct Coat {
    back: [f32; 3],
    belly: [f32; 3],
    mark: [f32; 3],
    glow: [f32; 3],
    pattern: u64,
    seed: i32,
}

impl Coat {
    /// The colour of a voxel, `up` from -1 under to 1 on its back; what glows, apart.
    fn at(&self, p: IVec3, up: f32) -> ([f32; 3], bool) {
        let chance = crate::voxel::hash(p + IVec3::splat(self.seed), 7) % 1_000;
        let shade = 0.88 + 0.24 * (chance % 100) as f32 / 100.0;
        let marked = match self.pattern {
            0 => (p.z + self.seed).rem_euclid(6) < 2,
            1 => {
                let spot = IVec3::new(p.x.div_euclid(3), p.y.div_euclid(3), p.z.div_euclid(3));
                crate::voxel::hash(spot + IVec3::splat(self.seed), 3).is_multiple_of(4)
            }
            2 => p.x.abs() <= 1,
            3 => p.y.rem_euclid(5) < 2,
            4 => {
                let patch = IVec3::new(p.x.div_euclid(5), p.y.div_euclid(5), p.z.div_euclid(5));
                crate::voxel::hash(patch + IVec3::splat(self.seed), 5).is_multiple_of(3)
            }
            _ => false,
        } && up > -0.1;
        if up > 0.1 && chance < 14 {
            return (self.glow, true);
        }
        let base = if marked {
            self.mark
        } else if up < -0.35 {
            self.belly
        } else {
            self.back
        };
        (base.map(|c| (c * shade).min(1.0)), false)
    }
}

impl Clay {
    fn new() -> Self {
        Clay {
            skin: Blocks::new(1.0),
            glow: Blocks::new(1.0),
            lit: false,
        }
    }

    /// A round mass.
    fn ball(mut self, coat: &Coat, middle: Vec3, r: Vec3) -> Self {
        let low = (middle - r).floor().as_ivec3();
        let high = (middle + r).ceil().as_ivec3();
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    let p = IVec3::new(x, y, z);
                    let off = (p.as_vec3() + 0.5 - middle) / r.max(Vec3::splat(0.5));
                    if off.length() <= 1.0 {
                        let (color, lit) = coat.at(p, off.y);
                        // (What glows is on the skin, not within.)
                        if lit && off.length() > 0.72 {
                            self.glow.add(p, color);
                            self.lit = true;
                        } else {
                            self.skin.add(p, if lit { coat.back } else { color });
                        }
                    }
                }
            }
        }
        self
    }

    /// A beam from one point to another, so thick at each end.
    fn beam(mut self, coat: &Coat, from: Vec3, to: Vec3, thick: [f32; 2]) -> Self {
        let steps = (to - from).length().ceil().max(1.0) as i32 * 2;
        for k in 0..=steps {
            let s = k as f32 / steps as f32;
            let r = thick[0] + (thick[1] - thick[0]) * s;
            self = self.ball(coat, from.lerp(to, s), Vec3::splat(r.max(0.51)));
        }
        self
    }

    /// An eye or a light.
    fn light(mut self, coat: &Coat, at: Vec3) -> Self {
        self.glow.add(at.floor().as_ivec3(), coat.glow);
        self.lit = true;
        self
    }

    fn limb(self, at: Vec3, moves: Moves, meshes: &mut Assets<Mesh>) -> Limb {
        Limb {
            at,
            moves,
            mesh: meshes.add(self.skin.mesh()),
            glow: self.lit.then(|| meshes.add(self.glow.mesh())),
        }
    }
}

fn hue(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = Color::hsl(h.rem_euclid(360.0), s, l).to_linear();
    [c.red, c.green, c.blue]
}

const FIRST: [&str; 14] = [
    "Vor", "Quill", "Mael", "Oss", "Thry", "Kelp", "Ombr", "Syl", "Drak", "Nau", "Gral", "Ister",
    "Pell", "Zeph",
];
const LAST: [&str; 10] = [
    "ax", "ide", "ore", "une", "ops", "el", "ide", "ath", "ion", "ère",
];

/// The species of a world, by size, from its seed.
fn species_of(terrain: &Terrain, meshes: &mut Assets<Mesh>) -> [Vec<Species>; 3] {
    let mut rng = Rng::new(terrain.seed ^ 0xFA0A_11FE);
    // The colours of a world's life go together, against its ground's.
    let tone = match terrain.kind {
        PlanetKind::Molten => 350.0,
        PlanetKind::Ice => 205.0,
        _ => 165.0,
    } + rng.range(-25.0, 25.0);
    [0, 1, 2].map(|class| {
        (0..CLASSES[class].species)
            .map(|k| shape(class, k, tone, &mut rng, meshes))
            .collect()
    })
}

fn shape(
    class: usize,
    index: usize,
    tone: f32,
    rng: &mut Rng,
    meshes: &mut Assets<Mesh>,
) -> Species {
    use Plan::{
        Crab, Crawler, Drifter, Flyer, Grazer, Hopper, Shell, Spider, Strider, Tower, Worm,
    };
    // Each plan in turn, so that a world has of all of them.
    let plans: &[Plan] = match class {
        0 => &[
            Crawler, Flyer, Worm, Spider, Hopper, Shell, Crab, Strider, Crawler, Flyer, Grazer,
            Spider, Worm,
        ],
        1 => &[
            Grazer, Flyer, Strider, Hopper, Drifter, Crab, Shell, Spider, Tower, Crawler, Worm,
            Flyer,
        ],
        _ => &[Tower, Flyer, Shell, Drifter, Crab, Strider, Grazer, Worm],
    };
    let plan = plans[index % plans.len()];
    let high = rng.unit();
    let long = match class {
        0 => 0.25 + 1.0 * high * high,
        1 => 2.2 + 7.0 * high * high,
        _ => 24.0 + 56.0 * high * high,
    };
    // As many voxels along them as their size deserves.
    let n = [20.0, 28.0, 40.0][class] * rng.range(0.85, 1.15);
    // (Thin legs want finer voxels.)
    let n = if matches!(plan, Spider | Crab) {
        n * 1.6
    } else {
        n
    };
    let coat = {
        let h = tone + rng.range(-70.0, 70.0);
        let l = rng.range(0.22, 0.5);
        Coat {
            back: hue(h, rng.range(0.2, 0.65), l),
            belly: hue(h + 18.0, 0.28, (l + 0.25).min(0.8)),
            mark: hue(h + rng.range(90.0, 200.0), 0.6, rng.range(0.25, 0.6)),
            glow: hue(h + rng.range(120.0, 240.0), 1.0, 0.68),
            pattern: rng.next_u64() % 6,
            seed: (rng.next_u64() % 10_000) as i32,
        }
    };
    let mut limbs: Vec<Limb> = Vec::new();
    let horns = rng.next_u64() % 3;
    // One to three pairs of eyes, and feelers now and then.
    let eyes = 1 + rng.next_u64() % 3;
    let feelers = rng.unit() < 0.45;
    let feel = rng.range(1.2, 2.6);
    let head = |r: f32, horns: u64| {
        let mut clay = Clay::new().ball(
            &coat,
            Vec3::new(0.0, 0.0, -r * 0.8),
            Vec3::new(r, r, r * 1.35),
        );
        for e in 0..eyes {
            let (x, y) = (r * (0.75 - e as f32 * 0.12), r * (0.45 - e as f32 * 0.32));
            let z = -r * (1.5 - e as f32 * 0.1);
            clay = clay
                .light(&coat, Vec3::new(x, y, z))
                .light(&coat, Vec3::new(-x - 0.01, y, z));
        }
        if feelers {
            for side in [-1.0, 1.0] {
                let root = Vec3::new(side * r * 0.4, r * 0.7, -r * 1.4);
                let tip = root + Vec3::new(side * r * 0.8, r * feel, -r * feel * 0.9);
                clay = clay.beam(&coat, root, tip, [0.55, 0.5]).light(&coat, tip);
            }
        }
        for side in [-1.0, 1.0] {
            let root = Vec3::new(side * r * 0.5, r * 0.8, -r * 0.5);
            // (Too small a head has none: they would float beside it.)
            clay = match if r > 1.6 { horns } else { 0 } {
                1 => clay.beam(
                    &coat,
                    root,
                    root + Vec3::new(side * r * 0.9, r * 1.6, r * 0.5),
                    [0.8, 0.5],
                ),
                2 if side > 0.0 => {
                    let crest = Vec3::new(0.0, r, -r * 0.2);
                    clay.beam(&coat, crest, crest + Vec3::new(0.0, r, r * 1.6), [1.0, 0.6])
                }
                _ => clay,
            };
        }
        clay
    };
    // How high the back is, how far a stride goes and how high it leaps, in voxels.
    let (tall, stride);
    let mut hop = 0.0;
    match plan {
        Crawler => {
            let (r, up) = (n * rng.range(0.13, 0.2), n * rng.range(0.1, 0.2));
            let pairs = 3 + (rng.next_u64() % 4) as usize;
            let body = Clay::new()
                .ball(&coat, Vec3::ZERO, Vec3::new(r, r * 0.7, n * 0.36))
                .ball(
                    &coat,
                    Vec3::new(0.0, r * 0.25, n * 0.22),
                    Vec3::new(r * 1.25, r * 0.9, n * 0.24),
                );
            limbs.push(body.limb(Vec3::Y * (up + r * 0.4), Moves::Still, meshes));
            limbs.push(head(r * 0.62, horns).limb(
                Vec3::new(0.0, up + r * 0.4, -n * 0.32),
                Moves::Head(0.15),
                meshes,
            ));
            for k in 0..pairs {
                let z = n * (0.3 - 0.56 * k as f32 / (pairs - 1) as f32);
                for side in [-1.0, 1.0] {
                    let knee = Vec3::new(side * r * 1.3, r * 0.5, 0.0);
                    let foot = Vec3::new(side * r * 2.1, -(up + r * 0.4), 0.0);
                    let leg = Clay::new().beam(&coat, Vec3::ZERO, knee, [0.7, 0.6]).beam(
                        &coat,
                        knee,
                        foot,
                        [0.6, 0.5],
                    );
                    let when = (k % 2) as f32 * 0.5 + if side > 0.0 { 0.5 } else { 0.0 };
                    let moves = Moves::Leg {
                        when: when + k as f32 * 0.04,
                        swing: 0.35,
                        long: up + r,
                    };
                    let at = Vec3::new(side * r * 0.6, up + r * 0.4, z);
                    limbs.push(leg.limb(at, moves, meshes));
                }
            }
            (tall, stride) = (up + r * 1.4, n * 0.45);
        }
        Worm => {
            let rings = 7 + (rng.next_u64() % 4) as usize;
            let r = n * rng.range(0.09, 0.15);
            for k in 0..rings {
                let s = k as f32 / (rings - 1) as f32;
                let fat = r * (1.0 - 0.55 * (s * 2.0 - 0.7).abs().powi(2)).max(0.35);
                let at = Vec3::new(0.0, fat * 0.8, n * (s - 0.45));
                let ring = if k == 0 {
                    head(fat * 0.9, horns)
                } else {
                    Clay::new().ball(&coat, Vec3::ZERO, Vec3::new(fat, fat, n * 0.11))
                };
                limbs.push(ring.limb(at, Moves::Ring(k as f32), meshes));
            }
            (tall, stride) = (r * 1.8, n * 0.6);
        }
        Grazer | Tower => {
            let towering = plan == Tower;
            let r = n * rng.range(0.15, 0.22);
            let leg = n * if towering {
                rng.range(0.45, 0.75)
            } else {
                rng.range(0.22, 0.42)
            };
            let thick = r * rng.range(0.24, 0.38);
            let back = leg + r * 0.7;
            let mut body = Clay::new().ball(&coat, Vec3::ZERO, Vec3::new(r, r, n * 0.32));
            if rng.unit() < 0.6 {
                // A hump, or plates along its back.
                for k in 0..5 {
                    let z = n * (0.24 - 0.11 * k as f32);
                    let up = r * (1.0 + 0.5 * (1.0 - (k as f32 - 2.0).abs() * 0.3));
                    body = body.beam(
                        &coat,
                        Vec3::new(0.0, r * 0.6, z),
                        Vec3::new(0.0, up, z + r * 0.3),
                        [1.1, 0.6],
                    );
                }
            }
            limbs.push(body.limb(Vec3::Y * back, Moves::Still, meshes));
            let neck = if towering {
                Vec3::new(0.0, n * rng.range(0.4, 0.8), -n * rng.range(0.2, 0.35))
            } else {
                Vec3::new(0.0, -r * rng.range(-0.4, 0.5), -n * 0.15)
            };
            let up = Clay::new().beam(&coat, Vec3::ZERO, neck, [r * 0.5, r * 0.32]);
            let mut top = head(r * if towering { 0.42 } else { 0.6 }, horns);
            // (The neck and the head in one: they nod together.)
            let base = Vec3::new(0.0, back + r * 0.2, -n * 0.28);
            limbs.push(up.limb(base, Moves::Head(0.05), meshes));
            top = top.light(&coat, Vec3::new(0.0, r * 0.2, -r * 1.2));
            limbs.push(top.limb(base + neck, Moves::Head(0.12), meshes));
            let end = Vec3::new(0.0, -r * 0.6, n * rng.range(0.15, 0.4));
            let mut tail = Clay::new().beam(&coat, Vec3::ZERO, end, [r * 0.35, 0.5]);
            if rng.unit() < 0.4 {
                // Spikes at its end.
                for k in 0..4 {
                    let a = k as f32 * 1.6;
                    let root = end * 0.85;
                    let tip = root + Vec3::new(a.cos(), 0.9, a.sin()) * r * 0.5;
                    tail = tail.beam(&coat, root, tip, [0.7, 0.5]);
                }
            }
            limbs.push(tail.limb(Vec3::new(0.0, back, n * 0.28), Moves::Tail, meshes));
            for (k, (side, z)) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                .into_iter()
                .enumerate()
            {
                let one = Clay::new().beam(
                    &coat,
                    Vec3::ZERO,
                    Vec3::new(side * 0.5, -back + thick * 0.5, 0.0),
                    [thick * 1.25, thick],
                );
                let moves = Moves::Leg {
                    when: [0.0, 0.5, 0.75, 0.25][k],
                    swing: 0.32,
                    long: leg,
                };
                let at = Vec3::new(side * r * 0.62, back, z * n * 0.2);
                limbs.push(one.limb(at, moves, meshes));
            }
            (tall, stride) = (back + r, leg * 1.6);
        }
        Strider => {
            let r = n * rng.range(0.14, 0.2);
            let leg = n * rng.range(0.55, 0.95);
            let body = Clay::new()
                .ball(&coat, Vec3::ZERO, Vec3::new(r, r * 1.05, n * 0.24))
                .beam(
                    &coat,
                    Vec3::new(0.0, 0.0, n * 0.15),
                    Vec3::new(0.0, r * 0.7, n * 0.48),
                    [r * 0.45, 0.6],
                );
            limbs.push(body.limb(Vec3::Y * leg, Moves::Still, meshes));
            let neck = Vec3::new(0.0, n * rng.range(0.1, 0.35), -n * 0.16);
            let up = Clay::new().beam(&coat, Vec3::ZERO, neck, [r * 0.42, r * 0.3]);
            let base = Vec3::new(0.0, leg + r * 0.4, -n * 0.18);
            limbs.push(up.limb(base, Moves::Head(0.05), meshes));
            limbs.push(head(r * 0.5, horns).limb(base + neck, Moves::Head(0.16), meshes));
            for side in [-1.0, 1.0] {
                let knee = Vec3::new(side * 0.4, -leg * 0.5, r * 0.8);
                let foot = Vec3::new(side * 0.6, -leg + 0.6, -r * 0.1);
                let one = Clay::new()
                    .beam(&coat, Vec3::ZERO, knee, [r * 0.42, r * 0.22])
                    .beam(&coat, knee, foot, [r * 0.22, r * 0.18])
                    .beam(
                        &coat,
                        foot,
                        foot + Vec3::new(0.0, 0.0, -r * 0.9),
                        [0.7, 0.5],
                    );
                let moves = Moves::Leg {
                    when: if side > 0.0 { 0.5 } else { 0.0 },
                    swing: 0.5,
                    long: leg,
                };
                limbs.push(one.limb(Vec3::new(side * r * 0.7, leg, 0.0), moves, meshes));
            }
            (tall, stride) = (leg + r, leg * 1.9);
        }
        Shell => {
            let (wide, up) = (n * rng.range(0.32, 0.44), n * rng.range(0.06, 0.14));
            let dome = n * rng.range(0.22, 0.42);
            let shell = Coat {
                back: coat.mark,
                mark: coat.back,
                ..coat
            };
            let mut body = Clay::new();
            // Steps of a dome, flat below.
            for k in 0..=(dome as i32) {
                let s = k as f32 / dome;
                let r = wide * (1.0 - s * s).max(0.0).sqrt();
                body = body.ball(
                    &shell,
                    Vec3::new(0.0, k as f32 + 0.5, 0.0),
                    Vec3::new(r, 0.55, r * 1.15),
                );
            }
            for k in 0..(rng.next_u64() % 7) {
                let a = k as f32 * 2.4;
                let d = wide * 0.5;
                let root = Vec3::new(a.cos() * d, dome * 0.7, a.sin() * d);
                body = body.beam(&shell, root, root * 1.35 + Vec3::Y * dome * 0.3, [1.2, 0.5]);
            }
            limbs.push(body.limb(Vec3::Y * up, Moves::Still, meshes));
            limbs.push(head(n * 0.085 + 0.6, horns).limb(
                Vec3::new(0.0, up + n * 0.05, -wide * 1.15),
                Moves::Head(0.12),
                meshes,
            ));
            for (k, (side, z)) in [
                (-1.0, -1.0),
                (1.0, -1.0),
                (-1.0, 0.0),
                (1.0, 0.0),
                (-1.0, 1.0),
                (1.0, 1.0),
            ]
            .into_iter()
            .enumerate()
            {
                let one = Clay::new().beam(
                    &coat,
                    Vec3::Y * 1.5,
                    Vec3::new(side * 0.5, -up + 0.5, 0.0),
                    [n * 0.06, n * 0.055],
                );
                let moves = Moves::Leg {
                    when: [0.0, 0.5, 0.5, 0.0, 0.0, 0.5][k],
                    swing: 0.4,
                    long: up + 1.0,
                };
                let at = Vec3::new(side * wide * 0.72, up, z * wide * 0.7);
                limbs.push(one.limb(at, moves, meshes));
            }
            (tall, stride) = (up + dome, (up + 1.0) * 2.2);
        }
        Drifter => {
            let r = n * rng.range(0.28, 0.4);
            let over = n * rng.range(0.6, 1.1);
            let mut bag = Clay::new().ball(&coat, Vec3::ZERO, Vec3::new(r, r * 0.75, r * 1.2));
            for k in 0..8 {
                let a = k as f32 / 8.0 * TAU;
                let rim = Vec3::new(a.cos() * r * 0.9, -r * 0.3, a.sin() * r * 1.05);
                bag = bag.light(&coat, rim);
            }
            limbs.push(bag.limb(Vec3::Y * over, Moves::Still, meshes));
            let threads = 5 + (rng.next_u64() % 4) as usize;
            for k in 0..threads {
                let a = k as f32 / threads as f32 * TAU;
                let long = over * rng.range(0.4, 0.75);
                let end = Vec3::new(0.0, -long, 0.0);
                let one = Clay::new()
                    .beam(&coat, Vec3::ZERO, end, [0.8, 0.5])
                    .light(&coat, end);
                let at = Vec3::new(a.cos() * r * 0.6, over - r * 0.5, a.sin() * r * 0.75);
                limbs.push(one.limb(at, Moves::Thread(a * 3.0), meshes));
            }
            (tall, stride) = (over + r * 0.75, n);
        }
        Flyer => {
            let r = n * rng.range(0.09, 0.14);
            let span = n * rng.range(0.45, 0.8);
            let over = n * rng.range(1.2, 2.6);
            let body = Clay::new()
                .ball(&coat, Vec3::ZERO, Vec3::new(r, r * 0.8, n * 0.28))
                .beam(
                    &coat,
                    Vec3::new(0.0, 0.0, n * 0.2),
                    Vec3::new(0.0, r * 0.2, n * rng.range(0.4, 0.6)),
                    [r * 0.5, 0.5],
                );
            limbs.push(body.limb(Vec3::Y * over, Moves::Still, meshes));
            limbs.push(head(r * 0.7, horns).limb(
                Vec3::new(0.0, over + r * 0.2, -n * 0.28),
                Moves::Head(0.1),
                meshes,
            ));
            let rate = 6.0 / long.max(0.1).powf(0.3) * rng.range(0.8, 1.2);
            let sweep = rng.range(0.0, 0.25);
            let wing = Coat {
                back: coat.mark,
                mark: coat.back,
                ..coat
            };
            for side in [-1.0, 1.0] {
                let tip = Vec3::new(side * span, 0.0, n * sweep);
                let one = Clay::new()
                    .beam(&coat, Vec3::ZERO, tip, [r * 0.45, 0.5])
                    .ball(
                        &wing,
                        Vec3::new(side * span * 0.5, 0.0, n * (0.1 + sweep * 0.5)),
                        Vec3::new(span * 0.5, 0.55, n * 0.13),
                    );
                let moves = Moves::Wing { side, rate };
                let at = Vec3::new(side * r * 0.7, over + r * 0.3, -n * 0.05);
                limbs.push(one.limb(at, moves, meshes));
            }
            (tall, stride) = (over + r, n * 0.8);
        }
        Hopper => {
            let r = n * rng.range(0.14, 0.2);
            let leg = n * rng.range(0.25, 0.4);
            let back = leg * 0.9 + r;
            let body = Clay::new()
                .ball(&coat, Vec3::ZERO, Vec3::new(r, r * 1.15, n * 0.2))
                .ball(
                    &coat,
                    Vec3::new(0.0, r * 0.6, -n * 0.1),
                    Vec3::new(r * 0.8, r * 0.9, r * 0.8),
                );
            limbs.push(body.limb(Vec3::Y * back, Moves::Still, meshes));
            let ears = rng.range(0.8, 2.2);
            let mut top = head(r * 0.6, 0);
            for side in [-1.0, 1.0] {
                let root = Vec3::new(side * r * 0.2, r * 0.45, -r * 0.4);
                let tip = root + Vec3::new(side * r * 0.3, r * ears, r * 0.3);
                top = top.beam(&coat, root, tip, [r * 0.16 + 0.5, 0.6]);
            }
            limbs.push(top.limb(
                Vec3::new(0.0, back + r * 1.2, -n * 0.18),
                Moves::Head(0.15),
                meshes,
            ));
            let tail = Clay::new().beam(
                &coat,
                Vec3::ZERO,
                Vec3::new(0.0, -back * 0.6, n * 0.5),
                [r * 0.45, 0.5],
            );
            limbs.push(tail.limb(Vec3::new(0.0, back, n * 0.15), Moves::Tail, meshes));
            for side in [-1.0, 1.0] {
                let knee = Vec3::new(side * 0.3, -leg * 0.45, -r * 0.6);
                let foot = Vec3::new(side * 0.3, -back + 0.5, r * 0.3);
                let hind = Clay::new()
                    .beam(&coat, Vec3::ZERO, knee, [r * 0.55, r * 0.35])
                    .beam(&coat, knee, foot, [r * 0.3, r * 0.2])
                    .beam(
                        &coat,
                        foot,
                        foot + Vec3::new(0.0, 0.0, -r * 1.3),
                        [0.8, 0.6],
                    );
                let moves = Moves::Leg {
                    when: 0.0,
                    swing: 0.45,
                    long: leg,
                };
                limbs.push(hind.limb(Vec3::new(side * r * 0.7, back, n * 0.05), moves, meshes));
                let arm = Clay::new().beam(
                    &coat,
                    Vec3::ZERO,
                    Vec3::new(side * 0.3, -r * 0.9, -r * 0.5),
                    [0.8, 0.55],
                );
                let moves = Moves::Leg {
                    when: 0.5,
                    swing: 0.2,
                    long: r,
                };
                let at = Vec3::new(side * r * 0.6, back + r * 0.2, -n * 0.16);
                limbs.push(arm.limb(at, moves, meshes));
            }
            hop = back * 0.45;
            (tall, stride) = (back + r * 1.6, leg * 2.6);
        }
        Spider => {
            let r = n * rng.range(0.11, 0.16);
            let up = n * rng.range(0.25, 0.45);
            let reach = n * rng.range(0.38, 0.55);
            let body = Clay::new()
                .ball(&coat, Vec3::ZERO, Vec3::new(r, r * 0.8, r * 1.1))
                .ball(
                    &coat,
                    Vec3::new(0.0, r * 0.35, r * 1.9),
                    Vec3::new(r * 1.3, r * 1.1, r * 1.5),
                );
            limbs.push(body.limb(Vec3::Y * up, Moves::Still, meshes));
            limbs.push(head(r * 0.55, 0).limb(
                Vec3::new(0.0, up, -r * 1.0),
                Moves::Head(0.1),
                meshes,
            ));
            for k in 0..4 {
                let z = r * (0.7 - 0.5 * k as f32);
                let fan = (k as f32 - 1.5) * 0.45;
                for side in [-1.0, 1.0] {
                    let out = Vec3::new(side * fan.cos(), 0.0, fan.sin());
                    let knee = out * reach * 0.5 + Vec3::Y * up * 0.8;
                    let foot = out * reach - Vec3::Y * (up - 0.5);
                    let leg = Clay::new().beam(&coat, Vec3::ZERO, knee, [1.1, 0.95]).beam(
                        &coat,
                        knee,
                        foot,
                        [0.95, 0.75],
                    );
                    let when = (k % 2) as f32 * 0.5 + if side > 0.0 { 0.5 } else { 0.0 };
                    let moves = Moves::Leg {
                        when,
                        swing: 0.3,
                        long: up,
                    };
                    let at = Vec3::new(side * r * 0.7, up, z);
                    limbs.push(leg.limb(at, moves, meshes));
                }
            }
            (tall, stride) = (up + r * 1.6, n * 0.5);
        }
        Crab => {
            let wide = n * rng.range(0.22, 0.3);
            let up = n * rng.range(0.08, 0.15);
            let shell = Coat {
                back: coat.mark,
                mark: coat.back,
                ..coat
            };
            let mut body =
                Clay::new().ball(&shell, Vec3::ZERO, Vec3::new(wide, wide * 0.42, wide * 0.7));
            for side in [-1.0, 1.0] {
                let root = Vec3::new(side * wide * 0.3, wide * 0.3, -wide * 0.5);
                let tip = root + Vec3::new(side * 0.5, wide * 0.45, -0.5);
                body = body.beam(&coat, root, tip, [0.6, 0.55]).light(&coat, tip);
            }
            let middle = up + wide * 0.3;
            limbs.push(body.limb(Vec3::Y * middle, Moves::Still, meshes));
            let great = rng.unit() < 0.4;
            for side in [-1.0, 1.0] {
                let big = if great && side > 0.0 { 1.6 } else { 1.0 };
                let elbow = Vec3::new(side * wide * 0.35, 0.0, -wide * 0.45);
                let claw = elbow + Vec3::new(side * wide * 0.1, wide * 0.05, -wide * 0.35);
                let one = Clay::new()
                    .beam(&coat, Vec3::ZERO, elbow, [wide * 0.14, wide * 0.12])
                    .ball(
                        &shell,
                        claw,
                        Vec3::new(wide * 0.2, wide * 0.15, wide * 0.28) * big,
                    )
                    .beam(
                        &shell,
                        claw,
                        claw + Vec3::new(side * wide * 0.1, 0.0, -wide * 0.35 * big),
                        [wide * 0.08 * big, 0.5],
                    );
                let at = Vec3::new(side * wide * 0.65, middle, -wide * 0.5);
                limbs.push(one.limb(at, Moves::Head(0.3), meshes));
            }
            for k in 0..3 {
                let z = wide * (0.35 - 0.35 * k as f32);
                for side in [-1.0, 1.0] {
                    let knee = Vec3::new(side * wide * 0.45, wide * 0.3, 0.0);
                    let foot = Vec3::new(side * wide * 0.85, -middle + 0.5, wide * 0.1);
                    let leg = Clay::new()
                        .beam(&coat, Vec3::ZERO, knee, [wide * 0.08 + 0.5, 0.55])
                        .beam(&coat, knee, foot, [0.6, 0.5]);
                    let when = (k % 2) as f32 * 0.5 + if side > 0.0 { 0.5 } else { 0.0 };
                    let moves = Moves::Leg {
                        when,
                        swing: 0.3,
                        long: middle,
                    };
                    let at = Vec3::new(side * wide * 0.8, middle, z);
                    limbs.push(leg.limb(at, moves, meshes));
                }
            }
            (tall, stride) = (middle + wide * 0.45, wide * 0.8);
        }
    }
    let voxel = long / n;
    let name = format!("{}{}", rng.pick(&FIRST), rng.pick(&LAST));
    // The great are slow for their size, the small quick.
    let quick = match plan {
        Worm => 0.45,
        Shell => 0.35,
        Drifter => 0.5,
        Strider => 1.3,
        Flyer => 2.4,
        Hopper => 1.5,
        Spider => 1.4,
        Crab => 0.7,
        _ => 1.0,
    };
    Species {
        plan,
        name,
        long,
        tall: tall * voxel,
        pace: 0.8 * long.powf(0.45) * quick * rng.range(0.8, 1.2),
        voxel,
        stride: (stride * voxel).max(0.05),
        hop: hop * voxel,
        limbs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxima_b() -> (u16, Terrain) {
        let nav = nav::Nav::new();
        (0..)
            .zip(&nav.beacons)
            .filter(|(_, b)| b.en == "Proxima b")
            .find_map(|(id, _)| Some((id, nav.body(id)?.2)))
            .expect("Proxima b is there")
    }

    #[test]
    fn a_world_has_small_and_giant_species() {
        let mut meshes = Assets::<Mesh>::default();
        let (_, terrain) = proxima_b();
        let known = species_of(&terrain, &mut meshes);
        for (all, class) in known.iter().zip(&CLASSES) {
            assert_eq!(all.len(), class.species);
            let plans: HashSet<Plan> = all.iter().map(|s| s.plan).collect();
            assert!(plans.len() >= 5, "{plans:?}");
            assert!(all.iter().all(|s| s.limbs.len() > 2 && s.tall > 0.0));
        }
        assert!(known[0].iter().all(|s| s.long < 1.5));
        assert!(known[2].iter().all(|s| s.long > 20.0));
        // The same on every machine.
        let again = species_of(&terrain, &mut meshes);
        assert!(
            known
                .iter()
                .flatten()
                .zip(again.iter().flatten())
                .all(|(a, b)| a.name == b.name && a.long == b.long)
        );
    }

    #[test]
    fn only_worlds_beyond_the_sun_have_life() {
        let nav = nav::Nav::new();
        for id in 0..nav.beacons.len() as u16 {
            if let Some((system, _, terrain)) = nav.body(id) {
                assert!(!lives(system, &terrain) || system != nav::SOL);
            }
        }
        assert!(lives(nav::PROXIMA, &proxima_b().1));
    }

    #[test]
    fn a_herd_is_where_it_was_for_everyone_and_goes_smoothly() {
        let mut meshes = Assets::<Mesh>::default();
        let (body, terrain) = proxima_b();
        let known = species_of(&terrain, &mut meshes);
        let n = Terrain::columns(terrain.deepest()) / 2;
        let site = |off: u32| {
            let cell = [n + off, n];
            Site::new(
                terrain,
                Frame::Ground {
                    body,
                    face: 2,
                    cell,
                },
            )
        };
        let (here, there) = (site(0), site(900));
        let mut many = 0;
        for class in 0..3 {
            for k in 0..60 {
                let den = (
                    class,
                    2,
                    (n >> CLASSES[class].span) + k,
                    n >> CLASSES[class].span,
                );
                let a = herd_of(den, &terrain, &here, &known, 1.0);
                let b = herd_of(den, &terrain, &there, &known, 1.0);
                assert_eq!(a.len(), b.len());
                many += a.len();
                let (from, turn) = here.seen_from_here(there.frame).unwrap();
                for (a, b) in a.iter().zip(&b) {
                    let seen = Vec3::from_array(from) + Quat::from_array(turn) * b.home;
                    assert!(seen.distance(a.home) < 2.0, "{seen} {}", a.home);
                }
                for creature in &a {
                    let pace = known[class][creature.species].pace;
                    let at = |t: f64| wander(&creature.moments, creature.roams, pace, t);
                    for s in 0..50 {
                        let t = 4.5e9 + f64::from(s) * 7.3;
                        let step = at(t).distance(at(t + 0.1));
                        assert!(step < pace * 0.1 * 4.0, "{step} for a pace of {pace}");
                    }
                }
            }
        }
        assert!(many > 60, "{many}");
    }
}
