//! The plan of Everlasting Encounter's walkable deck, the same for the game, the server and the
//! bots: its rooms, the doors between them, what stands in them, its people who stay where they
//! are (the NPCs), and the ways across it.
//!
//! A grid of 2-metre cells. North (-z) is the hangar, open on space; behind its gate, the
//! promenade, then a maze on purpose, but one thought through: every corridor loops back on
//! another, most rooms have two doors (so there are shortcuts), and the quarters are told apart
//! by the line of light along their corridors: science to the west, the works to the east, living
//! quarters to the south.
//!
//! Everything is in the station's frame: metres, the deck at y = 0, its up along +y. Points of the
//! deck are `[x, z]`.

use std::collections::VecDeque;
use std::sync::OnceLock;

use crate::procgen::Rng;
use crate::rules;

/// The plan's number: changed when rooms move, so that a place kept from an older plan is not
/// taken for one of this one.
pub const PLAN: u32 = 2;

/// A cell of the grid is this many metres a side.
pub const CELL: f32 = 2.0;

/// What is over a room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Roof {
    /// A ceiling, lit by panels.
    Solid,
    /// Glass in a lattice of beams: the night sky overhead.
    Glass,
}

/// How a room's floor and walls look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Cabin,
    Corridor,
    Promenade,
    Hangar,
    Lounge,
    Lab,
    Works,
    Garden,
}

/// What a room is for: what it is furnished with, and who is in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Hangar,
    Gate,
    Passage,
    Corridor,
    Promenade,
    Lounge,
    Briefing,
    Canteen,
    Kitchen,
    Garden,
    Theatre,
    Physics,
    Biology,
    Cryogenics,
    Observatory,
    Maps,
    Infirmary,
    Quarantine,
    Pharmacy,
    Cosmology,
    Greenhouse,
    Samples,
    Drones,
    Servers,
    Control,
    Reactor,
    Workshop,
    Store,
    Air,
    Water,
    Gym,
    Lockers,
    Cabin,
}

#[derive(Clone, Debug)]
pub struct Room {
    pub en: String,
    pub fr: String,
    pub kind: Kind,
    pub style: Style,
    /// Cells `[x0, x1)` across and `[z0, z1)` along.
    pub x: (i32, i32),
    pub z: (i32, i32),
    /// Metres up to the ceiling (or the roof's beams).
    pub ceiling: f32,
    pub roof: Roof,
}

impl Room {
    /// Its bounds in metres, on the deck: the lowest corner and the highest.
    pub fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        (
            [self.x.0 as f32 * CELL, self.z.0 as f32 * CELL],
            [self.x.1 as f32 * CELL, self.z.1 as f32 * CELL],
        )
    }

    /// How far a point of the deck is from it (0 inside).
    pub fn distance(&self, p: [f32; 2]) -> f32 {
        let (lo, hi) = self.bounds();
        let dx = (lo[0] - p[0]).max(p[0] - hi[0]).max(0.0);
        let dz = (lo[1] - p[1]).max(p[1] - hi[1]).max(0.0);
        dx.hypot(dz)
    }
}

/// The hangar, the gate and the doorways come first in [`rooms`], in this order.
pub const HANGAR: usize = 0;
pub const GATE: usize = 1;
pub const PASSAGE: usize = 2;

/// Every room: the doorways are all one of them ([`PASSAGE`], with no bounds of its own).
pub fn rooms() -> &'static [Room] {
    static ROOMS: OnceLock<Vec<Room>> = OnceLock::new();
    ROOMS.get_or_init(|| {
        use Kind as K;
        use Roof::{Glass, Solid};
        use Style as S;
        let room = |en: &str, fr: &str, kind, style, x, z, ceiling, roof| Room {
            en: en.into(),
            fr: fr.into(),
            kind,
            style,
            x,
            z,
            ceiling,
            roof,
        };
        let hall =
            |en: &str, fr: &str, x, z| room(en, fr, K::Corridor, S::Corridor, x, z, 4.0, Solid);
        let mut rooms = vec![
            room(
                "Spaceport",
                "Spatioport",
                K::Hangar,
                S::Hangar,
                (-55, 61),
                (-105, -35),
                rules::HANGAR_HEIGHT,
                Glass,
            ),
            room(
                "Explorers' Gate",
                "Porte des explorateurs",
                K::Gate,
                S::Promenade,
                (-3, 9),
                (-35, -32),
                14.0,
                Solid,
            ),
            room(
                "Doorway",
                "Passage",
                K::Passage,
                S::Corridor,
                (0, 0),
                (0, 0),
                3.0,
                Solid,
            ),
            // From the hangar's other two doors, then the streets: five across, six along.
            hall("West lock", "Sas ouest", (-40, -38), (-35, -32)),
            hall("East lock", "Sas est", (46, 48), (-35, -32)),
            hall("North corridor", "Coursive nord", (-49, 55), (-32, -30)),
            hall("Middle corridor", "Coursive médiane", (-32, 38), (-8, -6)),
            hall(
                "South-west corridor",
                "Coursive sud-ouest",
                (-49, 19),
                (14, 16),
            ),
            hall(
                "South-east corridor",
                "Coursive sud-est",
                (36, 55),
                (14, 16),
            ),
            hall(
                "Cabins' corridor",
                "Coursive des cabines",
                (-32, 55),
                (34, 36),
            ),
            hall(
                "Greenhouse corridor",
                "Coursive de la serre",
                (-49, -47),
                (-30, 14),
            ),
            hall(
                "Laboratory corridor",
                "Coursive des laboratoires",
                (-32, -30),
                (-30, 14),
            ),
            hall("West corridor", "Coursive ouest", (-13, -11), (-30, 34)),
            hall("East corridor", "Coursive est", (17, 19), (-30, 14)),
            hall(
                "Works corridor",
                "Coursive des ateliers",
                (36, 38),
                (-30, 34),
            ),
            hall("Outer corridor", "Coursive extérieure", (53, 55), (-30, 34)),
            // A shortcut behind the reactor, one cell wide.
            room(
                "Service passage",
                "Passage de service",
                K::Corridor,
                S::Works,
                (19, 36),
                (14, 15),
                3.0,
                Solid,
            ),
            // The middle.
            room(
                "Promenade",
                "Promenade",
                K::Promenade,
                S::Promenade,
                (-10, 16),
                (-29, -9),
                14.0,
                Glass,
            ),
            room(
                "Explorers' lounge",
                "Salon des explorateurs",
                K::Lounge,
                S::Lounge,
                (-10, 3),
                (-5, 6),
                6.0,
                Solid,
            ),
            room(
                "Briefing room",
                "Salle de briefing",
                K::Briefing,
                S::Lounge,
                (-10, 3),
                (7, 13),
                5.0,
                Solid,
            ),
            room(
                "Mess hall",
                "Réfectoire",
                K::Canteen,
                S::Lounge,
                (4, 16),
                (-5, 7),
                6.0,
                Solid,
            ),
            room(
                "Kitchen",
                "Cuisine",
                K::Kitchen,
                S::Lab,
                (4, 16),
                (8, 13),
                4.0,
                Solid,
            ),
            room(
                "Garden",
                "Jardin",
                K::Garden,
                S::Garden,
                (-10, 20),
                (17, 33),
                12.0,
                Glass,
            ),
            room(
                "Holotheatre",
                "Holothéâtre",
                K::Theatre,
                S::Lounge,
                (21, 35),
                (17, 33),
                8.0,
                Solid,
            ),
            // Science, to the west.
            room(
                "Physics laboratory",
                "Laboratoire de physique",
                K::Physics,
                S::Lab,
                (-29, -14),
                (-29, -20),
                6.0,
                Solid,
            ),
            room(
                "Biology laboratory",
                "Laboratoire de biologie",
                K::Biology,
                S::Lab,
                (-29, -22),
                (-19, -9),
                5.0,
                Solid,
            ),
            room(
                "Cryogenics",
                "Cryogénie",
                K::Cryogenics,
                S::Lab,
                (-21, -14),
                (-19, -9),
                5.0,
                Solid,
            ),
            room(
                "Observatory",
                "Observatoire",
                K::Observatory,
                S::Lab,
                (-29, -14),
                (-5, 7),
                12.0,
                Glass,
            ),
            room(
                "Map room",
                "Salle des cartes",
                K::Maps,
                S::Lab,
                (-29, -14),
                (8, 13),
                5.0,
                Solid,
            ),
            room(
                "Big Rip research centre",
                "Centre d'étude du Big Rip",
                K::Cosmology,
                S::Lab,
                (-46, -33),
                (-29, -16),
                10.0,
                Solid,
            ),
            room(
                "Greenhouse",
                "Serre",
                K::Greenhouse,
                S::Garden,
                (-46, -33),
                (-15, 6),
                8.0,
                Glass,
            ),
            room(
                "Sample archive",
                "Réserve d'échantillons",
                K::Samples,
                S::Lab,
                (-46, -33),
                (7, 13),
                4.0,
                Solid,
            ),
            room(
                "Infirmary",
                "Infirmerie",
                K::Infirmary,
                S::Lab,
                (-29, -14),
                (17, 25),
                5.0,
                Solid,
            ),
            room(
                "Quarantine",
                "Quarantaine",
                K::Quarantine,
                S::Lab,
                (-29, -22),
                (26, 33),
                4.0,
                Solid,
            ),
            room(
                "Pharmacy",
                "Pharmacie",
                K::Pharmacy,
                S::Lab,
                (-21, -14),
                (26, 33),
                4.0,
                Solid,
            ),
            room(
                "Panoramic lounge",
                "Salon panoramique",
                K::Lounge,
                S::Lounge,
                (-46, -30),
                (17, 33),
                9.0,
                Glass,
            ),
            // The works, to the east.
            room(
                "Drone workshop",
                "Atelier des drones",
                K::Drones,
                S::Works,
                (20, 35),
                (-29, -20),
                7.0,
                Solid,
            ),
            room(
                "Server room",
                "Salle des serveurs",
                K::Servers,
                S::Works,
                (20, 27),
                (-19, -9),
                5.0,
                Solid,
            ),
            room(
                "Control centre",
                "Centre de contrôle",
                K::Control,
                S::Works,
                (28, 35),
                (-19, -9),
                6.0,
                Solid,
            ),
            room(
                "Reactor",
                "Réacteur",
                K::Reactor,
                S::Works,
                (20, 35),
                (-5, 13),
                16.0,
                Solid,
            ),
            room(
                "Mechanical workshop",
                "Atelier mécanique",
                K::Workshop,
                S::Works,
                (39, 52),
                (-29, -17),
                7.0,
                Solid,
            ),
            room(
                "Storeroom",
                "Entrepôt",
                K::Store,
                S::Works,
                (39, 52),
                (-16, -4),
                6.0,
                Solid,
            ),
            room(
                "Air recycling",
                "Recyclage de l'air",
                K::Air,
                S::Works,
                (39, 52),
                (-3, 5),
                5.0,
                Solid,
            ),
            room(
                "Waterworks",
                "Station d'eau",
                K::Water,
                S::Works,
                (39, 52),
                (6, 13),
                5.0,
                Solid,
            ),
            room(
                "Gymnasium",
                "Gymnase",
                K::Gym,
                S::Lounge,
                (39, 52),
                (17, 27),
                7.0,
                Solid,
            ),
            room(
                "Changing rooms",
                "Vestiaires",
                K::Lockers,
                S::Lab,
                (39, 52),
                (28, 33),
                4.0,
                Solid,
            ),
        ];
        // The cabins, all along the south corridor.
        for k in 0..CABINS {
            let x0 = CABINS_FROM + 6 * k;
            rooms.push(room(
                &format!("Cabin {}", k + 1),
                &format!("Cabine {}", k + 1),
                K::Cabin,
                S::Cabin,
                (x0, x0 + 5),
                (37, 42),
                3.4,
                Glass,
            ));
        }
        rooms
    })
}

const CABINS: i32 = 14;
const CABINS_FROM: i32 = -32;

/// A range of cells: from, included, to, excluded.
type Span = (i32, i32);

/// The doorways: cells through the walls, across (x) and along (z).
fn doorways() -> Vec<(Span, Span)> {
    let mut doors = vec![
        // The promenade, open wide on the gate's side and to the south.
        ((1, 5), (-30, -29)),
        ((1, 5), (-9, -8)),
        ((-11, -10), (-20, -18)),
        ((16, 17), (-20, -18)),
        // The lounge, the briefing room, the mess hall, the kitchen.
        ((-5, -3), (-6, -5)),
        ((-11, -10), (0, 2)),
        ((-4, -3), (6, 7)),
        ((-11, -10), (9, 11)),
        ((9, 11), (-6, -5)),
        ((16, 17), (0, 2)),
        ((3, 4), (1, 3)),
        ((12, 13), (7, 8)),
        ((6, 7), (13, 14)),
        // The garden and the holotheatre.
        ((2, 5), (16, 17)),
        ((-11, -10), (24, 26)),
        ((2, 5), (33, 34)),
        ((20, 21), (24, 26)),
        ((27, 28), (15, 17)),
        ((35, 36), (24, 26)),
        // The laboratories.
        ((-14, -13), (-26, -24)),
        ((-30, -29), (-26, -24)),
        ((-26, -25), (-20, -19)),
        ((-30, -29), (-15, -13)),
        ((-26, -24), (-9, -8)),
        ((-14, -13), (-15, -13)),
        ((-22, -21), (-12, -11)),
        // The observatory and the map room.
        ((-23, -21), (-6, -5)),
        ((-14, -13), (0, 2)),
        ((-25, -24), (7, 8)),
        ((-20, -18), (13, 14)),
        ((-30, -29), (10, 11)),
        // The infirmary; the quarantine has no other way out.
        ((-22, -20), (16, 17)),
        ((-14, -13), (20, 22)),
        ((-26, -25), (25, 26)),
        ((-18, -17), (25, 26)),
        ((-14, -13), (29, 30)),
        // The Big Rip centre, the greenhouse, the samples, the panoramic lounge.
        ((-47, -46), (-24, -22)),
        ((-33, -32), (-24, -22)),
        ((-40, -39), (-16, -15)),
        ((-47, -46), (-5, -3)),
        ((-33, -32), (-5, -3)),
        ((-40, -39), (6, 7)),
        ((-42, -40), (13, 14)),
        ((-40, -38), (16, 17)),
        ((-32, -31), (33, 34)),
        // The works.
        ((19, 20), (-26, -24)),
        ((35, 36), (-26, -24)),
        ((19, 20), (-15, -14)),
        ((27, 28), (-12, -11)),
        ((35, 36), (-15, -13)),
        ((31, 33), (-9, -8)),
        ((31, 32), (-20, -19)),
        ((27, 29), (-6, -5)),
        ((19, 20), (4, 6)),
        ((35, 36), (4, 6)),
        ((27, 28), (13, 14)),
        ((38, 39), (-26, -24)),
        ((52, 53), (-26, -24)),
        ((45, 46), (-17, -16)),
        ((38, 39), (-8, -6)),
        ((38, 39), (0, 1)),
        ((52, 53), (0, 1)),
        ((45, 46), (5, 6)),
        ((44, 46), (13, 14)),
        ((44, 46), (16, 17)),
        ((52, 53), (21, 23)),
        ((45, 46), (27, 28)),
        ((47, 49), (33, 34)),
    ];
    for k in 0..CABINS {
        let x0 = CABINS_FROM + 6 * k;
        doors.push(((x0 + 2, x0 + 3), (36, 37)));
    }
    doors
}

/// A doorway: the middle of it on the deck, and the rooms it joins.
#[derive(Clone, Copy, Debug)]
pub struct Door {
    pub at: [f32; 2],
    pub sides: [u8; 2],
}

/// The spaceport's control tower, standing in its corner by the entrance: cells of hull.
pub const TOWER: (Span, Span) = ((-55, -47), (-43, -35));

/// Something standing on the deck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prop {
    /// A round planter with a tree.
    Planter { at: [f32; 2], radius: f32 },
    /// A bench, long along x or along z.
    Bench { at: [f32; 2], along_x: bool },
    /// A kiosk against a wall, its screen toward `facing`.
    Kiosk {
        min: [f32; 2],
        max: [f32; 2],
        facing: [f32; 2],
    },
    /// A pillar of screens, the station's map.
    Pillar { at: [f32; 2] },
    /// A cargo container.
    Container {
        min: [f32; 2],
        max: [f32; 2],
        height: f32,
        color: [f32; 3],
    },
    /// A statue on its plinth, looking toward `facing`; `scale` 1 is life-size.
    Statue {
        at: [f32; 2],
        scale: f32,
        facing: [f32; 2],
    },
    /// A bed (in a cabin).
    Bed { min: [f32; 2], max: [f32; 2] },
    /// A desk with a screen on its +x side (in a cabin).
    Desk { min: [f32; 2], max: [f32; 2] },
    /// A sofa for two, seen by who sits in it toward `facing` (along x or z).
    Sofa { at: [f32; 2], facing: [f32; 2] },
    /// A table or a counter, `height` metres high, things on it.
    Table {
        min: [f32; 2],
        max: [f32; 2],
        height: f32,
    },
    /// A console: a desk and its slanted screen, used looking toward `facing`.
    Console { at: [f32; 2], facing: [f32; 2] },
    /// A rack: servers, shelves, lockers.
    Rack {
        min: [f32; 2],
        max: [f32; 2],
        height: f32,
        lit: Tint,
    },
    /// A glass column full of something that glows.
    Tank {
        at: [f32; 2],
        radius: f32,
        height: f32,
        tint: Tint,
    },
    /// A hologram over its pedestal: a globe of light this wide.
    Holo { at: [f32; 2], radius: f32 },
    /// A bed of plants, or a hedge.
    Plot { min: [f32; 2], max: [f32; 2] },
    /// A machine.
    Machine {
        min: [f32; 2],
        max: [f32; 2],
        height: f32,
    },
    /// A great screen standing against a wall.
    Screen {
        min: [f32; 2],
        max: [f32; 2],
        height: f32,
    },
    /// A hospital bed.
    Cot { min: [f32; 2], max: [f32; 2] },
    /// The observatory's telescope.
    Telescope { at: [f32; 2] },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tint {
    Cyan,
    Green,
    Magenta,
    Amber,
}

/// The ground a prop stands on.
pub fn footprint(prop: &Prop) -> ([f32; 2], [f32; 2]) {
    let round = |at: [f32; 2], r: f32| ([at[0] - r, at[1] - r], [at[0] + r, at[1] + r]);
    let long = |at: [f32; 2], x: f32, z: f32| ([at[0] - x, at[1] - z], [at[0] + x, at[1] + z]);
    match *prop {
        Prop::Planter { at, radius } => round(at, radius),
        Prop::Bench { at, along_x: true } => long(at, 1.6, 0.35),
        Prop::Bench { at, along_x: false } => long(at, 0.35, 1.6),
        Prop::Pillar { at } => round(at, 1.2),
        Prop::Statue { at, scale, .. } => round(at, 0.95 * scale + 0.25),
        Prop::Sofa { at, facing } if facing[0].abs() > 0.5 => long(at, 0.5, 1.25),
        Prop::Sofa { at, .. } => long(at, 1.25, 0.5),
        Prop::Console { at, facing } if facing[0].abs() > 0.5 => long(at, 0.5, 1.0),
        Prop::Console { at, .. } => long(at, 1.0, 0.5),
        Prop::Tank { at, radius, .. } => round(at, radius),
        Prop::Holo { at, radius } => round(at, radius.min(2.0)),
        Prop::Telescope { at } => round(at, 1.75),
        Prop::Kiosk { min, max, .. }
        | Prop::Container { min, max, .. }
        | Prop::Bed { min, max }
        | Prop::Desk { min, max }
        | Prop::Table { min, max, .. }
        | Prop::Rack { min, max, .. }
        | Prop::Plot { min, max }
        | Prop::Machine { min, max, .. }
        | Prop::Screen { min, max, .. }
        | Prop::Cot { min, max } => (min, max),
    }
}

/// What someone of the station does there, seen from their clothes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Role {
    Explorer,
    Scientist,
    Technician,
    Medic,
    Steward,
    Resident,
}

pub const ROLES: [Role; 6] = [
    Role::Explorer,
    Role::Scientist,
    Role::Technician,
    Role::Medic,
    Role::Steward,
    Role::Resident,
];

/// How they hold themselves.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Pose {
    Standing,
    /// One hand raised, speaking.
    Talking,
    /// Both hands before them, at a console or a table.
    Working,
    Sitting,
}

pub const POSES: [Pose; 4] = [Pose::Standing, Pose::Talking, Pose::Working, Pose::Sitting];

/// Someone who lives aboard, not a player: for now they stay where they are.
#[derive(Clone, Copy, Debug)]
pub struct Npc {
    pub at: [f32; 2],
    /// Radians about the station's up; 0 looks along -z.
    pub heading: f32,
    pub role: Role,
    pub pose: Pose,
}

/// The heading that looks along a direction of the deck.
pub fn heading_along(d: [f32; 2]) -> f32 {
    (-d[0]).atan2(-d[1])
}

/// What a cell of the deck is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    /// The station's hull: a wall where it meets the deck.
    Hull,
    /// Deck, in this room (an index into [`rooms`]).
    Floor(u8),
    /// Open space beyond a force field: the spaceport's mouth.
    Field,
}

/// Room round a point that stands clear of things, for a body walking by.
const BODY: f32 = 0.45;

fn cell_of(p: [f32; 2]) -> [i32; 2] {
    p.map(|v| (v / CELL).floor() as i32)
}

/// The middle of a cell.
fn center(c: [i32; 2]) -> [f32; 2] {
    c.map(|v| (v as f32 + 0.5) * CELL)
}

/// The ways on foot to one point of the deck, from every cell of it (see [`Deck::guide`]).
pub struct Guide {
    /// For each cell, the next one on the way.
    next: Vec<Option<u32>>,
    /// For each cell, how far there is still to walk, metres.
    left: Vec<f32>,
}

/// The walkable deck, as a grid, what stands on it and who.
pub struct Deck {
    min: [i32; 2],
    size: [i32; 2],
    cells: Vec<Cell>,
    pub doors: Vec<Door>,
    pub props: Vec<Prop>,
    pub npcs: Vec<Npc>,
    /// The ground one cannot walk through: rectangles on the deck, in metres.
    obstacles: Vec<([f32; 2], [f32; 2])>,
    /// For each cell, the obstacles within a metre of it.
    near: Vec<Vec<u16>>,
    /// For each cell, whether its middle can be walked to from the hangar's entrance.
    reached: Vec<bool>,
}

/// The deck, laid out once.
pub fn deck() -> &'static Deck {
    static DECK: OnceLock<Deck> = OnceLock::new();
    DECK.get_or_init(Deck::layout)
}

impl Deck {
    fn layout() -> Self {
        let min = [-60, -110];
        let size = [128, 156];
        let mut deck = Self {
            min,
            size,
            cells: vec![Cell::Hull; (size[0] * size[1]) as usize],
            doors: Vec::new(),
            props: Vec::new(),
            npcs: Vec::new(),
            obstacles: Vec::new(),
            near: vec![Vec::new(); (size[0] * size[1]) as usize],
            reached: Vec::new(),
        };
        for (i, room) in rooms().iter().enumerate() {
            deck.lay(room.x, room.z, Cell::Floor(i as u8));
        }
        deck.lay(TOWER.0, TOWER.1, Cell::Hull);
        let port = &rooms()[HANGAR];
        deck.lay(port.x, (port.z.0 - 2, port.z.0), Cell::Field);
        for (x, z) in doorways() {
            deck.lay(x, z, Cell::Floor(PASSAGE as u8));
            let side = |x: i32, z: i32| match deck.cell(x, z) {
                Cell::Floor(room) if room as usize != PASSAGE => Some(room),
                _ => None,
            };
            let along = side(x.0, z.0 - 1).zip(side(x.0, z.1));
            let across = side(x.0 - 1, z.0).zip(side(x.1, z.0));
            if let Some((a, b)) = along.or(across) {
                deck.doors.push(Door {
                    at: [(x.0 + x.1) as f32, (z.0 + z.1) as f32].map(|v| v * CELL / 2.0),
                    sides: [a, b],
                });
            }
        }
        // Before each doorway, two cells stay clear.
        let clear: Vec<([f32; 2], [f32; 2])> = doorways()
            .into_iter()
            .map(|(x, z)| {
                let (wide, long) = (x.1 - x.0, z.1 - z.0);
                let walls = |x: i32, z: i32| deck.cell(x, z) == Cell::Hull;
                let through_x = walls(x.0, z.0 - 1) && walls(x.0, z.1);
                let (gx, gz) = if through_x { (2, 0) } else { (0, 2) };
                let _ = (wide, long);
                (
                    [(x.0 - gx) as f32 * CELL, (z.0 - gz) as f32 * CELL],
                    [(x.1 + gx) as f32 * CELL, (z.1 + gz) as f32 * CELL],
                )
            })
            .collect();
        for (i, room) in rooms().iter().enumerate() {
            let mut set = Furnisher {
                deck: &mut deck,
                clear: &clear,
                rng: Rng::new(0xDEC4 + i as u64 * 977),
            };
            set.furnish(room);
        }
        let entrance = [rules::ENTRANCE[0], rules::ENTRANCE[2]];
        let ways = deck.ways(entrance, None);
        deck.reached = ways.iter().map(Option::is_some).collect();
        deck
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        // (From millions of kilometres off too, in ultra-boost.)
        let (i, k) = (x.saturating_sub(self.min[0]), z.saturating_sub(self.min[1]));
        (i >= 0 && k >= 0 && i < self.size[0] && k < self.size[1])
            .then(|| (k * self.size[0] + i) as usize)
    }

    fn lay(&mut self, x: Span, z: Span, cell: Cell) {
        for k in z.0..z.1 {
            for i in x.0..x.1 {
                if let Some(at) = self.index(i, k) {
                    self.cells[at] = cell;
                }
            }
        }
    }

    fn obstruct(&mut self, min: [f32; 2], max: [f32; 2]) {
        let number = self.obstacles.len() as u16;
        self.obstacles.push((min, max));
        let cell = |v: f32| (v / CELL).floor() as i32;
        for z in cell(min[1] - 1.0)..=cell(max[1] + 1.0) {
            for x in cell(min[0] - 1.0)..=cell(max[0] + 1.0) {
                if let Some(at) = self.index(x, z) {
                    self.near[at].push(number);
                }
            }
        }
    }

    /// The cell at grid coordinates `(x, z)`; hull outside the grid.
    pub fn cell(&self, x: i32, z: i32) -> Cell {
        self.index(x, z).map_or(Cell::Hull, |i| self.cells[i])
    }

    pub fn cell_at(&self, x: f32, z: f32) -> Cell {
        self.cell((x / CELL).floor() as i32, (z / CELL).floor() as i32)
    }

    /// Whether a point is over the deck's grid, its rooms and its hull (off it, the giant
    /// station round them: [`crate::city`]).
    pub fn on_grid(&self, x: f32, z: f32) -> bool {
        self.index((x / CELL).floor() as i32, (z / CELL).floor() as i32)
            .is_some()
    }

    /// The room at a point of the deck (its index), if it is deck.
    pub fn room_index(&self, x: f32, z: f32) -> Option<usize> {
        match self.cell_at(x, z) {
            Cell::Floor(room) => Some(room as usize),
            _ => None,
        }
    }

    pub fn room_at(&self, x: f32, z: f32) -> Option<&'static Room> {
        self.room_index(x, z).map(|i| &rooms()[i])
    }

    /// Whether a circle of this radius at `(x, z)` lies on the deck, wall to wall.
    pub fn on_deck(&self, x: f32, z: f32, radius: f32) -> bool {
        [
            (x - radius, z - radius),
            (x + radius, z - radius),
            (x - radius, z + radius),
            (x + radius, z + radius),
            (x, z),
        ]
        .iter()
        .all(|(cx, cz)| matches!(self.cell_at(*cx, *cz), Cell::Floor(_)))
    }

    /// Whether a body of this radius (a metre at most) can stand at `(x, z)`: on the deck, clear
    /// of what and who stands on it.
    pub fn walkable(&self, x: f32, z: f32, radius: f32) -> bool {
        self.on_deck(x, z, radius) && !self.blocked([x, z], radius) && !self.met([x, z], radius)
    }

    fn blocked(&self, at: [f32; 2], radius: f32) -> bool {
        let cell = |v: f32| (v / CELL).floor() as i32;
        let Some(i) = self.index(cell(at[0]), cell(at[1])) else {
            return false;
        };
        self.near[i].iter().any(|&k| {
            let (min, max) = self.obstacles[k as usize];
            (0..2).all(|a| at[a] > min[a] - radius && at[a] < max[a] + radius)
        })
    }

    /// Whether a body there would walk into one of the station's people standing.
    pub fn met(&self, at: [f32; 2], radius: f32) -> bool {
        self.npcs.iter().any(|n| {
            n.pose != Pose::Sitting && (n.at[0] - at[0]).hypot(n.at[1] - at[1]) < radius + 0.22
        })
    }

    /// Whether nothing but air is between two points of the deck, as far as walls go.
    pub fn sees(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        self.along(a, b, 0.5, |x, z| !matches!(self.cell_at(x, z), Cell::Hull))
    }

    fn along(&self, a: [f32; 2], b: [f32; 2], step: f32, ok: impl Fn(f32, f32) -> bool) -> bool {
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as i32;
        (0..=n).all(|i| {
            let t = i as f32 / n as f32;
            ok(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
        })
    }

    /// The quickest ways on foot to a point from everywhere, keeping to the middle of corridors
    /// and lanes, and off what `avoid` says (as well as what stands on the deck).
    pub fn guide(&self, to: [f32; 2], avoid: impl Fn([f32; 2]) -> bool) -> Guide {
        let count = self.cells.len();
        let at = |i: usize| {
            let (x, z) = (i as i32 % self.size[0], i as i32 / self.size[0]);
            [x + self.min[0], z + self.min[1]]
        };
        let open: Vec<bool> = (0..count)
            .map(|i| {
                let p = center(at(i));
                matches!(self.cells[i], Cell::Floor(_))
                    && self.walkable(p[0], p[1], BODY)
                    && !avoid(p)
            })
            .collect();
        const AROUND: [[i32; 2]; 8] = [
            [0, 1],
            [0, -1],
            [1, 0],
            [-1, 0],
            [1, 1],
            [1, -1],
            [-1, 1],
            [-1, -1],
        ];
        let near = |c: [i32; 2], d: [i32; 2]| self.index(c[0] + d[0], c[1] + d[1]);
        // Beside something, a step counts for half as much again.
        let tight: Vec<bool> = (0..count)
            .map(|i| {
                let c = at(i);
                AROUND.iter().any(|d| near(c, *d).is_none_or(|n| !open[n]))
            })
            .collect();
        let mut next = vec![None; count];
        let mut left = vec![f32::INFINITY; count];
        let mut cost = vec![u32::MAX; count];
        let mut queue = std::collections::BinaryHeap::new();
        let goal = cell_of(to);
        if let Some(g) = self.index(goal[0], goal[1]) {
            next[g] = Some(g as u32);
            left[g] = 0.0;
            cost[g] = 0;
            queue.push(std::cmp::Reverse((0u32, g)));
        }
        while let Some(std::cmp::Reverse((so_far, i))) = queue.pop() {
            if so_far > cost[i] {
                continue;
            }
            let c = at(i);
            for d in AROUND {
                let Some(n) = near(c, d).filter(|n| open[*n]) else {
                    continue;
                };
                let slant = d[0] != 0 && d[1] != 0;
                // Never across a corner, nor through something between two cells.
                let clear = |d| near(c, d).is_some_and(|n| open[n]);
                if slant && !(clear([d[0], 0]) && clear([0, d[1]])) {
                    continue;
                }
                let (a, b) = (center(c), center(at(n)));
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                if open[i] && !self.walkable(mid[0], mid[1], BODY) {
                    continue;
                }
                let (step, length) = if slant {
                    (14, CELL * std::f32::consts::SQRT_2)
                } else {
                    (10, CELL)
                };
                let total = so_far + if tight[n] { step * 3 / 2 } else { step };
                if total < cost[n] {
                    cost[n] = total;
                    next[n] = Some(i as u32);
                    left[n] = left[i] + length;
                    queue.push(std::cmp::Reverse((total, n)));
                }
            }
        }
        Guide { next, left }
    }

    /// The way ahead by a guide from where one is, for a number of steps: points at the cells'
    /// middles, each with how far there is still to walk from it. Empty when there is none.
    pub fn ahead(&self, guide: &Guide, from: [f32; 2], steps: usize) -> Vec<([f32; 2], f32)> {
        let c = cell_of(from);
        // Standing beside something, the nearest cell that has a way.
        let start = (-2i32..=2)
            .flat_map(|z| (-2i32..=2).map(move |x| [x, z]))
            .map(|d| [c[0].saturating_add(d[0]), c[1].saturating_add(d[1])])
            .filter_map(|n| Some((n, self.index(n[0], n[1])?)))
            .filter(|(n, i)| guide.next[*i].is_some() && (*n == c || self.sees(from, center(*n))))
            .min_by(|a, b| {
                let far = |n: [i32; 2]| {
                    let p = center(n);
                    (p[0] - from[0]).hypot(p[1] - from[1])
                };
                far(a.0).total_cmp(&far(b.0))
            });
        let Some((_, mut i)) = start else {
            return Vec::new();
        };
        let mut way = Vec::new();
        for _ in 0..steps {
            let x = i as i32 % self.size[0] + self.min[0];
            let z = i as i32 / self.size[0] + self.min[1];
            way.push((center([x, z]), guide.left[i]));
            match guide.next[i] {
                Some(n) if n as usize != i => i = n as usize,
                _ => break,
            }
        }
        way
    }

    /// Each cell's next step toward `to` (breadth first, from it back, round what stands on the
    /// deck), as far as `from` if one is given. Ways to the same point all join into one tree.
    fn ways(&self, to: [f32; 2], from: Option<[f32; 2]>) -> Vec<Option<[i32; 2]>> {
        let goal = cell_of(to);
        let start = from.map(cell_of);
        let mut next: Vec<Option<[i32; 2]>> = vec![None; self.cells.len()];
        let Some(g) = self.index(goal[0], goal[1]) else {
            return next;
        };
        next[g] = Some(goal);
        let open = |p: [f32; 2]| self.walkable(p[0], p[1], BODY);
        let mut queue = VecDeque::from([goal]);
        while let Some(at) = queue.pop_front() {
            if Some(at) == start {
                break;
            }
            for d in [[0, 1], [0, -1], [1, 0], [-1, 0]] {
                let near = [at[0] + d[0], at[1] + d[1]];
                let Some(i) = self.index(near[0], near[1]) else {
                    continue;
                };
                if next[i].is_some() || !matches!(self.cells[i], Cell::Floor(_)) {
                    continue;
                }
                let (a, b) = (center(at), center(near));
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                // One may start or end beside something, where a cell's middle is not clear.
                let edge = (Some(near) == start && !open(b)) || (at == goal && !open(a));
                if edge || (open(b) && open(mid)) {
                    next[i] = Some(at);
                    queue.push_back(near);
                }
            }
        }
        next
    }

    /// The way from one point of the deck to another, cell by cell, as points at the cells'
    /// middles. Empty when there is none.
    pub fn path(&self, from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
        let next = self.ways(to, Some(from));
        let goal = cell_of(to);
        let mut at = cell_of(from);
        let mut path = Vec::new();
        while let Some(on) = self.index(at[0], at[1]).and_then(|i| next[i]) {
            path.push(center(at));
            if at == goal {
                break;
            }
            at = on;
        }
        path
    }

    /// The same way as one would walk it: straight wherever nothing is in between, from where one
    /// is to the very point asked for.
    pub fn walk(&self, from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
        let cells = self.path(from, to);
        if cells.is_empty() {
            return Vec::new();
        }
        let mut points = vec![from];
        points.extend(&cells[1..cells.len().max(2) - 1]);
        points.push(to);
        let straight = |a: [f32; 2], b: [f32; 2]| {
            self.along(a, b, 0.25, |x, z| self.walkable(x, z, BODY - 0.02))
        };
        let mut walk = Vec::new();
        let mut i = 0;
        while i + 1 < points.len() {
            // No farther ahead than needed: a corridor's length.
            let last = (i + 40).min(points.len() - 1);
            let mut j = last;
            while j > i + 1 && !straight(points[i], points[j]) {
                j -= 1;
            }
            walk.push(points[j]);
            i = j;
        }
        walk
    }

    /// Somewhere to stand in a room, clear of everything and that can be walked to, at the middle
    /// of a cell.
    pub fn somewhere(&self, room: usize, rng: &mut Rng) -> Option<[f32; 2]> {
        let r = &rooms()[room];
        (0..60).find_map(|_| {
            let x = rng.range(r.x.0 as f32, r.x.1 as f32).floor();
            let z = rng.range(r.z.0 as f32, r.z.1 as f32).floor();
            let p = [(x + 0.5) * CELL, (z + 0.5) * CELL];
            // In the hangar, only this side of the ships.
            let reached = self
                .index(x as i32, z as i32)
                .is_some_and(|i| self.reached[i]);
            (reached
                && self.room_index(p[0], p[1]) == Some(room)
                && self.walkable(p[0], p[1], BODY)
                && (room != HANGAR || p[1] > rules::CROSS_LANE_Z))
                .then_some(p)
        })
    }

    /// The grid's cells, from the lowest (included) to the highest (excluded).
    pub fn grid_bounds(&self) -> ([i32; 2], [i32; 2]) {
        (
            self.min,
            [self.min[0] + self.size[0], self.min[1] + self.size[1]],
        )
    }

    /// Every cell of deck: its grid coordinates and its room.
    pub fn floor_cells(&self) -> impl Iterator<Item = (i32, i32, u8)> + '_ {
        (self.min[1]..self.min[1] + self.size[1]).flat_map(move |z| {
            (self.min[0]..self.min[0] + self.size[0]).filter_map(move |x| match self.cell(x, z) {
                Cell::Floor(room) => Some((x, z, room)),
                _ => None,
            })
        })
    }
}

/// Puts things and people in the rooms: what would stand in a doorway's way, in a wall or in
/// something else is left out.
struct Furnisher<'a> {
    deck: &'a mut Deck,
    clear: &'a [([f32; 2], [f32; 2])],
    rng: Rng,
}

const NORTH: [f32; 2] = [0.0, -1.0];
const SOUTH: [f32; 2] = [0.0, 1.0];
const EAST: [f32; 2] = [1.0, 0.0];
const WEST: [f32; 2] = [-1.0, 0.0];

fn overlap(a: &([f32; 2], [f32; 2]), b: &([f32; 2], [f32; 2])) -> bool {
    (0..2).all(|k| a.0[k] < b.1[k] - 0.01 && a.1[k] > b.0[k] + 0.01)
}

impl Furnisher<'_> {
    /// A prop set there, if there is room for it.
    fn put(&mut self, prop: Prop) -> bool {
        let ground = footprint(&prop);
        let (lo, hi) = ground;
        let inside = [
            lo,
            [lo[0], hi[1]],
            [hi[0], lo[1]],
            hi,
            [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
        ]
        .iter()
        .all(|p| {
            // A hair inside, for what stands against a wall.
            let x = p[0] + ((lo[0] + hi[0]) / 2.0 - p[0]).signum() * 0.02;
            let z = p[1] + ((lo[1] + hi[1]) / 2.0 - p[1]).signum() * 0.02;
            matches!(self.deck.cell_at(x, z), Cell::Floor(_))
        });
        if !inside
            || self.clear.iter().any(|c| overlap(c, &ground))
            || self.deck.obstacles.iter().any(|o| overlap(o, &ground))
        {
            return false;
        }
        self.deck.props.push(prop);
        self.deck.obstruct(lo, hi);
        true
    }

    fn person(&mut self, at: [f32; 2], toward: [f32; 2], role: Role, pose: Pose) {
        let in_the_way = self
            .clear
            .iter()
            .any(|c| (0..2).all(|k| at[k] > c.0[k] && at[k] < c.1[k]));
        if pose != Pose::Sitting && (in_the_way || !self.deck.walkable(at[0], at[1], 0.3)) {
            return;
        }
        self.deck.npcs.push(Npc {
            at,
            heading: heading_along(toward),
            role,
            pose,
        });
    }

    /// People standing round a point, speaking together.
    fn group(&mut self, at: [f32; 2], count: usize, role: Role) {
        let turn = self.rng.range(0.0, std::f32::consts::TAU);
        for i in 0..count {
            let a = turn + i as f32 / count as f32 * std::f32::consts::TAU;
            let d = [a.cos(), a.sin()];
            let r = 0.85;
            let pose = if i == 0 {
                Pose::Talking
            } else {
                Pose::Standing
            };
            self.person(
                [at[0] + d[0] * r, at[1] + d[1] * r],
                [-d[0], -d[1]],
                role,
                pose,
            );
        }
    }

    /// A sofa, and who sits in it (`chance` for each of its two seats).
    fn sofa(&mut self, at: [f32; 2], facing: [f32; 2], role: Role, chance: f32) {
        if !self.put(Prop::Sofa { at, facing }) {
            return;
        }
        for side in [-0.6, 0.6] {
            if self.rng.unit() < chance {
                // Sideways along the sofa, a little to its front.
                let p = [
                    at[0] + facing[1] * side + facing[0] * 0.1,
                    at[1] + facing[0] * side + facing[1] * 0.1,
                ];
                self.person(p, facing, role, Pose::Sitting);
            }
        }
    }

    /// A console, and who works at it.
    fn console(&mut self, at: [f32; 2], facing: [f32; 2], role: Role, chance: f32) {
        if self.put(Prop::Console { at, facing }) && self.rng.unit() < chance {
            let p = [at[0] - facing[0] * 0.95, at[1] - facing[1] * 0.95];
            self.person(p, facing, role, Pose::Working);
        }
    }

    /// A low table with sofas round it.
    fn corner(&mut self, at: [f32; 2], role: Role, chance: f32) {
        self.put(Prop::Table {
            min: [at[0] - 0.75, at[1] - 0.75],
            max: [at[0] + 0.75, at[1] + 0.75],
            height: 0.5,
        });
        for d in [NORTH, SOUTH, EAST, WEST] {
            let p = [at[0] - d[0] * 2.1, at[1] - d[1] * 2.1];
            self.sofa(p, d, role, chance);
        }
    }

    /// Racks in rows along z, every `step` metres across.
    fn racks(&mut self, lo: [f32; 2], hi: [f32; 2], step: f32, height: f32, lit: Tint) {
        let mut x = lo[0];
        while x + 1.0 <= hi[0] {
            let mut z = lo[1];
            while z + 3.0 <= hi[1] + 0.01 {
                self.put(Prop::Rack {
                    min: [x, z],
                    max: [x + 1.0, z + 3.0],
                    height,
                    lit,
                });
                z += 3.0;
            }
            x += step;
        }
    }

    #[allow(clippy::too_many_lines)]
    fn furnish(&mut self, room: &Room) {
        use Role as R;
        let ([x0, z0], [x1, z1]) = room.bounds();
        let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        match room.kind {
            Kind::Passage | Kind::Gate => {}
            Kind::Corridor => self.corridor(room),
            Kind::Hangar => self.hangar(room),
            Kind::Promenade => {
                self.put(Prop::Pillar { at: [cx - 9.0, cz] });
                self.put(Prop::Statue {
                    at: [cx + 9.0, cz],
                    scale: 1.6,
                    facing: WEST,
                });
                for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let at = [cx + sx * 14.0, cz + sz * 10.0];
                    self.put(Prop::Planter { at, radius: 2.6 });
                    for dz in [-4.2f32, 4.2] {
                        let facing = [0.0, dz.signum()];
                        self.sofa([at[0], at[1] + dz], facing, R::Resident, 0.45);
                    }
                    // Kiosks along both walls.
                    let (kx, facing) = if sx < 0.0 {
                        (x0, EAST)
                    } else {
                        (x1 - 3.5, WEST)
                    };
                    let kz = cz + sz * 9.5;
                    self.put(Prop::Kiosk {
                        min: [kx, kz - 3.5],
                        max: [kx + 3.5, kz + 3.5],
                        facing,
                    });
                    self.person(
                        [kx + 1.75 + facing[0] * 2.9, kz + 1.0],
                        [-facing[0], 0.0],
                        R::Steward,
                        Pose::Standing,
                    );
                    self.group([cx + sx * 6.5, cz + sz * 8.0], 3, R::Resident);
                }
                self.group([cx - 5.0, cz + 3.0], 2, R::Explorer);
            }
            Kind::Lounge => {
                // A bar along the north wall, corners of sofas over the rest.
                self.put(Prop::Table {
                    min: [x0 + 2.0, z0 + 2.0],
                    max: [x0 + 9.0, z0 + 3.0],
                    height: 1.1,
                });
                self.put(Prop::Rack {
                    min: [x0 + 2.0, z0],
                    max: [x0 + 9.0, z0 + 0.5],
                    height: 2.5,
                    lit: Tint::Magenta,
                });
                self.person([x0 + 5.0, z0 + 1.2], SOUTH, R::Steward, Pose::Working);
                self.person([x0 + 3.6, z0 + 3.6], NORTH, R::Explorer, Pose::Standing);
                self.person([x0 + 7.0, z0 + 3.6], NORTH, R::Resident, Pose::Talking);
                let mut z = z0 + 9.0;
                while z + 3.0 < z1 {
                    let mut x = x0 + 5.0;
                    while x + 3.0 < x1 {
                        self.corner([x, z], R::Explorer, 0.3);
                        x += 8.0;
                    }
                    z += 8.0;
                }
                self.put(Prop::Planter {
                    at: [x1 - 2.0, z0 + 2.0],
                    radius: 1.4,
                });
            }
            Kind::Briefing | Kind::Theatre => {
                // A great screen to the west, rows of sofas looking at it.
                self.put(Prop::Screen {
                    min: [x0, cz - (z1 - z0) * 0.36],
                    max: [x0 + 0.5, cz + (z1 - z0) * 0.36],
                    height: room.ceiling - 1.0,
                });
                if room.kind == Kind::Theatre {
                    self.put(Prop::Holo {
                        at: [x0 + 5.0, cz],
                        radius: 1.75,
                    });
                }
                self.person([x0 + 2.5, cz + 2.0], EAST, R::Explorer, Pose::Talking);
                let mut x = x0
                    + if room.kind == Kind::Theatre {
                        11.0
                    } else {
                        7.0
                    };
                while x + 2.5 < x1 {
                    let mut z = z0 + 2.6;
                    while z + 1.3 < z1 {
                        // An aisle down the middle.
                        if (z - cz).abs() > 1.8 {
                            self.sofa([x, z], WEST, R::Resident, 0.28);
                        }
                        z += 2.6;
                    }
                    x += 3.4;
                }
            }
            Kind::Canteen => {
                self.put(Prop::Table {
                    min: [x0 + 2.0, z1 - 1.5],
                    max: [x0 + 12.0, z1 - 0.5],
                    height: 1.1,
                });
                self.person([x0 + 5.0, z1 - 2.2], SOUTH, R::Explorer, Pose::Standing);
                self.person([x0 + 7.5, z1 - 2.2], SOUTH, R::Technician, Pose::Standing);
                let mut z = z0 + 4.0;
                while z + 4.0 < z1 {
                    for x in [x0 + 6.5, x0 + 17.0] {
                        self.put(Prop::Table {
                            min: [x - 3.0, z - 0.5],
                            max: [x + 3.0, z + 0.5],
                            height: 0.75,
                        });
                        for dx in [-1.6, 1.6] {
                            self.sofa([x + dx, z - 1.2], SOUTH, R::Technician, 0.3);
                            self.sofa([x + dx, z + 1.2], NORTH, R::Scientist, 0.3);
                        }
                    }
                    z += 5.5;
                }
            }
            Kind::Kitchen => {
                for x in [x0 + 1.0, x0 + 14.0] {
                    self.put(Prop::Table {
                        min: [x, z0 + 4.2],
                        max: [x + 7.0, z0 + 5.4],
                        height: 1.0,
                    });
                    self.person([x + 2.0, z0 + 3.6], SOUTH, R::Steward, Pose::Working);
                    self.person([x + 5.0, z0 + 6.0], NORTH, R::Steward, Pose::Working);
                }
                for x in [x0 + 9.0, x0 + 18.0, x0 + 21.0] {
                    self.put(Prop::Machine {
                        min: [x, z1 - 1.0],
                        max: [x + 2.5, z1],
                        height: 2.0,
                    });
                }
                self.put(Prop::Rack {
                    min: [x0, z0 + 0.5],
                    max: [x0 + 0.75, z0 + 3.5],
                    height: 2.5,
                    lit: Tint::Amber,
                });
            }
            Kind::Garden => {
                self.put(Prop::Tank {
                    at: [cx, cz],
                    radius: 2.0,
                    height: 5.0,
                    tint: Tint::Cyan,
                });
                let mut x = x0 + 5.0;
                let mut k = 0;
                while x + 3.0 < x1 {
                    for z in [z0 + 6.0, cz, z1 - 6.0] {
                        k += 1;
                        self.put(Prop::Planter {
                            at: [x, z],
                            radius: if k % 2 == 0 { 2.6 } else { 2.0 },
                        });
                        self.sofa([x + 4.5, z], WEST, R::Resident, 0.35);
                    }
                    x += 10.0;
                }
                // Hedges along the walls.
                let mut x = x0 + 1.0;
                while x + 4.0 < x1 {
                    for z in [z0 + 0.25, z1 - 1.25] {
                        self.put(Prop::Plot {
                            min: [x, z],
                            max: [x + 4.0, z + 1.0],
                        });
                    }
                    x += 5.0;
                }
                self.group([cx + 5.0, cz + 4.0], 3, R::Resident);
                self.group([cx - 16.0, cz - 4.5], 2, R::Explorer);
                self.person([cx + 3.0, cz - 1.0], WEST, R::Resident, Pose::Standing);
            }
            Kind::Greenhouse => {
                let mut x = x0 + 2.0;
                while x + 2.0 < x1 {
                    let mut z = z0 + 3.0;
                    while z + 5.0 < z1 {
                        self.put(Prop::Plot {
                            min: [x, z],
                            max: [x + 2.0, z + 5.0],
                        });
                        z += 7.0;
                    }
                    x += 4.0;
                }
                for (dx, dz, d) in [
                    (1.0, 6.0, EAST),
                    (5.0, 20.0, WEST),
                    (13.0, 12.0, EAST),
                    (17.0, 28.0, WEST),
                    (21.0, 34.0, EAST),
                ] {
                    self.person([x0 + dx, z0 + dz], d, R::Scientist, Pose::Working);
                }
            }
            Kind::Physics => {
                // A ring of the accelerator's stations round a hologram.
                self.put(Prop::Holo {
                    at: [cx, cz],
                    radius: 2.0,
                });
                for x in [cx - 9.0, cx + 9.0] {
                    self.put(Prop::Table {
                        min: [x - 2.5, cz - 0.6],
                        max: [x + 2.5, cz + 0.6],
                        height: 1.0,
                    });
                    self.person([x - 1.0, cz + 1.2], NORTH, R::Scientist, Pose::Working);
                }
                for x in [cx - 10.0, cx - 6.0, cx - 2.0, cx + 2.0, cx + 6.0, cx + 10.0] {
                    self.console([x, z0 + 0.5], NORTH, R::Scientist, 0.4);
                }
                for x in [cx - 12.0, cx + 9.0] {
                    self.put(Prop::Machine {
                        min: [x, z1 - 2.0],
                        max: [x + 4.0, z1],
                        height: 3.0,
                    });
                }
                self.group([cx + 3.5, cz + 2.5], 2, R::Scientist);
            }
            Kind::Biology => {
                for z in [z0 + 2.0, z0 + 6.0, z1 - 6.0, z1 - 2.0] {
                    self.put(Prop::Tank {
                        at: [x1 - 1.5, z],
                        radius: 1.0,
                        height: 3.2,
                        tint: Tint::Green,
                    });
                }
                for z in [z0 + 5.0, z0 + 14.0] {
                    self.put(Prop::Table {
                        min: [x0 + 4.0, z],
                        max: [x0 + 9.0, z + 1.2],
                        height: 1.0,
                    });
                    self.person([x0 + 5.5, z - 0.7], SOUTH, R::Scientist, Pose::Working);
                    self.person([x0 + 7.5, z + 1.9], NORTH, R::Scientist, Pose::Working);
                }
                self.put(Prop::Rack {
                    min: [x0, z1 - 4.0],
                    max: [x0 + 0.75, z1 - 1.0],
                    height: 2.5,
                    lit: Tint::Green,
                });
            }
            Kind::Cryogenics => {
                for k in 0..5 {
                    let z = z0 + 2.0 + k as f32 * 4.0;
                    for x in [x0 + 1.5, x0 + 5.0, x1 - 1.5] {
                        self.put(Prop::Tank {
                            at: [x, z],
                            radius: 0.8,
                            height: 2.8,
                            tint: Tint::Cyan,
                        });
                    }
                }
                self.console([cx + 1.8, z1 - 0.5], SOUTH, R::Scientist, 1.0);
                self.person([cx + 1.5, cz], WEST, R::Medic, Pose::Standing);
            }
            Kind::Observatory => {
                self.put(Prop::Telescope { at: [cx, cz] });
                for d in [NORTH, SOUTH] {
                    for x in [cx - 8.0, cx + 8.0] {
                        self.console([x, cz + d[1] * 7.0], d, R::Scientist, 0.7);
                    }
                }
                for x in [cx - 10.0, cx + 10.0] {
                    self.sofa([x, cz], [-(x - cx).signum(), 0.0], R::Scientist, 0.5);
                }
                self.group([cx - 4.5, cz + 4.0], 2, R::Scientist);
                self.person([cx + 2.6, cz + 1.0], WEST, R::Scientist, Pose::Working);
            }
            Kind::Maps => {
                for x in [cx - 8.0, cx, cx + 8.0] {
                    self.put(Prop::Holo {
                        at: [x, cz],
                        radius: 1.4,
                    });
                }
                self.person([cx - 4.0, cz], WEST, R::Explorer, Pose::Standing);
                self.person([cx + 2.5, cz + 1.0], WEST, R::Explorer, Pose::Talking);
                self.person([cx + 5.5, cz - 1.0], EAST, R::Scientist, Pose::Working);
                for x in [cx - 12.0, cx + 4.0, cx + 12.0] {
                    self.console([x, z0 + 0.5], NORTH, R::Scientist, 0.4);
                }
            }
            Kind::Cosmology => {
                self.put(Prop::Holo {
                    at: [cx, cz],
                    radius: 3.5,
                });
                for (dx, dz, d) in [
                    (-4.0, 0.0, EAST),
                    (4.0, 0.0, WEST),
                    (0.0, -4.0, SOUTH),
                    (0.0, 4.0, NORTH),
                ] {
                    for s in [-1.6f32, 1.6] {
                        let p = [cx + dx + d[1] * s, cz + dz + d[0] * s];
                        self.console(p, d, R::Scientist, 0.55);
                    }
                }
                self.put(Prop::Screen {
                    min: [cx - 8.0, z0],
                    max: [cx + 8.0, z0 + 0.5],
                    height: 6.0,
                });
                self.racks([x0, z1 - 7.0], [x0 + 5.0, z1 - 1.0], 3.0, 2.5, Tint::Cyan);
                self.group([cx + 8.0, cz + 8.0], 4, R::Scientist);
                self.person([cx - 3.0, z0 + 2.5], NORTH, R::Scientist, Pose::Standing);
            }
            Kind::Samples => {
                self.racks(
                    [x0 + 2.0, z0 + 2.5],
                    [x1 - 1.0, z1 - 3.0],
                    3.0,
                    2.5,
                    Tint::Green,
                );
                self.person([x0 + 4.1, cz], EAST, R::Scientist, Pose::Working);
            }
            Kind::Infirmary => {
                let mut x = x0 + 2.0;
                while x + 1.5 < x1 {
                    for (z, d) in [(z0 + 0.25, 1.0), (z1 - 2.5, -1.0)] {
                        self.put(Prop::Cot {
                            min: [x, z],
                            max: [x + 1.25, z + 2.25],
                        });
                        if self.rng.unit() < 0.3 {
                            let at = [x + 0.6, z + 1.1 + d * 1.8];
                            self.person(at, [0.0, -d], R::Medic, Pose::Working);
                        }
                    }
                    x += 4.0;
                }
                self.put(Prop::Table {
                    min: [cx - 2.5, cz - 0.5],
                    max: [cx + 2.5, cz + 0.5],
                    height: 1.1,
                });
                self.person([cx, cz - 1.1], SOUTH, R::Medic, Pose::Working);
                self.person([cx + 1.0, cz + 1.2], NORTH, R::Resident, Pose::Talking);
            }
            Kind::Quarantine => {
                for x in [x0 + 2.0, x0 + 6.0, x0 + 10.0] {
                    self.put(Prop::Cot {
                        min: [x, z1 - 2.5],
                        max: [x + 1.25, z1 - 0.25],
                    });
                    self.put(Prop::Tank {
                        at: [x + 0.6, z1 - 6.0],
                        radius: 0.8,
                        height: 2.6,
                        tint: Tint::Amber,
                    });
                }
                self.person([x0 + 4.4, z1 - 3.5], SOUTH, R::Medic, Pose::Standing);
            }
            Kind::Pharmacy => {
                self.racks(
                    [x0 + 1.0, z1 - 5.0],
                    [x1 - 1.0, z1 - 1.0],
                    3.0,
                    2.5,
                    Tint::Green,
                );
                self.put(Prop::Table {
                    min: [x0 + 1.0, z0 + 4.5],
                    max: [x0 + 7.0, z0 + 5.5],
                    height: 1.1,
                });
                self.person([x0 + 3.0, z0 + 6.1], NORTH, R::Medic, Pose::Working);
                self.person([x0 + 4.0, z0 + 3.9], SOUTH, R::Resident, Pose::Standing);
            }
            Kind::Drones => {
                for x in [cx - 9.0, cx - 3.0, cx + 3.0, cx + 9.0] {
                    self.put(Prop::Table {
                        min: [x - 1.5, cz - 1.0],
                        max: [x + 1.5, cz + 1.0],
                        height: 1.0,
                    });
                    self.person([x, cz + 1.6], NORTH, R::Technician, Pose::Working);
                }
                for x in [cx - 12.0, cx - 5.0, cx + 2.0] {
                    self.put(Prop::Machine {
                        min: [x, z0],
                        max: [x + 4.0, z0 + 2.0],
                        height: 3.5,
                    });
                }
                self.racks([x0 + 1.0, z1 - 3.0], [x0 + 8.0, z1], 3.0, 2.5, Tint::Amber);
            }
            Kind::Servers => {
                self.racks(
                    [x0 + 2.5, z0 + 2.0],
                    [x1 - 1.0, z1 - 2.0],
                    3.0,
                    3.0,
                    Tint::Cyan,
                );
                self.console([x0 + 3.5, z1 - 0.5], SOUTH, R::Technician, 1.0);
                self.person([x0 + 4.6, cz], EAST, R::Technician, Pose::Standing);
            }
            Kind::Control => {
                self.put(Prop::Screen {
                    min: [x0 + 1.0, z1 - 0.5],
                    max: [x1 - 7.0, z1],
                    height: 4.0,
                });
                for z in [z1 - 6.0, z1 - 10.0] {
                    for x in [x0 + 3.0, x0 + 6.0, x0 + 9.0] {
                        self.console([x, z], SOUTH, R::Technician, 0.7);
                    }
                }
                self.person([cx, z1 - 3.0], SOUTH, R::Explorer, Pose::Standing);
            }
            Kind::Reactor => {
                self.put(Prop::Tank {
                    at: [cx, cz],
                    radius: 4.0,
                    height: 13.0,
                    tint: Tint::Magenta,
                });
                for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let at = [cx + sx * 11.0, cz + sz * 13.0];
                    self.put(Prop::Machine {
                        min: [at[0] - 2.5, at[1] - 2.5],
                        max: [at[0] + 2.5, at[1] + 2.5],
                        height: 5.0,
                    });
                    self.put(Prop::Tank {
                        at: [cx + sx * 7.0, cz + sz * 9.0],
                        radius: 1.0,
                        height: 7.0,
                        tint: Tint::Cyan,
                    });
                }
                for s in [-2.0, 2.0] {
                    self.console([cx + s, cz - 7.0], SOUTH, R::Technician, 0.8);
                    self.console([cx + s, cz + 7.0], NORTH, R::Technician, 0.6);
                }
                self.group([cx + 8.0, cz - 2.0], 2, R::Technician);
            }
            Kind::Workshop => {
                for (dx, dz) in [
                    (5.0, 8.0),
                    (13.0, 8.0),
                    (21.0, 8.0),
                    (9.0, 16.0),
                    (19.0, 16.0),
                ] {
                    self.put(Prop::Machine {
                        min: [x0 + dx - 2.0, z0 + dz - 1.5],
                        max: [x0 + dx + 2.0, z0 + dz + 1.5],
                        height: 2.5,
                    });
                    if self.rng.unit() < 0.7 {
                        self.person(
                            [x0 + dx, z0 + dz + 2.1],
                            NORTH,
                            R::Technician,
                            Pose::Working,
                        );
                    }
                }
                self.racks([x0 + 1.0, z0], [x0 + 12.0, z0 + 3.0], 4.0, 3.0, Tint::Amber);
                self.group([x1 - 5.0, z1 - 4.0], 2, R::Technician);
            }
            Kind::Store => {
                let mut x = x0 + 4.0;
                let mut k = 0;
                while x + 3.0 < x1 {
                    for z in [z0 + 3.0, z0 + 11.0, z0 + 17.0] {
                        k += 1;
                        self.put(Prop::Container {
                            min: [x, z],
                            max: [x + 2.5, z + 5.0],
                            height: 2.5 + (k % 3) as f32 * 1.25,
                            color: CARGO[k % CARGO.len()],
                        });
                    }
                    x += 5.0;
                }
                self.person([x0 + 7.7, cz - 2.0], EAST, R::Technician, Pose::Standing);
                self.person([x0 + 17.7, cz + 4.0], WEST, R::Technician, Pose::Working);
            }
            Kind::Air => {
                for x in [x0 + 4.0, x0 + 10.0, x0 + 16.0, x0 + 22.0] {
                    self.put(Prop::Machine {
                        min: [x - 1.5, z0 + 4.0],
                        max: [x + 1.5, z0 + 8.0],
                        height: 3.5,
                    });
                    self.put(Prop::Tank {
                        at: [x, z1 - 1.5],
                        radius: 1.0,
                        height: 3.5,
                        tint: Tint::Green,
                    });
                }
                self.person([x0 + 7.0, z0 + 6.0], WEST, R::Technician, Pose::Working);
            }
            Kind::Water => {
                for x in [x0 + 3.0, x0 + 9.0, x0 + 17.0, x0 + 23.0] {
                    self.put(Prop::Tank {
                        at: [x, cz],
                        radius: 2.0,
                        height: 4.0,
                        tint: Tint::Cyan,
                    });
                }
                self.console([x0 + 6.0, z0 + 0.5], NORTH, R::Technician, 1.0);
            }
            Kind::Gym => {
                for (k, x) in [x0 + 3.0, x0 + 7.0, x0 + 17.0, x0 + 21.0]
                    .into_iter()
                    .enumerate()
                {
                    for z in [z0 + 6.0, z0 + 13.0] {
                        self.put(Prop::Machine {
                            min: [x - 0.75, z - 1.25],
                            max: [x + 0.75, z + 1.25],
                            height: 1.25,
                        });
                        if k % 2 == 0 {
                            self.person([x, z + 1.8], NORTH, R::Resident, Pose::Working);
                        }
                    }
                }
                self.group([cx, cz + 1.0], 3, R::Resident);
            }
            Kind::Lockers => {
                let mut x = x0 + 1.0;
                while x + 3.0 < x1 {
                    self.put(Prop::Rack {
                        min: [x, z0],
                        max: [x + 3.0, z0 + 0.75],
                        height: 2.25,
                        lit: Tint::Magenta,
                    });
                    self.put(Prop::Bench {
                        at: [x + 1.5, cz],
                        along_x: true,
                    });
                    x += 4.5;
                }
                self.person([x0 + 5.5, z0 + 2.0], NORTH, R::Resident, Pose::Standing);
            }
            Kind::Cabin => {
                self.put(Prop::Bed {
                    min: [x0 + 0.25, z1 - 4.0],
                    max: [x0 + 2.25, z1 - 0.5],
                });
                self.put(Prop::Desk {
                    min: [x1 - 1.0, z0 + 3.5],
                    max: [x1, z0 + 6.5],
                });
                self.put(Prop::Planter {
                    at: [x1 - 1.4, z1 - 1.4],
                    radius: 1.0,
                });
                if self.rng.unit() < 0.4 {
                    self.person([x1 - 1.6, z0 + 5.0], EAST, R::Resident, Pose::Working);
                }
            }
        }
    }

    /// People here and there along a corridor, against its walls: never in the middle.
    fn corridor(&mut self, room: &Room) {
        let ([x0, z0], [x1, z1]) = room.bounds();
        let across = x1 - x0 > z1 - z0;
        let length = (x1 - x0).max(z1 - z0);
        if length < 10.0 || (x1 - x0).min(z1 - z0) < 3.0 {
            return;
        }
        let mut s = self.rng.range(6.0, 20.0);
        while s + 4.0 < length {
            let near = self.rng.unit() < 0.5;
            let wall = if near { 0.6 } else { 3.4 };
            let inward = if near { 1.0 } else { -1.0 };
            let (at, d) = if across {
                ([x0 + s, z0 + wall], [0.0, inward])
            } else {
                ([x0 + wall, z0 + s], [inward, 0.0])
            };
            let role = *self.rng.pick(&ROLES);
            // Another beside them, now and then, and they speak.
            if self.rng.unit() < 0.45 {
                let (beside, along) = if across {
                    ([at[0] + 1.1, at[1]], EAST)
                } else {
                    ([at[0], at[1] + 1.1], SOUTH)
                };
                self.person(at, along, role, Pose::Talking);
                self.person(beside, [-along[0], -along[1]], role, Pose::Standing);
            } else {
                self.person(at, d, role, Pose::Standing);
            }
            s += self.rng.range(14.0, 34.0);
        }
    }

    /// One side of the hangar's esplanade (`s`: -1 to the west, 1 to the east), `z1` its wall.
    fn esplanade(&mut self, s: f32, z1: f32) {
        use Role as R;
        let cx = rules::ENTRANCE[0];
        // A giant beside the gate.
        self.put(Prop::Statue {
            at: [cx + s * 18.0, z1 - 5.0],
            scale: 3.0,
            facing: NORTH,
        });
        for (dx, dz) in [(30.0, 14.0), (50.0, 14.0), (72.0, 14.0)] {
            let at = [cx + s * dx, z1 - dz];
            self.put(Prop::Planter { at, radius: 2.6 });
            for side in [-1.0, 1.0] {
                self.sofa([at[0] + side * 4.2, at[1]], [side, 0.0], R::Explorer, 0.35);
            }
            self.sofa([at[0], at[1] - 4.2], NORTH, R::Resident, 0.5);
        }
        self.put(Prop::Kiosk {
            min: [cx + s * 40.0 - 3.5, z1 - 3.5],
            max: [cx + s * 40.0 + 3.5, z1],
            facing: NORTH,
        });
        self.person(
            [cx + s * 40.0, z1 - 4.4],
            SOUTH,
            R::Explorer,
            Pose::Standing,
        );
        // Plain calls: a loop over a table of these makes LLVM run out of memory.
        self.group([cx + s * 13.0, z1 - 24.0], 3, R::Explorer);
        self.group([cx + s * 24.0, z1 - 24.0], 2, R::Technician);
        self.group([cx + s * 41.0, z1 - 24.0], 4, R::Explorer);
        self.group([cx + s * 61.0, z1 - 24.0], 2, R::Technician);
        // Looking out at the ships, along the cross lane.
        for dx in [9.0, 20.0, 34.0, 55.0, 78.0] {
            let x = cx + s * dx;
            self.person(
                [x, rules::CROSS_LANE_Z + 3.2],
                NORTH,
                R::Explorer,
                Pose::Standing,
            );
        }
        for dx in [16.0, 36.0, 64.0] {
            self.console([cx + s * dx, z1 - 18.5], NORTH, R::Technician, 0.8);
        }
    }

    /// The hangar: the esplanade this side of the ships, where everyone arrives, its middle open
    /// on the view; containers along the walls.
    fn hangar(&mut self, room: &Room) {
        let ([x0, z0], [x1, z1]) = room.bounds();
        for s in [-1.0, 1.0] {
            self.esplanade(s, z1);
        }
        // Cargo along both walls.
        let mut z = z0 + 8.0;
        let mut k = 0;
        while z + 7.0 < z1 - 18.0 {
            for x in [x0 + 1.0, x1 - 3.5] {
                k += 1;
                self.put(Prop::Container {
                    min: [x, z],
                    max: [x + 2.5, z + 6.0],
                    height: 2.5 + (k % 2) as f32 * 2.5,
                    color: CARGO[k % CARGO.len()],
                });
            }
            z += 11.0;
        }
    }
}

/// The containers' colours (linear).
const CARGO: [[f32; 3]; 4] = [
    [0.375, 0.16, 0.05],
    [0.075, 0.175, 0.275],
    [0.3, 0.3, 0.31],
    [0.1, 0.225, 0.125],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_stand_apart() {
        let rooms = rooms();
        for (i, a) in rooms.iter().enumerate() {
            for b in &rooms[i + 1..] {
                // Corridors cross, and the gate and the locks open on what they lead to.
                let open = |r: &Room| matches!(r.kind, Kind::Corridor | Kind::Gate | Kind::Passage);
                if open(a) || open(b) {
                    continue;
                }
                // A wall between any two others.
                let apart = a.x.1 < b.x.0 || b.x.1 < a.x.0 || a.z.1 < b.z.0 || b.z.1 < a.z.0;
                assert!(apart, "{} and {}", a.fr, b.fr);
            }
        }
    }

    #[test]
    fn every_doorway_joins_two_rooms() {
        assert_eq!(deck().doors.len(), doorways().len());
    }

    #[test]
    fn every_room_can_be_visited_and_left() {
        let deck = deck();
        let from = [rules::ARRIVAL[0], rules::ARRIVAL[2]];
        let mut rng = Rng::new(3);
        for (i, room) in rooms().iter().enumerate() {
            if i == PASSAGE {
                continue;
            }
            for _ in 0..4 {
                let to = deck
                    .somewhere(i, &mut rng)
                    .unwrap_or_else(|| panic!("nowhere to stand in {}", room.fr));
                let walk = deck.walk(from, to);
                assert_eq!(walk.last(), Some(&to), "{} cannot be reached", room.fr);
                // Every straight line of it is clear.
                let mut at = from;
                for p in walk {
                    assert!(
                        deck.along(at, p, 0.25, |x, z| deck.walkable(x, z, 0.25)),
                        "{}: {at:?} to {p:?}",
                        room.fr
                    );
                    at = p;
                }
            }
        }
    }

    #[test]
    fn no_room_has_a_corner_one_cannot_reach() {
        let deck = deck();
        for (i, room) in rooms().iter().enumerate() {
            let (mut open, mut reached) = (0, 0);
            for (x, z, r) in deck.floor_cells() {
                let p = center([x, z]);
                if r as usize == i && deck.walkable(p[0], p[1], BODY) {
                    open += 1;
                    reached += deck.reached[deck.index(x, z).unwrap()] as i32;
                }
            }
            let shut = open - reached;
            assert!(
                shut * 8 <= open,
                "{}: {shut} cells of {open} shut off",
                room.fr
            );
        }
    }

    #[test]
    fn every_pad_is_reached_on_foot() {
        let deck = deck();
        let at = rules::ARRIVAL;
        assert!(deck.walkable(at[0], at[2], 0.45));
        for pad in rules::pads() {
            let mut from = [at[0], at[2]];
            for p in rules::walk_to_pad(pad) {
                let to = [p[0], p[2]];
                assert!(
                    deck.along(from, to, 0.5, |x, z| deck.walkable(x, z, 0.35)),
                    "{pad:?}: {from:?} to {to:?}"
                );
                from = to;
            }
        }
    }

    #[test]
    fn the_station_is_peopled_and_furnished() {
        let deck = deck();
        assert!(deck.npcs.len() > 120, "{} people", deck.npcs.len());
        for (i, room) in rooms().iter().enumerate() {
            if matches!(room.kind, Kind::Corridor | Kind::Gate | Kind::Passage) {
                continue;
            }
            let here = |p: [f32; 2]| deck.room_index(p[0], p[1]) == Some(i);
            let things = deck
                .props
                .iter()
                .filter(|p| {
                    let (lo, hi) = footprint(p);
                    here([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
                })
                .count();
            assert!(things >= 2, "{}: {things} things", room.fr);
            let people = deck.npcs.iter().filter(|n| here(n.at)).count();
            assert!(
                people > 0 || room.kind == Kind::Cabin,
                "nobody in {}",
                room.fr
            );
        }
    }

    #[test]
    fn the_guide_leads_to_a_ship_from_every_room() {
        let deck = deck();
        let pad = crate::rules::pads()[40];
        let spot = crate::rules::boarding_spot(pad);
        let goal = [spot[0], spot[2]];
        // Round the ships on their pads, not through them.
        let on_a_pad = |p: [f32; 2]| {
            crate::rules::pads()
                .iter()
                .any(|pad| (p[0] - pad[0]).abs() < 4.0 && (p[1] - pad[2]).abs() < 5.0)
        };
        let guide = deck.guide(goal, on_a_pad);
        let mut rng = Rng::new(7);
        for (k, room) in rooms().iter().enumerate() {
            if k == PASSAGE {
                continue;
            }
            let from = deck.somewhere(k, &mut rng).unwrap();
            if on_a_pad(from) {
                continue;
            }
            let way = deck.ahead(&guide, from, 2_000);
            let (end, left) = *way.last().unwrap();
            assert!(left == 0.0, "{}", room.en);
            assert!((end[0] - goal[0]).hypot(end[1] - goal[1]) < 2.0);
            for pair in way.windows(2) {
                assert!(pair[1].1 < pair[0].1);
                assert!(!on_a_pad(pair[0].0));
            }
            // About as short as the shortest there is.
            let shortest = deck.path(from, goal).len() as f32 * CELL;
            assert!(way[0].1 < shortest * 1.15 + 6.0, "{} {shortest}", way[0].1);
        }
        assert!(deck.ahead(&guide, [1.0e12, 0.0], 10).is_empty());
    }

    #[test]
    fn nothing_is_aboard_from_very_far_away() {
        for far in [1.0e12, -1.0e12, f32::MAX, f32::INFINITY, f32::NAN] {
            assert!(deck().room_at(far, 0.0).is_none() || far.is_nan());
            assert!(!deck().on_deck(0.0, far, 0.35) || far.is_nan());
            deck().walkable(far, far, 0.35);
        }
    }

    #[test]
    fn walls_and_things_stop_a_walker() {
        let deck = deck();
        // Into the force field's open space, the tower.
        assert!(!deck.walkable(6.0, -213.0, 0.35));
        assert!(!deck.walkable(-100.0, -78.0, 0.35));
        // Two rooms do not see each other through their wall, but a room sees itself.
        assert!(!deck.sees([6.0, -38.0], [-40.0, -38.0]));
        assert!(deck.sees([6.0, -38.0], [20.0, -38.0]));
    }
}
