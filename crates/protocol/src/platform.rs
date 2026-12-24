//! Special's platform: a great open deck on an orbit round TRAPPIST-1 e, covered with experiments
//! made of logic voxels ([`crate::logic`]), for one to try and to take apart. The player called
//! [`crate::SPECIAL`] starts there; anyone may come, it is a beacon like the others.
//!
//! Its voxels and links are the same for everyone, so they are not sent: both sides draw them from
//! here ([`plan`]), and only what was changed since travels. A few small ships go with it
//! ([`toys`]). Round it stands the research station ([`crate::research`]), of the same plan.
//!
//! Voxels are a quarter of a metre; things stand on y = 0, and the planet is toward -z.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::logic::{Cell, Kind, WAYS};
use crate::starter::paint::{self, *};

/// Changed whenever the plan is: a platform kept from another one is built anew.
pub const PLAN: u32 = 1;

/// Where one arrives on it, metres in its frame, and which way one faces.
pub const ARRIVAL: [f32; 3] = [0.0, 0.0, 28.5];
pub const HEADING: f32 = 0.0;
/// Where Special's own ship waits.
pub const DOCK: [f32; 3] = [18.0, crate::rules::PAD_HEIGHT, 22.5];

/// Half its side, in voxels, and how much of its corners is cut.
const HALF: i32 = 128;
const CORNER: i32 = 224;

type Voxels = Vec<(Cell, u8)>;
type Links = Vec<(Cell, Cell)>;

/// Whether a point (metres) is over its deck, not over the void round it.
pub fn is_over([x, y, z]: [f32; 3]) -> bool {
    let [x, z] = [x, z].map(|c| (c * 4.0).abs() + 2.0);
    (-2.0..60.0).contains(&y) && x.max(z) < HALF as f32 && x + z < CORNER as f32
}

/// What is to be seen at a place of the platform, English then French.
pub struct Experiment {
    /// Where its middle is, voxels.
    pub at: [i32; 2],
    pub name: [&'static str; 2],
    pub words: [&'static str; 2],
}

pub const EXPERIMENTS: [Experiment; 12] = [
    Experiment {
        at: [-96, 32],
        name: ["The four gates", "Les quatre portes"],
        words: [
            "Two activators (E) feed an AND, an OR, a XOR and a NOT: watch which ones light up.",
            "Deux activateurs (E) alimentent un ET, un OU, un OU exclusif et un NON : regarde lesquels s'allument.",
        ],
    },
    Experiment {
        at: [-32, 32],
        name: ["Binary counter", "Compteur binaire"],
        words: [
            "E starts the pulse. Each activator turns when the one before goes off: it counts to 255.",
            "E lance l'impulsion. Chaque activateur bascule quand le précédent s'éteint : ça compte jusqu'à 255.",
        ],
    },
    Experiment {
        at: [32, 32],
        name: ["Digit display", "Afficheur de chiffres"],
        words: [
            "Three bits, eight ANDs that recognise a number, seven ORs that draw it. E starts and stops it.",
            "Trois bits, huit ET qui reconnaissent un nombre, sept OU qui le dessinent. E lance et arrête.",
        ],
    },
    Experiment {
        at: [96, 32],
        name: ["Traffic light", "Feu tricolore"],
        words: [
            "Seven delays in a row, and a NOT that starts them again: a clock with nobody to wind it.",
            "Sept minuteries à la suite et un NON qui les relance : une horloge que personne ne remonte.",
        ],
    },
    Experiment {
        at: [-96, -32],
        name: ["Automatic door", "Porte automatique"],
        words: [
            "Walk to it: the obstacle sensors of the canopy see you and take the glass away.",
            "Avance : les capteurs d'obstacle de l'auvent te voient et effacent la vitre.",
        ],
    },
    Experiment {
        at: [-32, -32],
        name: ["The safe", "Le coffre"],
        words: [
            "Four activators, one good combination. It is written on the back of the safe.",
            "Quatre activateurs, une seule bonne combinaison. Elle est écrite au dos du coffre.",
        ],
    },
    Experiment {
        at: [32, -32],
        name: ["All alight", "Tout allumer"],
        words: [
            "Each activator turns its lamp and those next to it. Light all nine for the fireworks.",
            "Chaque activateur inverse sa lampe et ses voisines. Allume les neuf pour le feu d'artifice.",
        ],
    },
    Experiment {
        at: [96, -32],
        name: ["Laser crane", "Grue laser"],
        words: [
            "Two pulling lasers face each other. E chooses which one holds the crate.",
            "Deux lasers tracteurs face à face. E choisit celui qui tient la caisse.",
        ],
    },
    Experiment {
        at: [-80, -96],
        name: ["Ping-pong", "Ping-pong"],
        words: [
            "Two pushing lasers send the puck back, two sensors and a memory say whose turn it is. E stops it.",
            "Deux lasers répulseurs se renvoient le palet, deux capteurs et une mémoire disent à qui le tour. E l'arrête.",
        ],
    },
    Experiment {
        at: [20, -96],
        name: ["Organ of light", "Orgue de lumière"],
        words: [
            "A signal runs round a ring of relays and fires the lasers it passes. E sends it off, or ends it.",
            "Un signal court dans un anneau de relais et allume les lasers au passage. E le lance ou l'arrête.",
        ],
    },
    Experiment {
        at: [98, -98],
        name: ["Spinning top", "Toupie"],
        words: [
            "A ship with nothing but a gyroscope. E on the activator on its top stops it.",
            "Un vaisseau avec un gyroscope pour tout moteur. E sur l'activateur à son sommet l'arrête.",
        ],
    },
    Experiment {
        at: [62, -98],
        name: ["Beacon shuttle", "Navette à balises"],
        words: [
            "The drone over the edge flies to whichever beacon calls. A clock changes it; E too.",
            "Le drone au-dessus du bord va vers la balise qui appelle. Une horloge en change ; E aussi.",
        ],
    },
];

/// The experiment one stands at, there on the platform (metres).
pub fn experiment_at(x: f32, z: f32) -> Option<(usize, &'static Experiment)> {
    let far = |e: &Experiment| (e.at[0] as f32 * 0.25 - x).hypot(e.at[1] as f32 * 0.25 - z);
    EXPERIMENTS
        .iter()
        .enumerate()
        .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .filter(|(_, e)| far(e) < 9.0)
}

/// A small ship that goes with the platform.
pub struct Toy {
    pub name: &'static str,
    pub position: [f32; 3],
    /// Its voxels, its core aside.
    pub voxels: Voxels,
    pub links: Links,
}

#[derive(Default)]
struct Plan {
    voxels: BTreeMap<Cell, u8>,
    links: Links,
}

const UP: Cell = [0, 1, 0];
const DOWN: Cell = [0, -1, 0];

impl Plan {
    fn put(&mut self, at: Cell, paint: u8) -> Cell {
        self.voxels.insert(at, paint);
        at
    }

    fn fill(&mut self, from: Cell, to: Cell, paint: u8) {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    self.put([x, y, z], paint);
                }
            }
        }
    }

    /// A gate, told by its parents.
    fn gate(&mut self, at: Cell, kind: Kind, parents: &[Cell]) -> Cell {
        self.block(at, kind.paint(), parents)
    }

    fn block(&mut self, at: Cell, paint: u8, parents: &[Cell]) -> Cell {
        self.put(at, paint);
        self.links.extend(parents.iter().map(|p| (*p, at)));
        at
    }

    /// Relays that light up with a gate.
    fn lamp(&mut self, from: Cell, to: Cell, parent: Cell) {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    self.gate([x, y, z], Kind::Or, &[parent]);
                }
            }
        }
    }

    /// Voxels that are there only while a gate is off.
    fn door(&mut self, from: Cell, to: Cell, paint: u8, parent: Cell) {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    self.block([x, y, z], paint, &[parent]);
                }
            }
        }
    }

    /// An activator at hand's height, on its stand.
    fn switch(&mut self, x: i32, z: i32, parents: &[Cell]) -> Cell {
        self.fill([x - 1, 0, z - 1], [x + 1, 0, z + 1], CHROME);
        self.fill([x, 1, z], [x, 3, z], GUNMETAL);
        self.gate([x, 4, z], Kind::Activator, parents)
    }

    /// A dark board, for circuits to be read on: its face is at `z`, edged with light.
    fn board(&mut self, from: i32, to: i32, top: i32, z: i32) {
        self.fill([from, 0, z - 1], [to, top, z - 1], GUNMETAL);
        self.fill([from, top + 1, z - 1], [to, top + 1, z - 1], NEON_CYAN);
    }

    /// Letters or digits of light in the floor, read looking toward -z, from their top left.
    fn write(&mut self, text: &str, [x, z]: [i32; 2], size: i32, paint: u8) {
        for (i, letter) in text.chars().enumerate() {
            for (row, bits) in glyph(letter).into_iter().enumerate() {
                for col in (0..3).filter(|c| bits >> (2 - c) & 1 == 1) {
                    let x = x + (i as i32 * 4 + col) * size;
                    let z = z + row as i32 * size;
                    self.fill([x, -1, z], [x + size - 1, -1, z + size - 1], paint);
                }
            }
        }
    }

    fn floor(&mut self) {
        for x in -HALF..=HALF {
            for z in -HALF..=HALF {
                let edge = (HALF - x.abs().max(z.abs())).min(CORNER - x.abs() - z.abs());
                if edge < 0 {
                    continue;
                }
                let paint = match edge {
                    0 => NEON_CYAN,
                    1 | 2 => PANEL,
                    _ if x.rem_euclid(16) == 8 || z.rem_euclid(16) == 8 => GUNMETAL,
                    _ if ((x + 8).div_euclid(16) + (z + 8).div_euclid(16)) & 1 == 0 => STEEL,
                    _ => TRIM,
                };
                self.put([x, -1, z], paint);
                // Its rim, seen from afar.
                if edge < 3 {
                    self.put([x, -2, z], GUNMETAL);
                }
                if edge == 1 {
                    self.put([x, -3, z], GUNMETAL);
                    self.put([x, -4, z], NEON_MAGENTA);
                }
            }
        }
        // Beams underneath.
        for k in -HALF + 3..=HALF - 3 {
            for at in [-64, 0, 64] {
                for y in [-2, -3] {
                    self.put([k, y, at], DARK_STEEL);
                    self.put([at, y, k], DARK_STEEL);
                }
            }
        }
        // Where ships stand.
        let (dx, dz) = ((DOCK[0] * 4.0) as i32, (DOCK[2] * 4.0) as i32);
        for x in -27i32..=27 {
            for z in -27i32..=27 {
                let far = ((x * x + z * z) as f32).sqrt();
                if (25.5..27.0).contains(&far) {
                    self.put([dx + x, -1, dz + z], NEON_MAGENTA);
                } else if far < 25.5 {
                    self.put([dx + x, -1, dz + z], DARK_STEEL);
                }
            }
        }
        self.write("SPECIAL", [-27, 82], 2, NEON_CYAN);
        for (i, e) in EXPERIMENTS.iter().enumerate() {
            let number = (i + 1).to_string();
            let wide = number.len() as i32 * 8 - 2;
            self.write(&number, [e.at[0] - wide / 2, e.at[1] + 16], 2, NEON_AMBER);
        }
    }

    fn gates(&mut self, [x, z]: [i32; 2]) {
        let z = z - 4;
        self.board(x - 16, x + 16, 12, z);
        let a = self.switch(x - 6, z + 13, &[]);
        let b = self.switch(x + 6, z + 13, &[]);
        for (k, kind) in [Kind::And, Kind::Or, Kind::Xor, Kind::Not]
            .into_iter()
            .enumerate()
        {
            let x = x - 12 + 8 * k as i32;
            let parents = if kind == Kind::Not {
                vec![a]
            } else {
                vec![a, b]
            };
            let gate = self.gate([x, 4, z], kind, &parents);
            self.lamp([x - 1, 7, z], [x + 1, 9, z], gate);
        }
    }

    /// A row of bits, the first turned by `clock`, each other when the one before goes off: the
    /// activators, and the NOT of each. They go to the left, as numbers are written.
    fn bits(&mut self, clock: Cell, first: Cell, apart: i32, count: i32) -> (Vec<Cell>, Vec<Cell>) {
        let (mut bits, mut nots) = (Vec::new(), Vec::new());
        let mut turned_by = clock;
        for k in 0..count {
            let at = [first[0] - k * apart, first[1], first[2]];
            let bit = self.gate(at, Kind::Activator, &[turned_by]);
            turned_by = self.gate([at[0], at[1] + 2, at[2]], Kind::Not, &[bit]);
            bits.push(bit);
            nots.push(turned_by);
        }
        (bits, nots)
    }

    fn counter(&mut self, [x, z]: [i32; 2]) {
        let z = z - 4;
        self.board(x - 16, x + 16, 14, z);
        let on = self.switch(x, z + 13, &[]);
        let pulse = self.gate([x + 14, 4, z], Kind::Pulse, &[on]);
        let (bits, _) = self.bits(pulse, [x + 11, 4, z], 3, 8);
        for bit in bits {
            self.lamp([bit[0], 9, z], [bit[0] + 1, 12, z], bit);
        }
    }

    fn digits(&mut self, [x, z]: [i32; 2]) {
        let z = z - 4;
        self.board(x - 16, x + 14, 14, z);
        let on = self.switch(x, z + 13, &[]);
        let pulse = self.gate([x - 4, 2, z], Kind::Pulse, &[on]);
        let (bits, nots) = self.bits(pulse, [x - 7, 2, z], 3, 3);
        // One AND for each number, and what it draws: the segments a to g.
        const DRAWN: [&str; 8] = [
            "abcdef", "bc", "abged", "abgcd", "fgbc", "afgcd", "afgedc", "abc",
        ];
        let numbers: Vec<Cell> = (0..8)
            .map(|n: i32| {
                let parents: Vec<Cell> = (0..3)
                    .map(|b| if n >> b & 1 == 1 { bits[b] } else { nots[b] })
                    .collect();
                let at = [x - 14 + 3 * (n % 4), 7 + 2 * (n / 4), z];
                self.gate(at, Kind::And, &parents)
            })
            .collect();
        let left = x + 3;
        for (k, (name, from, to)) in [
            ('a', [1, 12], [4, 12]),
            ('b', [5, 8], [5, 11]),
            ('c', [5, 3], [5, 6]),
            ('d', [1, 2], [4, 2]),
            ('e', [0, 3], [0, 6]),
            ('f', [0, 8], [0, 11]),
            ('g', [1, 7], [4, 7]),
        ]
        .into_iter()
        .enumerate()
        {
            let drawn_by: Vec<Cell> = numbers
                .iter()
                .zip(DRAWN)
                .filter(|(_, drawn)| drawn.contains(name))
                .map(|(at, _)| *at)
                .collect();
            let segment = self.gate([x - 15 + 2 * k as i32, 12, z], Kind::Or, &drawn_by);
            self.lamp(
                [left + from[0], from[1], z],
                [left + to[0], to[1], z],
                segment,
            );
        }
    }

    /// Delays one after another and a NOT that starts them again: the NOT, and the delays.
    fn clock(&mut self, first: Cell, count: i32) -> (Cell, Vec<Cell>) {
        let start = self.gate(first, Kind::Not, &[]);
        let mut last = start;
        let delays: Vec<Cell> = (1..=count)
            .map(|k| {
                last = self.gate([first[0] + 2 * k, first[1], first[2]], Kind::Delay, &[last]);
                last
            })
            .collect();
        self.links.push((last, start));
        (start, delays)
    }

    fn traffic(&mut self, [x, z]: [i32; 2]) {
        let z = z - 4;
        self.board(x - 16, x + 2, 8, z);
        let (start, delays) = self.clock([x - 15, 2, z], 7);
        let not3 = self.gate([x - 9, 4, z], Kind::Not, &[delays[2]]);
        let not4 = self.gate([x - 7, 4, z], Kind::Not, &[delays[3]]);
        let green = self.gate([x - 13, 6, z], Kind::And, &[start, not3]);
        let amber = self.gate([x - 9, 6, z], Kind::And, &[delays[2], not4]);
        let red = self.gate([x - 5, 6, z], Kind::Or, &[delays[3]]);
        // The light: its lamps are voxels taken away while their colour is not the one.
        self.fill([x + 9, 0, z - 2], [x + 9, 1, z - 2], CHROME);
        self.fill([x + 6, 2, z - 2], [x + 12, 16, z - 2], GUNMETAL);
        for (k, (of, paint)) in [(green, NEON_GREEN), (amber, NEON_AMBER), (red, RED_LIGHT)]
            .into_iter()
            .enumerate()
        {
            let off = self.gate([x - 13 + 4 * k as i32, 8, z], Kind::Not, &[of]);
            let y = 3 + 5 * k as i32;
            self.door([x + 8, y, z - 1], [x + 10, y + 2, z - 1], paint, off);
        }
    }

    fn doorway(&mut self, [x, z]: [i32; 2]) {
        self.fill([x - 14, 0, z], [x + 14, 11, z], PANEL);
        self.fill([x - 14, 12, z], [x + 14, 12, z], NEON_CYAN);
        // The canopy, its sensors looking down.
        self.fill([x - 5, 11, z - 8], [x + 5, 11, z + 8], GUNMETAL);
        for (cx, cz) in [(-5, -8), (5, -8), (-5, 8), (5, 8)] {
            self.fill([x + cx, 0, z + cz], [x + cx, 10, z + cz], CHROME);
        }
        let mut sensors = Vec::new();
        for dz in [-7, -4, -1, 1, 4, 7] {
            for dx in [-3, 0, 3] {
                let at = [x + dx, 11, z + dz];
                sensors.push(self.put(at, Kind::Range.facing(DOWN)));
            }
        }
        let seen = self.gate([x - 7, 5, z + 1], Kind::Or, &sensors);
        self.door([x - 3, 0, z], [x + 3, 8, z], GLASS_CYAN, seen);
    }

    fn safe(&mut self, [x, z]: [i32; 2]) {
        const CODE: [bool; 4] = [true, false, true, true];
        let back = z - 14;
        self.fill([x - 8, 0, back], [x + 8, 10, z], GUNMETAL);
        for at in [x - 7, x - 6, x - 5, x - 4, x - 3, x - 2, x - 1, x]
            .into_iter()
            .chain(x + 1..=x + 7)
        {
            for y in 0..10 {
                for z in back + 1..z {
                    self.voxels.remove(&[at, y, z]);
                }
            }
        }
        // The treasure.
        self.fill([x - 4, 0, back + 3], [x + 4, 1, back + 6], CHROME);
        for (dx, high, paint) in [
            (-3, 5, NEON_MAGENTA),
            (-1, 3, NEON_AMBER),
            (1, 6, NEON_GREEN),
            (3, 4, NEON_CYAN),
        ] {
            self.fill([x + dx, 2, back + 4], [x + dx, high, back + 5], paint);
        }
        let mut parents = Vec::new();
        for (i, on) in CODE.into_iter().enumerate() {
            let i = i as i32;
            let switch = self.switch(x - 9 + 6 * i, z + 9, &[]);
            parents.push(if on {
                switch
            } else {
                self.gate([x + 10, 3, z], Kind::Not, &[switch])
            });
            // On its back, read from there: left is right.
            let left = x + 5 - 3 * i;
            let paint = if on { NEON_GREEN } else { RED_LIGHT };
            self.fill([left - 1, 4, back - 1], [left, 5, back - 1], paint);
        }
        self.fill([x + 10, 0, z], [x + 10, 2, z], CHROME);
        let open = self.gate([x + 10, 5, z], Kind::And, &parents);
        self.put([x + 10, 4, z], CHROME);
        self.door([x - 3, 0, z], [x + 3, 7, z], STEEL, open);
    }

    fn all_alight(&mut self, [x, z]: [i32; 2]) {
        let z = z - 4;
        self.board(x - 14, x + 14, 12, z);
        let at = |i: i32, j: i32| [x - 11 + 3 * i, 2 + 3 * j, z];
        for (i, j) in (0..9).map(|k| (k % 3, k / 3)) {
            self.gate(at(i, j), Kind::Activator, &[]);
        }
        let mut lamps = Vec::new();
        for (i, j) in (0..9).map(|k| (k % 3, k / 3)) {
            let parents: Vec<Cell> = [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .map(|(a, b)| (i + a, j + b))
                .filter(|(a, b)| (0..3).contains(a) && (0..3).contains(b))
                .map(|(a, b)| at(a, b))
                .collect();
            let (left, low) = (x + 2 + 4 * i, 1 + 4 * j);
            for (a, b) in [
                (0, 0),
                (1, 0),
                (2, 0),
                (0, 1),
                (1, 1),
                (2, 1),
                (0, 2),
                (1, 2),
                (2, 2),
            ] {
                self.gate([left + a, low + b, z], Kind::Xor, &parents);
            }
            lamps.push([left, low, z]);
        }
        let won = self.gate([x - 1, 5, z], Kind::And, &lamps);
        for k in 0..7 {
            let kind = if k % 2 == 0 { Kind::Pull } else { Kind::Push };
            self.block([x - 12 + 4 * k, 14, z - 1], kind.facing(UP), &[won]);
        }
    }

    fn crane(&mut self, [x, z]: [i32; 2]) {
        for side in [-10, 10] {
            self.fill([x + side, 0, z - 1], [x + side, 34, z + 1], CHROME);
            self.fill([x + side, 35, z - 1], [x + side, 35, z + 1], RED_LIGHT);
        }
        self.fill([x - 9, 34, z - 1], [x + 9, 34, z + 1], GUNMETAL);
        self.fill([x - 3, 0, z - 3], [x + 3, 0, z + 3], GUNMETAL);
        let up = self.switch(x, z + 12, &[]);
        let down = self.gate([x + 3, 1, z + 3], Kind::Not, &[up]);
        self.block([x, 33, z], Kind::Pull.facing(DOWN), &[up]);
        self.block([x, 1, z], Kind::Pull.facing(UP), &[down]);
    }

    fn ping_pong(&mut self, [x, z]: [i32; 2]) {
        // A lane with glass before it, a laser at each end.
        self.fill([x - 38, 0, z - 7], [x + 38, 6, z - 7], GUNMETAL);
        self.fill([x - 38, 7, z - 7], [x + 38, 7, z - 7], NEON_MAGENTA);
        self.fill([x - 38, 0, z + 6], [x + 38, 5, z + 6], GLASS_CYAN);
        for side in [-38, 38] {
            self.fill([x + side, 0, z - 6], [x + side, 6, z + 5], CHROME);
        }
        let left = self.put([x - 20, 4, z - 6], Kind::Range.facing([0, 0, 1]));
        let right = self.put([x + 20, 4, z - 6], Kind::Range.facing([0, 0, 1]));
        // The memory: on since the puck was on the left, until it is on the right.
        let on_board = |dx: i32, y: i32| [x + dx, y, z - 6];
        let not_right = self.gate(on_board(6, 4), Kind::Not, &[right]);
        let kept = self.gate(on_board(-6, 4), Kind::Or, &[left]);
        let memory = self.gate(on_board(0, 4), Kind::And, &[kept, not_right]);
        self.links.push((memory, kept));
        let other = self.gate(on_board(3, 2), Kind::Not, &[memory]);
        let stop = self.switch(x, z + 12, &[]);
        let run = self.gate(on_board(0, 6), Kind::Not, &[stop]);
        let push_right = self.gate(on_board(-10, 2), Kind::And, &[memory, run]);
        let push_left = self.gate(on_board(10, 2), Kind::And, &[other, run]);
        self.block([x - 37, 4, z], Kind::Push.facing([1, 0, 0]), &[push_right]);
        self.block([x + 37, 4, z], Kind::Push.facing([-1, 0, 0]), &[push_left]);
    }

    fn organ(&mut self, [x, z]: [i32; 2]) {
        const RELAYS: usize = 48;
        let round = |k: usize, of: usize, radius: f32| {
            let a = k as f32 / of as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            [
                x + (radius * s).round() as i32,
                z + (radius * c).round() as i32,
            ]
        };
        let on = self.switch(x, z, &[]);
        // Its coming, a tick long, then made four.
        let was_off = self.gate([x + 2, 0, z], Kind::Not, &[on]);
        let coming = self.gate([x + 3, 0, z], Kind::And, &[on, was_off]);
        let mut head = vec![coming];
        for k in 1..4 {
            let last = head[k - 1];
            head.push(self.gate([x + 3 + k as i32, 0, z], Kind::Or, &[last]));
        }
        let ring: Vec<Cell> = (0..RELAYS)
            .map(|k| {
                let [x, z] = round(k, RELAYS, 26.0);
                [x, -1, z]
            })
            .collect();
        for (k, at) in ring.iter().enumerate() {
            // (Its last gives back to its first only while it is on.)
            let kind = if k == RELAYS - 1 { Kind::And } else { Kind::Or };
            self.gate(*at, kind, &[]);
            self.links.push((*at, ring[(k + 1) % RELAYS]));
        }
        self.links.push((on, ring[RELAYS - 1]));
        for start in [0, RELAYS / 2] {
            for at in &head {
                self.links.push((*at, ring[start]));
            }
        }
        for k in 0..12 {
            let [x, z] = round(k, 12, 21.0);
            let kind = if k % 2 == 0 { Kind::Pull } else { Kind::Push };
            self.put([x, 0, z], CHROME);
            self.block([x, 1, z], kind.facing(UP), &[ring[k * RELAYS / 12]]);
        }
    }

    fn top_stand(&mut self, [x, z]: [i32; 2]) {
        for dx in -9i32..=9 {
            for dz in -9i32..=9 {
                let far = ((dx * dx + dz * dz) as f32).sqrt();
                if far < 9.3 {
                    let paint = if far > 8.0 { NEON_GREEN } else { DARK_STEEL };
                    self.put([x + dx, -1, z + dz], paint);
                }
            }
        }
    }

    fn beacons(&mut self, [x, z]: [i32; 2]) {
        let board = z - 4;
        self.board(x - 10, x + 10, 6, board);
        let (start, _) = self.clock([x - 9, 3, board], 8);
        let switch = self.switch(x, board + 12, &[start]);
        let not = self.gate([x + 9, 5, board], Kind::Not, &[switch]);
        for (side, parent) in [(-1, not), (1, switch)] {
            let mast = MAST[0] * side;
            self.fill([mast, 0, -124], [mast, MAST[1], -124], CHROME);
            self.fill([mast, MAST[1], MAST[2] + 1], [mast, MAST[1], -125], CHROME);
            self.gate([mast, MAST[1], MAST[2]], Kind::Beacon, &[parent]);
        }
    }
}

/// The beacon on the right: its mast stands at the platform's far edge, its arm goes over it.
const MAST: Cell = [92, 40, -136];

/// Digits and letters, five rows of three.
fn glyph(letter: char) -> [u8; 5] {
    match letter {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' | 'S' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 2, 2],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'P' => [7, 5, 7, 4, 4],
        'E' => [7, 4, 6, 4, 7],
        'C' => [7, 4, 4, 4, 7],
        'I' => [7, 2, 2, 2, 7],
        'A' => [7, 5, 7, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        _ => [0; 5],
    }
}

/// The platform as it was built: its voxels, by where they are, and its links.
pub fn plan() -> &'static (BTreeMap<Cell, u8>, Links) {
    static BUILT: OnceLock<(BTreeMap<Cell, u8>, Links)> = OnceLock::new();
    BUILT.get_or_init(|| {
        let mut plan = Plan::default();
        plan.floor();
        let [
            gates,
            counter,
            digits,
            traffic,
            doorway,
            safe,
            alight,
            crane,
            pong,
            organ,
            top,
            beacons,
        ] = EXPERIMENTS.map(|e| e.at);
        plan.gates(gates);
        plan.counter(counter);
        plan.digits(digits);
        plan.traffic(traffic);
        plan.doorway(doorway);
        plan.safe(safe);
        plan.all_alight(alight);
        plan.crane(crane);
        plan.ping_pong(pong);
        plan.organ(organ);
        plan.top_stand(top);
        plan.beacons(beacons);
        // (Round it, never over it.)
        let own: BTreeSet<Cell> = plan.voxels.keys().copied().collect();
        crate::research::build(&mut |at, paint| {
            if !own.contains(&at) {
                plan.put(at, paint);
            }
        });
        (plan.voxels, plan.links)
    })
}

/// What was changed since it was built: its voxels (0 where one was taken off), and the links made
/// or taken away.
pub fn changes(voxels: &BTreeMap<Cell, u8>, links: &[(Cell, Cell)]) -> (Voxels, Links) {
    let (built, linked) = plan();
    let taken = built.keys().filter(|at| !voxels.contains_key(*at));
    let set = voxels.iter().filter(|(at, v)| built.get(*at) != Some(*v));
    (
        taken
            .map(|at| (*at, 0))
            .chain(set.map(|(at, v)| (*at, *v)))
            .collect(),
        toggled(linked, links),
    )
}

/// The platform as it is, from those changes.
pub fn changed(voxels: &[(Cell, u8)], links: &[(Cell, Cell)]) -> (BTreeMap<Cell, u8>, Links) {
    let (built, linked) = plan();
    let mut all = built.clone();
    for (at, voxel) in voxels {
        if *voxel == 0 {
            all.remove(at);
        } else {
            all.insert(*at, *voxel);
        }
    }
    (all, toggled(linked, links))
}

/// The links that are in one list or the other, not in both.
fn toggled(a: &[(Cell, Cell)], b: &[(Cell, Cell)]) -> Links {
    let set = |l: &[(Cell, Cell)]| l.iter().copied().collect::<BTreeSet<_>>();
    set(a).symmetric_difference(&set(b)).copied().collect()
}

/// The middle of a voxel of the platform, metres in its frame.
fn middle(at: Cell) -> [f32; 3] {
    let [x, y, z] = at.map(|c| c as f32 * 0.25);
    [x, y + crate::BASE_FOOT, z]
}

/// The names of [`toys`].
pub const TOYS: [&str; 4] = ["Caisse", "Palet", "Toupie", "Navette à balises"];

/// The ships that go with it, where they start.
pub fn toys() -> Vec<Toy> {
    let on = |i: usize, y: i32| {
        let [x, z] = EXPERIMENTS[i].at;
        middle([x, y, z])
    };
    let toy = |name, position, build: fn(&mut Plan)| {
        let mut plan = Plan::default();
        build(&mut plan);
        plan.voxels.remove(&[0; 3]);
        Toy {
            name,
            position,
            voxels: plan.voxels.into_iter().collect(),
            links: plan.links,
        }
    };
    vec![
        toy(TOYS[0], on(7, 13), |p| {
            for x in -3i32..=3 {
                for y in -3i32..=3 {
                    for z in -3i32..=3 {
                        let ends = [x, y, z].iter().filter(|c| c.abs() == 3).count();
                        if ends > 0 {
                            let paint = if ends > 1 { NEON_AMBER } else { PANEL };
                            p.put([x, y, z], paint);
                        }
                    }
                }
            }
        }),
        toy(TOYS[1], on(8, 4), |p| {
            p.fill([-4, -1, -2], [4, 1, 2], PANEL);
            p.fill([-4, 0, -2], [4, 0, 2], NEON_MAGENTA);
        }),
        toy(TOYS[2], on(10, 5), |p| {
            for x in -6i32..=6 {
                for z in -6i32..=6 {
                    let far = ((x * x + z * z) as f32).sqrt();
                    if (5.0..6.5).contains(&far) {
                        let paint = if x * z > 0 { NEON_GREEN } else { PANEL };
                        p.put([x, 0, z], paint);
                    } else if far < 5.0 && (x == 0 || z == 0) {
                        p.put([x, 0, z], CHROME);
                    }
                }
            }
            p.fill([0, -3, 0], [0, 1, 0], CHROME);
            let stop = p.gate([0, 2, 0], Kind::Activator, &[]);
            let go = p.gate([1, 1, 0], Kind::Not, &[stop]);
            p.block([-1, 1, 0], Kind::Gyro.facing([-1, 0, 0]), &[go]);
        }),
        toy(TOYS[3], middle([0, MAST[1], MAST[2]]), |p| {
            for x in -2i32..=2 {
                for y in -2i32..=2 {
                    for z in -2i32..=2 {
                        let ends = [x, y, z].iter().filter(|c| c.abs() == 2).count();
                        if ends > 1 {
                            p.put([x, y, z], PANEL);
                        } else if ends == 1 {
                            p.put([x, y, z], paint::GLASS_CYAN);
                        }
                    }
                }
            }
            for way in WAYS {
                let seeker = p.put(way, Kind::SeekBeacon.facing(way));
                let back = way.map(|c| -c);
                p.block(way.map(|c| -3 * c), Kind::Thruster.facing(back), &[seeker]);
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Circuit, LAST};

    fn platform() -> Circuit {
        let (voxels, links) = plan();
        let mut circuit = Circuit::new(
            voxels.iter().map(|(at, v)| (*at, *v)),
            links.iter().copied(),
            [],
        );
        circuit.settle();
        circuit
    }

    fn run(circuit: &mut Circuit, ticks: usize) {
        for _ in 0..ticks {
            circuit.step();
        }
    }

    #[test]
    fn it_is_made_of_voxels_and_links_that_hold() {
        let (voxels, links) = plan();
        println!("{} voxels", voxels.len());
        assert!(voxels.len() < 400_000, "{}", voxels.len());
        assert!(voxels.values().all(|v| (1..=LAST).contains(v)));
        assert_eq!(
            platform().links().len(),
            links.len(),
            "none refused, none twice"
        );
        assert!(
            links
                .iter()
                .all(|(a, b)| voxels.contains_key(a) && voxels.contains_key(b))
        );
        let reach = crate::MAX_BASE_REACH;
        assert!(voxels.keys().flatten().all(|c| c.abs() <= reach));
        // Each gate still is what its links were made for: nothing was built over it.
        assert!(links.iter().all(|(a, _)| Kind::of(voxels[a]).is_some()));
        for toy in toys() {
            let circuit = Circuit::new(toy.voxels.iter().copied(), toy.links.iter().copied(), []);
            assert_eq!(circuit.links().len(), toy.links.len(), "{}", toy.name);
            // Clear of the platform.
            for (at, _) in toy.voxels.iter().chain([&([0; 3], 1)]) {
                let p = [0, 1, 2].map(|i| toy.position[i] + at[i] as f32 * 0.25);
                let cell = [p[0], p[1] - crate::BASE_FOOT, p[2]].map(|c| (c * 4.0).round() as i32);
                assert!(!voxels.contains_key(&cell), "{} at {cell:?}", toy.name);
            }
        }
    }

    #[test]
    fn only_what_was_changed_travels() {
        let (voxels, links) = plan();
        assert_eq!(changes(voxels, links), (Vec::new(), Vec::new()));
        let (mut now, mut linked) = (voxels.clone(), links.clone());
        now.remove(&[0, -1, 0]);
        now.insert([0, 3, 0], PANEL);
        now.insert([1, -1, 0], CHROME);
        linked.pop();
        linked.push(([0, 3, 0], [0, 4, 0]));
        let (v, l) = changes(&now, &linked);
        assert_eq!((v.len(), l.len()), (3, 2));
        let (back, relinked) = changed(&v, &l);
        assert_eq!(back, now);
        linked.sort();
        assert_eq!(relinked, linked);
    }

    #[test]
    fn nothing_stands_where_one_arrives_nor_under_the_ship() {
        let (voxels, _) = plan();
        for (at, half) in [(ARRIVAL, 4), (DOCK, 24)] {
            let [x, _, z] = at.map(|c| (c * 4.0) as i32);
            for dx in -half..=half {
                for dz in -half..=half {
                    assert!(voxels.contains_key(&[x + dx, -1, z + dz]));
                    assert!((0..16).all(|y| !voxels.contains_key(&[x + dx, y, z + dz])));
                }
            }
        }
        assert_eq!(experiment_at(-24.0, 8.0).map(|e| e.0), Some(0));
        assert!(experiment_at(0.0, 28.0).is_none());
    }

    #[test]
    fn the_counter_counts_and_the_display_draws() {
        let mut circuit = platform();
        let [x, z] = EXPERIMENTS[1].at;
        let bit = |c: &Circuit, k: i32| c.is_on([x + 11 - 3 * k, 4, z - 4]) as u32;
        let count = |c: &Circuit| (0..8).map(|k| bit(c, k) << k).sum::<u32>();
        assert_eq!(count(&circuit), 0);
        assert!(circuit.press([x, 4, z + 9]));
        run(&mut circuit, 105);
        assert!((10..=11).contains(&count(&circuit)), "{}", count(&circuit));
        // The display starts on 0: every segment but the middle one.
        let [x, z] = EXPERIMENTS[2].at;
        let lit = |c: &Circuit| {
            (0..7)
                .filter(|k| c.is_on([x - 15 + 2 * k, 12, z - 4]))
                .count()
        };
        assert_eq!(lit(&circuit), 6);
        circuit.press([x, 4, z + 9]);
        run(&mut circuit, 13);
        assert_eq!(lit(&circuit), 2, "a 1");
    }

    #[test]
    fn the_safe_opens_for_its_code_alone_and_the_game_can_be_won() {
        let mut circuit = platform();
        let [x, z] = EXPERIMENTS[5].at;
        let open = [x + 10, 5, z];
        let switch = |i: i32| [x - 9 + 6 * i, 4, z + 9];
        for i in 0..4 {
            assert!(circuit.press(switch(i)));
        }
        run(&mut circuit, 5);
        assert!(!circuit.is_on(open));
        circuit.press(switch(1));
        run(&mut circuit, 5);
        assert!(circuit.is_on(open));
        // One way at least lights the nine lamps.
        let [x, z] = EXPERIMENTS[6].at;
        let at = |k: i32| [x - 11 + 3 * (k % 3), 2 + 3 * (k / 3), z - 4];
        let won = (0..512).any(|presses| {
            let mut circuit = circuit.clone();
            for k in (0..9).filter(|k| presses >> k & 1 == 1) {
                circuit.press(at(k));
            }
            run(&mut circuit, 3);
            circuit.is_on([x - 1, 5, z - 4])
        });
        assert!(won);
    }

    #[test]
    fn the_light_changes_and_the_organ_plays_until_stopped() {
        let mut circuit = platform();
        let [x, z] = EXPERIMENTS[3].at;
        let shown = |c: &Circuit| [x - 13, x - 9, x - 5].map(|x| c.is_on([x, 6, z - 4]));
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            circuit.step();
            seen.insert(shown(&circuit));
        }
        for one in [
            [true, false, false],
            [false, true, false],
            [false, false, true],
        ] {
            assert!(seen.contains(&one), "{seen:?}");
        }
        let [x, z] = EXPERIMENTS[9].at;
        let playing = |c: &Circuit| {
            c.firing()
                .filter(|at| at[1] == 1 && (at[0] - x).abs() < 25 && (at[2] - z).abs() < 25)
                .count()
        };
        assert_eq!(playing(&circuit), 0);
        circuit.press([x, 4, z]);
        run(&mut circuit, 500);
        let heard: usize = (0..20)
            .map(|_| {
                circuit.step();
                playing(&circuit)
            })
            .sum();
        assert!(heard > 10, "{heard}");
        circuit.press([x, 4, z]);
        run(&mut circuit, 100);
        assert_eq!(playing(&circuit), 0);
    }
}
