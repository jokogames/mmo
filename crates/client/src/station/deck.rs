//! The walkable deck of Everlasting Encounter, laid out on a grid of 2-metre cells: its rooms,
//! their ceilings and roofs, the things standing on it, and the ways across it.
//!
//! Everything is in the station's frame: metres, the deck at y = 0, its up along +y, the
//! spaceport toward -z.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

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
}

pub struct Room {
    /// What the room is called (for signs and the map, to come).
    #[allow(dead_code)]
    pub name: &'static str,
    /// Cells `[x0, x1)` across and `[z0, z1)` along.
    pub x: (i32, i32),
    pub z: (i32, i32),
    /// Metres up to the ceiling (or the roof's beams).
    pub ceiling: f32,
    pub roof: Roof,
    pub style: Style,
}

impl Room {
    /// Its bounds in metres, on the deck.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (
            Vec2::new(self.x.0 as f32, self.z.0 as f32) * CELL,
            Vec2::new(self.x.1 as f32, self.z.1 as f32) * CELL,
        )
    }
}

/// The rooms, from where a new arrival wakes to the spaceport.
pub const ROOMS: [Room; 5] = [
    Room {
        name: "Cabine",
        x: (0, 6),
        z: (0, 5),
        ceiling: 3.4,
        roof: Roof::Glass,
        style: Style::Cabin,
    },
    Room {
        name: "Coursive",
        x: (2, 4),
        z: (-15, 0),
        ceiling: 3.4,
        roof: Roof::Solid,
        style: Style::Corridor,
    },
    Room {
        name: "Promenade",
        x: (-12, 16),
        z: (-35, -15),
        ceiling: 14.0,
        roof: Roof::Glass,
        style: Style::Promenade,
    },
    Room {
        name: "Galerie d'embarquement",
        x: (1, 5),
        z: (-55, -35),
        ceiling: 5.0,
        roof: Roof::Solid,
        style: Style::Corridor,
    },
    Room {
        name: "Spatioport",
        x: (-30, 36),
        z: (-105, -55),
        ceiling: 32.0,
        roof: Roof::Glass,
        style: Style::Hangar,
    },
];

/// The spaceport's control tower, standing in its corner by the entrance: cells of hull.
pub const TOWER: ((i32, i32), (i32, i32)) = ((-30, -22), (-63, -55));

/// Where a new arrival appears, and which way they face (radians about the station's up; 0 looks
/// along -z, toward the spaceport): the rules' (`mmo_protocol::rules`), as the server's.
pub const ARRIVAL: Vec3 = Vec3::from_array(mmo_protocol::rules::ARRIVAL);
pub const ARRIVAL_HEADING: f32 = mmo_protocol::rules::ARRIVAL_HEADING;

/// Something standing on the deck.
#[derive(Clone, Copy, Debug)]
pub enum Prop {
    /// A round planter with a tree.
    Planter { at: Vec2, radius: f32 },
    /// A bench, long along x or along z.
    Bench { at: Vec2, along_x: bool },
    /// A kiosk against a wall, its screen toward `facing`.
    Kiosk { min: Vec2, max: Vec2, facing: Vec2 },
    /// A pillar of screens, the station's map.
    Pillar { at: Vec2 },
    /// A cargo container.
    Container {
        min: Vec2,
        max: Vec2,
        height: f32,
        color: [f32; 4],
    },
    /// A statue on its plinth, looking toward `facing`; `scale` 1 is life-size.
    Statue { at: Vec2, scale: f32, facing: Vec2 },
    /// A bed (in the cabin).
    Bed { min: Vec2, max: Vec2 },
    /// A desk with a screen (in the cabin).
    Desk { min: Vec2, max: Vec2 },
}

/// Everything standing on the deck.
pub fn props() -> Vec<Prop> {
    let v = Vec2::new;
    let mut props = vec![
        // The cabin: a bed along the west wall, a desk along the east one.
        Prop::Bed {
            min: v(0.3, 1.0),
            max: v(2.4, 4.4),
        },
        Prop::Desk {
            min: v(10.8, 1.5),
            max: v(11.7, 4.5),
        },
        // The promenade: planters and benches either side of the way through, the map's pillar,
        // kiosks along both walls.
        Prop::Pillar {
            at: v(-12.0, -50.0),
        },
    ];
    for (x, z) in [(-8.0, -40.0), (20.0, -40.0), (-8.0, -60.0), (20.0, -60.0)] {
        props.push(Prop::Planter {
            at: v(x, z),
            radius: 2.6,
        });
        props.push(Prop::Bench {
            at: v(x, z + 4.2),
            along_x: true,
        });
        props.push(Prop::Bench {
            at: v(x, z - 4.2),
            along_x: true,
        });
    }
    for z in [-62.0, -46.0] {
        props.push(Prop::Kiosk {
            min: v(-24.0, z),
            max: v(-20.5, z + 7.0),
            facing: Vec2::X,
        });
        props.push(Prop::Kiosk {
            min: v(28.5, z),
            max: v(32.0, z + 7.0),
            facing: Vec2::NEG_X,
        });
    }
    // Statues in the promenade's corners, looking in.
    for (x, z) in [(-21.5, -33.5), (29.5, -33.5), (-21.5, -66.5), (29.5, -66.5)] {
        props.push(Prop::Statue {
            at: v(x, z),
            scale: 1.0,
            facing: v(4.0 - x, -50.0 - z),
        });
    }
    // Two giants either side of the way into the spaceport.
    for x in [-4.0, 16.0] {
        props.push(Prop::Statue {
            at: v(x, -117.0),
            scale: 3.0,
            facing: v(0.0, -1.0),
        });
    }
    // The spaceport: containers stacked along its walls.
    let colors = [
        [0.75, 0.32, 0.1, 1.0],
        [0.15, 0.35, 0.55, 1.0],
        [0.6, 0.6, 0.62, 1.0],
        [0.2, 0.45, 0.25, 1.0],
    ];
    for i in 0..6 {
        let z = -124.0 - i as f32 * 13.0;
        props.push(Prop::Container {
            min: v(-59.0, z),
            max: v(-56.5, z + 6.0),
            height: 2.6 + (i % 2) as f32 * 2.6,
            color: colors[i % colors.len()],
        });
        props.push(Prop::Container {
            min: v(68.5, z - 3.0),
            max: v(71.0, z + 3.0),
            height: 2.6 + ((i + 1) % 2) as f32 * 2.6,
            color: colors[(i + 2) % colors.len()],
        });
    }
    props
}

/// What a cell of the deck is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    /// The station's hull: a wall where it meets the deck.
    Hull,
    /// Deck, in this room (an index into [`ROOMS`]).
    Floor(u8),
    /// Open space beyond a force field: the spaceport's mouth.
    Field,
}

/// The walkable deck, as a grid, and what stands on it.
#[derive(Resource)]
pub struct Deck {
    min: IVec2,
    size: IVec2,
    cells: Vec<Cell>,
    /// The ground under things one cannot walk through: rectangles on the deck, in metres.
    obstacles: Vec<(Vec2, Vec2)>,
}

impl Deck {
    pub fn layout() -> Self {
        let min = IVec2::new(-34, -110);
        let size = IVec2::new(74, 116);
        let mut deck = Self {
            min,
            size,
            cells: vec![Cell::Hull; (size.x * size.y) as usize],
            obstacles: Vec::new(),
        };
        for (i, room) in ROOMS.iter().enumerate() {
            for z in room.z.0..room.z.1 {
                for x in room.x.0..room.x.1 {
                    deck.set(x, z, Cell::Floor(i as u8));
                }
            }
        }
        let ((x0, x1), (z0, z1)) = TOWER;
        for z in z0..z1 {
            for x in x0..x1 {
                deck.set(x, z, Cell::Hull);
            }
        }
        let port = &ROOMS[4];
        for x in port.x.0..port.x.1 {
            for z in port.z.0 - 2..port.z.0 {
                deck.set(x, z, Cell::Field);
            }
        }
        for prop in props() {
            if let Some(ground) = footprint(&prop) {
                deck.obstacles.push(ground);
            }
        }
        deck
    }

    fn set(&mut self, x: i32, z: i32, cell: Cell) {
        let local = IVec2::new(x, z) - self.min;
        if local.x >= 0 && local.y >= 0 && local.x < self.size.x && local.y < self.size.y {
            self.cells[(local.y * self.size.x + local.x) as usize] = cell;
        }
    }

    /// The cell at grid coordinates `(x, z)`; hull outside the grid.
    pub fn cell(&self, x: i32, z: i32) -> Cell {
        let local = IVec2::new(x, z) - self.min;
        if local.x < 0 || local.y < 0 || local.x >= self.size.x || local.y >= self.size.y {
            return Cell::Hull;
        }
        self.cells[(local.y * self.size.x + local.x) as usize]
    }

    pub fn cell_at(&self, x: f32, z: f32) -> Cell {
        self.cell((x / CELL).floor() as i32, (z / CELL).floor() as i32)
    }

    /// The room at a point of the deck, if it is deck.
    pub fn room_at(&self, x: f32, z: f32) -> Option<&'static Room> {
        match self.cell_at(x, z) {
            Cell::Floor(room) => Some(&ROOMS[room as usize]),
            _ => None,
        }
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

    /// Whether a body of this radius can stand at `(x, z)`: on the deck, clear of what stands on it.
    #[cfg(test)]
    pub fn walkable(&self, x: f32, z: f32, radius: f32) -> bool {
        self.on_deck(x, z, radius) && !self.blocked(Vec2::new(x, z), radius)
    }

    fn blocked(&self, at: Vec2, radius: f32) -> bool {
        self.obstacles.iter().any(|(min, max)| {
            at.x > min.x - radius
                && at.x < max.x + radius
                && at.y > min.y - radius
                && at.y < max.y + radius
        })
    }

    /// The way from one point of the deck to another, cell by cell (breadth first, round what
    /// stands on the deck), as points at the cells' centres. Empty when there is none.
    pub fn path(&self, from: Vec3, to: Vec3) -> Vec<Vec3> {
        let cell_of =
            |p: Vec3| IVec2::new((p.x / CELL).floor() as i32, (p.z / CELL).floor() as i32);
        let center =
            |c: IVec2| Vec3::new((c.x as f32 + 0.5) * CELL, 0.0, (c.y as f32 + 0.5) * CELL);
        let (start, goal) = (cell_of(from), cell_of(to));
        let mut came = HashMap::from([(start, start)]);
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            if at == goal {
                let mut path = vec![at];
                let mut step = at;
                while step != start {
                    step = came[&step];
                    path.push(step);
                }
                path.reverse();
                return path.into_iter().map(center).collect();
            }
            for d in [IVec2::NEG_Y, IVec2::X, IVec2::NEG_X, IVec2::Y] {
                let next = at + d;
                let c = center(next);
                if matches!(self.cell(next.x, next.y), Cell::Floor(_))
                    && (next == goal || !self.blocked(Vec2::new(c.x, c.z), 0.8))
                    && !came.contains_key(&next)
                {
                    came.insert(next, at);
                    queue.push_back(next);
                }
            }
        }
        Vec::new()
    }

    /// The grid's cells, from `min` (included) to `max` (excluded).
    pub fn grid_bounds(&self) -> (IVec2, IVec2) {
        (self.min, self.min + self.size)
    }

    /// Every cell of deck: its grid coordinates and its room.
    pub fn floor_cells(&self) -> impl Iterator<Item = (i32, i32, u8)> + '_ {
        (self.min.y..self.min.y + self.size.y).flat_map(move |z| {
            (self.min.x..self.min.x + self.size.x).filter_map(move |x| match self.cell(x, z) {
                Cell::Floor(room) => Some((x, z, room)),
                _ => None,
            })
        })
    }
}

/// The ground a prop stands on, if it is in the way.
fn footprint(prop: &Prop) -> Option<(Vec2, Vec2)> {
    match *prop {
        Prop::Planter { at, radius } => Some((at - Vec2::splat(radius), at + Vec2::splat(radius))),
        Prop::Bench { at, along_x } => {
            let half = if along_x {
                Vec2::new(1.6, 0.35)
            } else {
                Vec2::new(0.35, 1.6)
            };
            Some((at - half, at + half))
        }
        Prop::Pillar { at } => Some((at - Vec2::splat(1.2), at + Vec2::splat(1.2))),
        Prop::Statue { at, scale, .. } => {
            let half = Vec2::splat(0.95 * scale + 0.25);
            Some((at - half, at + half))
        }
        Prop::Kiosk { min, max, .. }
        | Prop::Container { min, max, .. }
        | Prop::Bed { min, max }
        | Prop::Desk { min, max } => Some((min, max)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pad_can_be_reached_from_the_arrival_point_quickly() {
        let deck = Deck::layout();
        assert!(deck.walkable(ARRIVAL.x, ARRIVAL.z, 0.35));
        for (i, pad) in mmo_protocol::rules::pads().into_iter().enumerate() {
            let spot = Vec3::from_array(mmo_protocol::rules::boarding_spot(pad));
            assert!(deck.walkable(spot.x, spot.z, 0.35), "{spot}");
            let path = deck.path(ARRIVAL, spot);
            assert!(!path.is_empty());
            let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
            // The nearest under two minutes at a walk (a little over 1.4 m/s), every one running.
            let pace = if i == 0 { 1.4 } else { 8.0 };
            assert!(length / pace < 120.0, "{length} m");
            // The way never runs through anything standing on the deck.
            for p in &path[1..path.len() - 1] {
                assert!(deck.walkable(p.x, p.z, 0.3), "{p}");
            }
        }
        // The bots' lanes are open deck too.
        for pad in mmo_protocol::rules::pads() {
            for p in mmo_protocol::rules::walk_to_pad(pad) {
                assert!(deck.walkable(p[0], p[2], 0.35), "{p:?}");
            }
        }
    }

    #[test]
    fn walls_and_things_stop_a_walker() {
        let deck = Deck::layout();
        // Through the cabin's west wall, into the hull.
        assert!(!deck.walkable(-1.0, 6.0, 0.35));
        // Into the force field's open space.
        assert!(!deck.walkable(6.0, -213.0, 0.35));
        // Into a planter, the tower.
        assert!(!deck.walkable(-8.0, -40.0, 0.35));
        assert!(!deck.walkable(-50.0, -118.0, 0.35));
        // But the promenade's middle is open.
        assert!(deck.walkable(6.0, -50.0, 0.35));
    }

    #[test]
    fn rooms_are_where_they_should_be() {
        let deck = Deck::layout();
        assert_eq!(
            deck.room_at(ARRIVAL.x, ARRIVAL.z).unwrap().style,
            Style::Cabin
        );
        assert_eq!(deck.room_at(6.0, -50.0).unwrap().style, Style::Promenade);
        assert_eq!(deck.room_at(0.0, -150.0).unwrap().style, Style::Hangar);
    }
}
