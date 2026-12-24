//! The giant station round the deck, as a place one walks in: where its towers, its palace, its
//! rings and its sister stations stand (the game draws them from here), the storeys and the halls
//! in every one of them, and the lifts that lead everywhere. Kilometres of it: nothing is kept,
//! each hall is made again from its place, the same for everyone, by the game of whoever is near.
//!
//! Every building is storeys [`STOREY`] metres high, each cut into halls side by side, open to one
//! another; a lift in the middle one (and every fourth from it) goes to every other storey and
//! building ([`Stop`]). Outside, one walks on the hull, the causeway, the skyways, the sails.
//!
//! Places are metres in the station's frame, its deck at y = 0.

use crate::deck::deck;
use crate::procgen::Rng;
use crate::rules;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, SQRT_2, TAU};
use std::sync::OnceLock;

type V2 = [f32; 2];

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn along(a: V2, way: V2, k: f32) -> V2 {
    [a[0] + way[0] * k, a[1] + way[1] * k]
}

fn dot(a: V2, b: V2) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn far(a: V2, b: V2) -> f32 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// The middle of the deck, in the deck's plane (x, z): everything is laid out round it.
pub const HUB: V2 = [6.0, -100.0];
/// The way the spaceport's mouth looks (-z), as an angle in the deck's plane from +x toward +z.
const AHEAD: f32 = -FRAC_PI_2;
/// The habitat rings, facing the spaceport's mouth (their axis along z): their middle, their
/// radius. The first arches over the view ahead; the second rises behind the Nave.
pub const RINGS: [([f32; 3], f32); 2] = [
    ([HUB[0], -2000.0, -900.0], 2600.0),
    ([HUB[0], -1200.0, -9500.0], 5400.0),
];
/// How thick a ring's rim is (the radius of its tube), as a share of its radius.
pub const RIM: f32 = 0.04;
/// The Nave's middle (x, z), how far its front stands toward the deck from it, and its tiers: from
/// and to which height, how wide and deep (halves).
pub const NAVE: V2 = [HUB[0], -4000.0];
pub const NAVE_FRONT: f32 = 560.0;
pub const NAVE_TIERS: [(f32, f32, f32, f32); 3] = [
    (-1400.0, -200.0, 3100.0, 560.0),
    (-200.0, 420.0, 2500.0, 460.0),
    (420.0, 900.0, 1700.0, 360.0),
];
/// The apron's corners, x then z: the hull the deck is set in.
pub const APRON: (f32, f32, f32, f32) = (-170.0, 190.0, -430.0, 100.0);

/// A tower: where it stands, how wide (half), from which height to which (over the deck).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tower {
    pub at: V2,
    pub half: f32,
    pub foot: f32,
    pub height: f32,
}

impl Tower {
    /// How far its walls are from its middle at a height over the deck; none where it has none.
    pub fn radius(&self, height: f32) -> Option<f32> {
        let share = (height - self.foot) / (self.height - self.foot);
        (0.0..1.0)
            .contains(&share)
            .then(|| self.half * (1.0 - 0.17 * (share * 4.0).floor()))
    }
}

/// Whether a tower standing here would run into the arching ring.
pub fn under_the_arch(at: V2, half: f32) -> bool {
    let ([x, _, z], radius) = RINGS[0];
    let clear = half + radius * RIM + 60.0;
    (at[1] - z).abs() < clear && (at[0] - x).abs() < radius + clear
}

/// A crown of towers round the deck, all round but for the view ahead of the mouth (`gap`
/// radians either side), clear of the arch.
fn crown(
    seed: u64,
    count: usize,
    gap: f32,
    distance: (f32, f32),
    half: (f32, f32),
    (foot, low, high): (f32, f32, f32),
) -> Vec<Tower> {
    let mut rng = Rng::new(seed);
    let jitter = gap * 0.15;
    (0..count)
        .filter_map(|i| {
            let angle = AHEAD
                + gap
                + i as f32 / (count - 1) as f32 * (TAU - 2.0 * gap)
                + rng.range(-jitter, jitter);
            let at = along(
                HUB,
                [angle.cos(), angle.sin()],
                rng.range(distance.0, distance.1),
            );
            let half = rng.range(half.0, half.1);
            let height = rng.range(low, high);
            (!under_the_arch(at, half)).then_some(Tower {
                at,
                half,
                foot,
                height,
            })
        })
        .collect()
}

/// The nearest towers.
pub fn near_crown() -> Vec<Tower> {
    crown(
        0xE7E2,
        13,
        0.55,
        (400.0, 900.0),
        (24.0, 50.0),
        (-240.0, 280.0, 950.0),
    )
}

/// The second crown, farther and higher.
pub fn far_crown() -> Vec<Tower> {
    crown(
        0x51DE,
        20,
        0.35,
        (1400.0, 3300.0),
        (60.0, 140.0),
        (-900.0, 700.0, 2400.0),
    )
}

/// The third, the giants: up to nine kilometres from foot to top.
pub fn outer_crown() -> Vec<Tower> {
    crown(
        0x6A17,
        24,
        0.95,
        (4_200.0, 7_600.0),
        (180.0, 320.0),
        (-2_800.0, 2_600.0, 6_200.0),
    )
}

/// A way between two parts of the station: where it leaves and arrives, inside their walls, and
/// how high its floor is.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub from: V2,
    pub to: V2,
    pub height: f32,
}

/// The skyways between towers that stand next to each other, no farther apart than `reach`, at a
/// share of the lower one's height. None through another tower, nor through the turning arch.
pub fn links(towers: &[Tower], reach: f32, share: f32) -> Vec<Link> {
    towers
        .windows(2)
        .filter(|pair| far(pair[0].at, pair[1].at) < reach)
        .filter_map(|pair| {
            let height = pair[0].height.min(pair[1].height) * share;
            link(&pair[0], &pair[1], height)
        })
        .filter(|link| clear(link, towers.iter()))
        .collect()
}

fn link(a: &Tower, b: &Tower, height: f32) -> Option<Link> {
    let d = far(a.at, b.at).max(1e-3);
    let way = sub(b.at, a.at).map(|v| v / d);
    Some(Link {
        from: along(a.at, way, a.radius(height)? * 0.7),
        to: along(b.at, way, -b.radius(height)? * 0.7),
        height,
    })
}

/// How far a point is from a way.
fn beside(p: V2, from: V2, to: V2) -> f32 {
    let way = sub(to, from);
    let t = (dot(sub(p, from), way) / dot(way, way)).clamp(0.0, 1.0);
    far(along(from, way, t), p)
}

/// Whether a way passes by every tower but those it joins, beside the arch and off the hull.
fn clear<'a>(link: &Link, mut towers: impl Iterator<Item = &'a Tower>) -> bool {
    let (x0, x1, z0, z1) = APRON;
    let passes = (0..=40).all(|k| {
        let [x, z] = along(link.from, sub(link.to, link.from), k as f32 / 40.0);
        let off_hull = x < x0 || x > x1 || z < z0 || z > z1;
        off_hull && !under_the_arch([x, z], 20.0)
    });
    passes
        && towers.all(|t| {
            let joined = far(t.at, link.from) < t.half || far(t.at, link.to) < t.half;
            joined || beside(t.at, link.from, link.to) > t.half * SQRT_2 + 12.0
        })
}

/// The bridges from the hull's edge to the towers nearest it.
pub fn hull_links(towers: &[Tower]) -> Vec<Link> {
    let (x0, x1, z0, z1) = APRON;
    let margin = 18.0;
    let height = -0.5;
    towers
        .iter()
        .filter_map(|t| {
            let from = [
                t.at[0].clamp(x0 + margin, x1 - margin),
                t.at[1].clamp(z0 + margin, z1 - margin),
            ];
            let d = far(from, t.at).max(1e-3);
            let way = sub(t.at, from).map(|v| v / d);
            let link = Link {
                from,
                to: along(t.at, way, -t.radius(height)? * 0.7),
                height,
            };
            let free = towers
                .iter()
                .filter(|o| o.at != t.at)
                .all(|o| beside(o.at, from, link.to) > o.half * SQRT_2 + 12.0);
            (d < 520.0 && free && !under_the_arch(t.at, t.half)).then_some(link)
        })
        .collect()
}

/// The ways from the near crown out to the far one, each tower to the closest there.
pub fn spokes() -> Vec<Link> {
    let (near, wide) = (near_crown(), far_crown());
    near.iter()
        .filter_map(|from| {
            let to = wide
                .iter()
                .min_by(|a, b| far(a.at, from.at).total_cmp(&far(b.at, from.at)))?;
            link(from, to, from.height * 0.4)
        })
        .filter(|link| clear(link, near.iter().chain(&wide)))
        .collect()
}

/// A sister station: a globe, tens of kilometres off.
#[derive(Clone, Copy, Debug)]
pub struct Globe {
    pub center: [f32; 3],
    pub radius: f32,
}

pub fn globes() -> Vec<Globe> {
    let mut rng = Rng::new(0xFA2);
    (0..9)
        .map(|_| {
            let azimuth = rng.range(0.0, TAU);
            let elevation = rng.range(0.08, 1.2);
            let distance = rng.range(11_000.0, 24_000.0);
            Globe {
                center: [
                    HUB[0] + azimuth.cos() * elevation.cos() * distance,
                    elevation.sin() * distance,
                    HUB[1] + azimuth.sin() * elevation.cos() * distance,
                ],
                radius: rng.range(500.0, 1500.0),
            }
        })
        .collect()
}

/// The spires standing on one globe in three.
pub fn spires() -> Vec<Tower> {
    globes()
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 3 == 2)
        .flat_map(|(i, g)| {
            (0..3).map(move |k| {
                let a = k as f32 / 3.0 * TAU + i as f32;
                let foot = g.center[1] + g.radius * 0.8;
                Tower {
                    at: [
                        g.center[0] + a.cos() * g.radius * 0.35,
                        g.center[2] + a.sin() * g.radius * 0.35,
                    ],
                    half: g.radius * 0.18,
                    foot,
                    height: foot + g.radius * 1.2,
                }
            })
        })
        .collect()
}

/// From a storey's floor to the next.
pub const STOREY: f32 = 8.0;
/// Halls are about this wide.
const HALL: f32 = 52.0;
/// A ring's street is cut into lengths of so many metres, each a storey of it: they are set one
/// under the other, for two people in two of them not to be at the same place; the game turns the
/// ring for the one a player is in to be at its lowest.
pub const SECTOR: f32 = 336.0;
pub const SECTOR_DROP: f32 = 16.0;

#[derive(Debug, Clone)]
enum Shape {
    /// Blocks one over the other: from and to which height, how wide and deep inside (halves).
    Blocks(Vec<(f32, f32, V2)>),
    Globe(Globe),
    /// A ring, by its number in [`RINGS`].
    Ring(usize),
}

/// A building of the giant station one can go to.
#[derive(Debug, Clone)]
pub struct Building {
    pub en: String,
    pub fr: String,
    pub at: V2,
    /// The height of its lowest floor.
    pub base: f32,
    pub storeys: u16,
    shape: Shape,
}

/// A storey: how high its floor is, how wide and deep it is (halves), and its halls, across and
/// along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Storey {
    pub y: f32,
    pub half: V2,
    pub halls: [u16; 2],
}

impl Storey {
    /// How wide and deep its halls are.
    pub fn pitch(&self) -> V2 {
        [0, 1].map(|a| 2.0 * self.half[a] / f32::from(self.halls[a]))
    }

    /// Whether a hall has a lift: the middle one, and every fourth from it.
    pub fn has_lift(&self, hall: [u16; 2]) -> bool {
        (0..2).all(|a| (hall[a] + 4 * self.halls[a] - self.halls[a] / 2).is_multiple_of(4))
    }
}

impl Building {
    fn tower(en: String, fr: String, t: &Tower) -> Building {
        let tall = (t.height - t.foot) / 4.0;
        let blocks = (0..4)
            .map(|i| {
                let r = t.half * (1.0 - 0.17 * i as f32);
                // (Square at the foot, eight-sided over it.)
                let inside = (if i == 0 { r * 0.94 } else { r * 0.7 }) - 1.0;
                let y = t.foot + i as f32 * tall;
                (y, y + tall, [inside.max(5.0); 2])
            })
            .collect();
        Building::of_blocks(en, fr, t.at, blocks)
    }

    fn of_blocks(en: String, fr: String, at: V2, blocks: Vec<(f32, f32, V2)>) -> Building {
        let base = blocks.first().map_or(0.0, |b| b.0) + 1.0;
        let top = blocks.last().map_or(0.0, |b| b.1);
        Building {
            en,
            fr,
            at,
            base,
            storeys: ((top - base) / STOREY).floor().max(1.0) as u16,
            shape: Shape::Blocks(blocks),
        }
    }

    /// The ring it is, if it is one.
    pub fn ring(&self) -> Option<usize> {
        match self.shape {
            Shape::Ring(i) => Some(i),
            _ => None,
        }
    }

    pub fn storey(&self, k: u16) -> Option<Storey> {
        if k >= self.storeys {
            return None;
        }
        let y = self.base + f32::from(k) * STOREY;
        let (y, half) = match &self.shape {
            Shape::Blocks(blocks) => {
                let half = blocks
                    .iter()
                    .filter(|(lo, hi, _)| *lo < y + STOREY - 0.5 && *hi > y + 0.5)
                    .map(|(.., half)| *half)
                    .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])?;
                (y, half)
            }
            Shape::Globe(g) => {
                let off = (y - g.center[1])
                    .abs()
                    .max((y + STOREY - g.center[1]).abs());
                let r = (g.radius * g.radius - off * off).max(0.0).sqrt();
                (y, [(r * 0.7 - 2.0).max(6.0); 2])
            }
            Shape::Ring(i) => {
                let deep = RINGS[*i].1 * RIM * 0.68;
                (self.base - f32::from(k) * SECTOR_DROP, [SECTOR / 2.0, deep])
            }
        };
        let halls = half.map(|h| (2.0 * h / HALL).round().max(1.0) as u16);
        Some(Storey { y, half, halls })
    }

    /// The storey and the hall a place is in (its feet there), if it is in this building.
    pub fn hall_at(&self, p: [f32; 3]) -> Option<(u16, [u16; 2])> {
        let k = match self.shape {
            Shape::Ring(_) => ((self.base - p[1] - 0.3) / SECTOR_DROP).ceil(),
            _ => ((p[1] - self.base + 0.3) / STOREY).floor(),
        };
        if !(0.0..f32::from(self.storeys)).contains(&k) {
            return None;
        }
        let k = k as u16;
        let storey = self.storey(k)?;
        if p[1] > storey.y + STOREY {
            return None;
        }
        let pitch = storey.pitch();
        let mut hall = [0; 2];
        for (a, v) in [p[0] - self.at[0], p[2] - self.at[1]]
            .into_iter()
            .enumerate()
        {
            let cell = ((v + storey.half[a]) / pitch[a]).floor();
            if !(0.0..f32::from(storey.halls[a])).contains(&cell) {
                return None;
            }
            hall[a] = cell as u16;
        }
        Some((k, hall))
    }

    /// The middle of a hall's floor.
    pub fn hall_middle(&self, storey: &Storey, hall: [u16; 2]) -> [f32; 3] {
        let pitch = storey.pitch();
        let at =
            [0, 1].map(|a| self.at[a] - storey.half[a] + (f32::from(hall[a]) + 0.5) * pitch[a]);
        [at[0], storey.y, at[1]]
    }
}

/// The names of the towers: people of science and letters, and a few places of tales.
const NAMES: [&str; 64] = [
    "Hypatia",
    "Galileo",
    "Kepler",
    "Curie",
    "Newton",
    "Noether",
    "Einstein",
    "Leavitt",
    "Hubble",
    "Meitner",
    "Sagan",
    "Lovelace",
    "Turing",
    "Copernic",
    "Herschel",
    "Cassini",
    "Payne",
    "Bohr",
    "Hopper",
    "Lemaître",
    "Rubin",
    "Hawking",
    "Franklin",
    "Fermi",
    "Germain",
    "Euler",
    "Gauss",
    "Châtelet",
    "Darwin",
    "Wu",
    "Feynman",
    "Burnell",
    "Tsiolkovski",
    "Verne",
    "Asimov",
    "Clarke",
    "Le Guin",
    "Lem",
    "Borges",
    "Shelley",
    "Huygens",
    "Halley",
    "Messier",
    "Laplace",
    "Poincaré",
    "Ampère",
    "Faraday",
    "Maxwell",
    "Planck",
    "Dirac",
    "Pauli",
    "Ramanujan",
    "Banneker",
    "Tycho",
    "Al-Sufi",
    "Aryabhata",
    "Zu",
    "Shen",
    "Omar",
    "Babylon",
    "Alexandria",
    "Ys",
    "Avalon",
    "Utopia",
];

/// Everything of the giant station one can go in.
pub fn buildings() -> &'static [Building] {
    static ALL: OnceLock<Vec<Building>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        // The Nave: its tiers, its drum, its dome in slices.
        let mut nave: Vec<(f32, f32, V2)> = NAVE_TIERS
            .iter()
            .map(|(y0, y1, hx, hz)| (*y0, *y1, [hx - 18.0, hz - 18.0]))
            .collect();
        nave.push((900.0, 1_140.0, [560.0 * 0.7 - 12.0; 2]));
        for k in 0..12 {
            let (lo, hi) = (k as f32 * 50.0, (k + 1) as f32 * 50.0);
            let r = 600.0 * (1.0 - (hi / 700.0f32).powi(2)).max(0.0).sqrt();
            nave.push((1_140.0 + lo, 1_140.0 + hi, [r * 0.7 - 12.0; 2]));
        }
        all.push(Building::of_blocks(
            "The Nave".into(),
            "La Nef".into(),
            NAVE,
            nave,
        ));
        for (side, en, fr) in [
            (-1.0f32, "West campanile", "Campanile ouest"),
            (1.0, "East campanile", "Campanile est"),
        ] {
            let tower = Tower {
                at: [NAVE[0] + side * 2850.0, NAVE[1]],
                half: 200.0,
                foot: -1400.0,
                height: 2000.0,
            };
            let mut campanile = Building::tower(en.into(), fr.into(), &tower);
            // (Its foot is within the Nave's lowest tier: its own floors are over it.)
            let under = ((NAVE_TIERS[0].1 + 10.0 - campanile.base) / STOREY).ceil();
            campanile.base += under * STOREY;
            campanile.storeys -= under as u16;
            all.push(campanile);
        }
        let (x0, x1, z0, _) = APRON;
        for (x, en, fr) in [
            (x0 + 12.0, "West lighthouse", "Phare ouest"),
            (x1 - 12.0, "East lighthouse", "Phare est"),
        ] {
            all.push(Building::of_blocks(
                en.into(),
                fr.into(),
                [x, z0 + 12.0],
                vec![(0.0, 96.0, [6.0; 2])],
            ));
        }
        let mut names = NAMES.iter();
        let mut tower = |t: &Tower| {
            let name = names.next().copied().unwrap_or("Terra Nova");
            Building::tower(format!("{name} Tower"), format!("Tour {name}"), t)
        };
        for t in near_crown()
            .iter()
            .chain(&far_crown())
            .chain(&outer_crown())
        {
            all.push(tower(t));
        }
        for (i, (en, fr)) in [
            ("The Arch, habitat ring", "L'Arche, anneau d'habitation"),
            ("The Great Ring", "Le Grand Anneau"),
        ]
        .iter()
        .enumerate()
        {
            let (center, radius) = RINGS[i];
            all.push(Building {
                en: en.to_string(),
                fr: fr.to_string(),
                at: [center[0], center[2]],
                base: center[1] - radius * (1.0 + RIM * 0.45),
                storeys: (TAU * radius / SECTOR).round() as u16,
                shape: Shape::Ring(i),
            });
        }
        for (i, g) in globes().iter().enumerate() {
            let base = g.center[1] - g.radius * 0.9;
            all.push(Building {
                en: format!("Sister station {}", i + 1),
                fr: format!("Station sœur {}", i + 1),
                at: [g.center[0], g.center[2]],
                base,
                storeys: (g.radius * 1.8 / STOREY) as u16,
                shape: Shape::Globe(*g),
            });
        }
        for (i, t) in spires().iter().enumerate() {
            let sister = i / 3 * 3 + 3;
            let k = i % 3 + 1;
            let mut spire = Building::tower(
                format!("Sister station {sister}, spire {k}"),
                format!("Station sœur {sister}, flèche {k}"),
                t,
            );
            // (Its foot is in the globe, whose floors go higher there.)
            let globe = globes()[sister - 1];
            let top = globe.center[1] + globe.radius * 0.9 + 10.0;
            let under = ((top - spire.base) / STOREY).ceil();
            spire.base += under * STOREY;
            spire.storeys -= under as u16;
            all.push(spire);
        }
        all
    })
}

/// The building a place is in, its storey and its hall.
pub fn inside(p: [f32; 3]) -> Option<(usize, u16, [u16; 2])> {
    buildings()
        .iter()
        .enumerate()
        .find_map(|(i, b)| b.hall_at(p).map(|(k, hall)| (i, k, hall)))
}

/// A place outside one can walk at, and the lift there.
#[derive(Debug, Clone)]
pub struct Terrace {
    pub en: String,
    pub fr: String,
    /// Over the ground there, some metres at most.
    pub at: [f32; 3],
}

pub fn terraces() -> &'static [Terrace] {
    static ALL: OnceLock<Vec<Terrace>> = OnceLock::new();
    ALL.get_or_init(|| {
        let terrace = |en: &str, fr: &str, at| Terrace {
            en: en.into(),
            fr: fr.into(),
            at,
        };
        let front = NAVE[1] + NAVE_FRONT;
        let mut all = vec![
            terrace("The prow", "La proue", [HUB[0], 0.5, -340.0]),
            terrace(
                "The causeway",
                "La chaussée",
                [HUB[0] + 12.0, 1.0, -1_900.0],
            ),
            terrace(
                "The Nave's lower terrace",
                "Terrasse basse de la Nef",
                [HUB[0], -190.0, front - 50.0],
            ),
            terrace(
                "The Nave's upper terrace",
                "Terrasse haute de la Nef",
                [HUB[0], 426.0, front - 150.0],
            ),
            terrace(
                "West solar sails",
                "Voiles solaires ouest",
                [HUB[0] - 1_760.0, 1_522.0, -400.0 - 160.0],
            ),
            terrace(
                "East solar sails",
                "Voiles solaires est",
                [HUB[0] + 1_760.0, 1_522.0, -400.0 - 160.0],
            ),
        ];
        // The skyways: in the middle of each.
        let (near, wide) = (near_crown(), far_crown());
        let mut ways = hull_links(&near);
        ways.extend(links(&near, 700.0, 0.55));
        let fine = ways.len();
        ways.extend(links(&wide, 1_700.0, 0.45));
        ways.extend(spokes());
        for (i, way) in ways.iter().enumerate() {
            let [x, z] = along(way.from, sub(way.to, way.from), 0.5);
            // (The floors of the wide ones are of thicker blocks.)
            let up = if i < fine { 2.6 } else { 12.0 };
            all.push(terrace(
                &format!("Skyway {}", i + 1),
                &format!("Passerelle {}", i + 1),
                [x, way.height + up, z],
            ));
        }
        all
    })
}

/// Where a lift stops.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stop {
    /// On the deck, by its number in [`deck_lifts`].
    Deck(u8),
    /// A storey of a building, in its middle hall.
    Storey { building: u16, storey: u16 },
    /// Outside, by its number in [`terraces`].
    Terrace(u16),
}

/// How far from a lift one can call it, metres.
pub const REACH: f32 = 4.0;

/// The deck's lifts: one by where people arrive, one deep in the station.
pub fn deck_lifts() -> &'static [[f32; 3]] {
    static ALL: OnceLock<Vec<[f32; 3]>> = OnceLock::new();
    ALL.get_or_init(|| {
        let deck = deck();
        // Room all round, for nobody to be shut in.
        let free = |x: f32, z: f32| {
            deck.on_deck(x, z, 2.6)
                && (0..12).all(|k| {
                    let a = k as f32 / 12.0 * TAU;
                    let (x, z) = (x + a.cos() * 1.9, z + a.sin() * 1.9);
                    deck.walkable(x, z, 0.6)
                })
                && deck.walkable(x, z, 1.0)
        };
        let [x, _, z] = rules::ARRIVAL;
        [[x + 7.0, z], [x, z + 90.0]]
            .into_iter()
            .filter_map(|[x, z]| {
                (0..1_200).find_map(|k| {
                    let (a, r) = (k as f32 * 2.4, 0.6 * (k as f32).sqrt());
                    let at = [x + a.cos() * r, z + a.sin() * r];
                    free(at[0], at[1]).then_some([at[0], 0.0, at[1]])
                })
            })
            .collect()
    })
}

impl Stop {
    /// Where its lift stands; none if there is no such stop.
    pub fn at(self) -> Option<[f32; 3]> {
        match self {
            Stop::Deck(i) => deck_lifts().get(i as usize).copied(),
            Stop::Storey { building, storey } => {
                let building = buildings().get(building as usize)?;
                let storey = building.storey(storey)?;
                Some(building.hall_middle(&storey, storey.halls.map(|n| n / 2)))
            }
            Stop::Terrace(i) => terraces().get(i as usize).map(|t| t.at),
        }
    }

    /// Where one steps out of it.
    pub fn exit(self) -> Option<[f32; 3]> {
        self.at().map(|[x, y, z]| [x, y + 0.05, z + 2.3])
    }
}

/// The lift one can call from a place (one's feet there), and where it stands.
pub fn lift_near(p: [f32; 3]) -> Option<(Stop, [f32; 3])> {
    let near = |at: &[f32; 3], room: f32| {
        (at[0] - p[0]).hypot(at[2] - p[2]) < REACH && (at[1] - p[1]).abs() < room
    };
    if let Some((i, k, hall)) = inside(p) {
        let building = &buildings()[i];
        let storey = building.storey(k)?;
        let at = building.hall_middle(&storey, hall);
        let stop = Stop::Storey {
            building: i as u16,
            storey: k,
        };
        return (storey.has_lift(hall) && near(&at, 2.0)).then_some((stop, at));
    }
    let deck = (0u8..).zip(deck_lifts());
    let outside = (0u16..).zip(terraces());
    deck.map(|(i, at)| (Stop::Deck(i), *at, 2.0))
        .chain(outside.map(|(i, t)| (Stop::Terrace(i), t.at, 14.0)))
        .find(|(_, at, room)| near(at, *room))
        .map(|(stop, at, _)| (stop, at))
}

/// Before the closest lift of the storey a place is in.
pub fn way_to_lift(p: [f32; 3]) -> Option<[f32; 3]> {
    let (i, k, hall) = inside(p)?;
    let building = &buildings()[i];
    let storey = building.storey(k)?;
    let mut to = [0; 2];
    for a in 0..2 {
        let (n, h) = (i32::from(storey.halls[a]), i32::from(hall[a]));
        let first = (n / 2) % 4;
        to[a] = (0..n)
            .filter(|c| (c - first) % 4 == 0)
            .min_by_key(|c| (c - h).abs())? as u16;
    }
    let [x, y, z] = building.hall_middle(&storey, to);
    Some([x, y, z + 2.3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_storey_has_its_lift_and_one_finds_oneself_there() {
        let mut storeys = 0;
        for (i, b) in buildings().iter().enumerate() {
            for k in 0..b.storeys {
                let storey = b.storey(k).unwrap_or_else(|| panic!("{} {k}", b.en));
                storeys += 1;
                assert!(storey.half[0] >= 5.0 && storey.half[1] >= 5.0, "{}", b.en);
                let stop = Stop::Storey {
                    building: i as u16,
                    storey: k,
                };
                let exit = stop.exit().unwrap();
                assert!(exit.iter().all(|v| v.abs() < rules::STATION_REACH));
                let (found, storey, _) = inside(exit).unwrap_or_else(|| panic!("{} {k}", b.en));
                assert_eq!((found, storey), (i, k), "{}", b.en);
                assert_eq!(lift_near(exit).map(|(s, _)| s), Some(stop), "{} {k}", b.en);
            }
        }
        assert!(storeys > 10_000, "{storeys}");
        println!("{storeys} storeys in {} buildings", buildings().len());
        for (i, b) in buildings().iter().enumerate() {
            println!(
                "{i} {} at {:?}, base {}, {} storeys",
                b.en, b.at, b.base, b.storeys
            );
        }
        println!("lifts {:?}", deck_lifts());
    }

    #[test]
    fn the_deck_and_the_terraces_have_their_lifts() {
        assert_eq!(deck_lifts().len(), 2);
        for i in 0..2 {
            let exit = Stop::Deck(i).exit().unwrap();
            assert!(deck().walkable(exit[0], exit[2], 0.35));
            assert_eq!(lift_near(exit).map(|(s, _)| s), Some(Stop::Deck(i)));
        }
        assert!(terraces().len() > 14);
        for i in 0..terraces().len() as u16 {
            let exit = Stop::Terrace(i).exit().unwrap();
            assert_eq!(lift_near(exit).map(|(s, _)| s), Some(Stop::Terrace(i)));
        }
    }
}
