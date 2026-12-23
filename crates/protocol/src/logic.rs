//! Logic voxels: gates one builds with, linked parent to child, that the server works out for
//! everyone. Each logic voxel is on or off; a child looks at its parents:
//!
//! - AND is on when all its parents are (and it has some);
//! - OR, the relay, when any one of them is: it passes a signal on, to many children;
//! - NOT when none is (on by itself, unlinked);
//! - XOR when an odd number of them are;
//! - the pulse beats, a short flash every second, while any parent is on (always, unlinked);
//! - the activator is a switch: E turns it on or off, and so does each signal that comes to it
//!   (a parent's off-to-on);
//! - the pulling and the pushing lasers fire while any parent is on ([`crate::laser`]). They are
//!   the only ones that look somewhere: each has a paint for each of the six ways.
//!
//! The whole circuit moves one step a tick, ten a second, every voxel from what its parents were
//! the tick before: a signal takes a tenth of a second through each gate, and loops just beat.
//! Any other voxel may be a child too: it takes no part, and shows what its parent says
//! (a door or a lamp, in the game).

use std::collections::{BTreeMap, BTreeSet};

/// The kinds, in the order of their paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    And,
    Or,
    Not,
    Xor,
    Pulse,
    Activator,
    Pull,
    Push,
}

pub const KINDS: [Kind; 8] = [
    Kind::And,
    Kind::Or,
    Kind::Not,
    Kind::Xor,
    Kind::Pulse,
    Kind::Activator,
    Kind::Pull,
    Kind::Push,
];

/// The kinds that are the same whichever way they are seen: the first ones, a paint each.
const ROUND: u8 = 6;
/// The paint of the first kind; the others follow. A paint is what voxel edits keep.
pub const FIRST: u8 = 50;
/// The lasers' paints, after the looks of the others: for each, one for each way ([`WAYS`]).
const LASERS: u8 = FIRST + 2 * ROUND;
const LASER_PAINTS: u8 = 2 * WAYS.len() as u8;
/// The last paint of all, a laser's look on.
pub const LAST: u8 = LASERS + 2 * LASER_PAINTS - 1;

/// The ways a laser may look, in the order of its paints.
pub const WAYS: [Cell; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];
/// Up: the way of a laser nobody has placed yet.
const UP: u8 = 3;

/// Ticks a second.
pub const RATE: f64 = 10.0;
/// A pulse's beat, ticks, and how long it is on.
const BEAT: u64 = 10;
const FLASH: u64 = 2;

/// Links one voxel may have at most, both ways, and in one grid.
pub const MAX_LINKS_EACH: usize = 64;
pub const MAX_LINKS: usize = 8_192;
/// How far apart, in voxels, two linked voxels may be.
pub const LINK_REACH: i32 = 256;

pub type Cell = [i32; 3];

impl Kind {
    /// Its place among [`KINDS`].
    pub fn index(self) -> usize {
        KINDS.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn paint(self) -> u8 {
        match self {
            Kind::Pull => LASERS + UP,
            Kind::Push => LASERS + WAYS.len() as u8 + UP,
            _ => FIRST + self.index() as u8,
        }
    }

    /// The kind a paint is, its look on as well.
    pub fn of(paint: u8) -> Option<Kind> {
        match paint {
            FIRST..LASERS => KINDS.get(((paint - FIRST) % ROUND) as usize).copied(),
            LASERS..=LAST if ((paint - LASERS) % LASER_PAINTS) < WAYS.len() as u8 => {
                Some(Kind::Pull)
            }
            LASERS..=LAST => Some(Kind::Push),
            _ => None,
        }
    }

    pub fn is_laser(self) -> bool {
        matches!(self, Kind::Pull | Kind::Push)
    }

    pub fn name(self, french: bool) -> &'static str {
        match (self, french) {
            (Kind::And, false) => "AND gate",
            (Kind::And, true) => "Porte ET",
            (Kind::Or, false) => "OR gate, relay",
            (Kind::Or, true) => "Porte OU, relais",
            (Kind::Not, false) => "NOT gate",
            (Kind::Not, true) => "Porte NON",
            (Kind::Xor, false) => "XOR gate",
            (Kind::Xor, true) => "Porte OU exclusif",
            (Kind::Pulse, false) => "Pulse",
            (Kind::Pulse, true) => "Impulsion",
            (Kind::Activator, false) => "Activator (E)",
            (Kind::Activator, true) => "Activateur (E)",
            (Kind::Pull, false) => "Pulling laser",
            (Kind::Pull, true) => "Laser tracteur",
            (Kind::Push, false) => "Pushing laser",
            (Kind::Push, true) => "Laser répulseur",
        }
    }
}

/// Whether a paint is a look on.
pub fn is_lit(paint: u8) -> bool {
    match paint {
        FIRST..LASERS => paint - FIRST >= ROUND,
        LASERS..=LAST => paint - LASERS >= LASER_PAINTS,
        _ => false,
    }
}

/// The way a laser looks.
pub fn way_of(paint: u8) -> Option<Cell> {
    (LASERS..=LAST)
        .contains(&paint)
        .then(|| WAYS[(paint - LASERS) as usize % WAYS.len()])
}

/// A paint turned to look that way when it is a laser's; as it is otherwise.
pub fn turned(paint: u8, way: Cell) -> u8 {
    match (way_of(paint), WAYS.iter().position(|w| *w == way)) {
        (Some(_), Some(to)) => {
            let i = paint - LASERS;
            LASERS + i - i % WAYS.len() as u8 + to as u8
        }
        _ => paint,
    }
}

/// The paint a voxel of that paint is set, off: its look on taken back to its kind's (a laser
/// still looks the same way).
pub fn unlit(paint: u8) -> u8 {
    match paint {
        _ if !is_lit(paint) => paint,
        FIRST..LASERS => paint - ROUND,
        _ => paint - LASER_PAINTS,
    }
}

/// The paint it is drawn with, on or off.
pub fn look(paint: u8, on: bool) -> u8 {
    let off = unlit(paint);
    match off {
        _ if !on => off,
        FIRST..LASERS => off + ROUND,
        LASERS..=LAST => off + LASER_PAINTS,
        _ => off,
    }
}

/// A grid's logic: its gates, their links, what is on.
#[derive(Clone, Debug, Default)]
pub struct Circuit {
    kinds: BTreeMap<Cell, Kind>,
    /// Parent to children, and back.
    children: BTreeMap<Cell, BTreeSet<Cell>>,
    parents: BTreeMap<Cell, BTreeSet<Cell>>,
    on: BTreeSet<Cell>,
    /// What is to be looked at next tick: the children of what changed.
    pending: BTreeSet<Cell>,
    /// The activators whose parents were on when last looked at.
    armed: BTreeSet<Cell>,
    /// Turned by hand since the last tick: to be told with it.
    pressed: Vec<(Cell, bool)>,
    tick: u64,
}

impl Circuit {
    /// From a grid's voxels, its links and the activators that were on.
    pub fn new(
        voxels: impl IntoIterator<Item = (Cell, u8)>,
        links: impl IntoIterator<Item = (Cell, Cell)>,
        on: impl IntoIterator<Item = Cell>,
    ) -> Self {
        let mut circuit = Circuit::default();
        for (at, paint) in voxels {
            circuit.set(at, paint);
        }
        for (from, to) in links {
            circuit.link(from, to);
        }
        for at in on {
            if circuit.kinds.get(&at) == Some(&Kind::Activator) {
                circuit.on.insert(at);
            }
        }
        circuit.pending.extend(circuit.kinds.keys().copied());
        circuit
    }

    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty() && self.children.is_empty()
    }

    pub fn kind(&self, at: Cell) -> Option<Kind> {
        self.kinds.get(&at).copied()
    }

    pub fn is_on(&self, at: Cell) -> bool {
        self.on.contains(&at)
    }

    /// The lasers firing.
    pub fn firing(&self) -> impl Iterator<Item = Cell> + '_ {
        self.on
            .iter()
            .filter(|at| self.kinds.get(*at).is_some_and(|k| k.is_laser()))
            .copied()
    }

    /// Every voxel on, plain children included.
    pub fn lit(&self) -> Vec<Cell> {
        self.on.iter().copied().collect()
    }

    /// The activators on: what is kept.
    pub fn latched(&self) -> Vec<Cell> {
        self.on
            .iter()
            .filter(|at| self.kinds.get(*at) == Some(&Kind::Activator))
            .copied()
            .collect()
    }

    pub fn links(&self) -> Vec<(Cell, Cell)> {
        self.children
            .iter()
            .flat_map(|(from, to)| to.iter().map(|to| (*from, *to)))
            .collect()
    }

    fn link_count(&self) -> usize {
        self.children.values().map(BTreeSet::len).sum()
    }

    /// A voxel set (air is 0): a gate comes or goes, and its links with it when it is no longer
    /// anything.
    pub fn set(&mut self, at: Cell, paint: u8) {
        match Kind::of(paint) {
            Some(kind) => {
                if self.kinds.insert(at, kind) != Some(kind) {
                    self.on.remove(&at);
                    self.pending.insert(at);
                }
            }
            None => {
                if self.kinds.remove(&at).is_some() {
                    self.on.remove(&at);
                    self.wake_children(at);
                    for child in self.children.remove(&at).unwrap_or_default() {
                        self.unlink_parent(at, child);
                    }
                }
                if paint == 0 {
                    for parent in self.parents.remove(&at).unwrap_or_default() {
                        if let Some(c) = self.children.get_mut(&parent) {
                            c.remove(&at);
                        }
                    }
                    self.on.remove(&at);
                }
            }
        }
    }

    fn unlink_parent(&mut self, parent: Cell, child: Cell) {
        if let Some(p) = self.parents.get_mut(&child) {
            p.remove(&parent);
            if p.is_empty() {
                self.parents.remove(&child);
            }
        }
        self.pending.insert(child);
    }

    /// A link from a gate to another voxel, or taken away if it was there. Whether it is there
    /// now, or `None` when it cannot be (no gate at its start, too far, too many).
    pub fn link(&mut self, from: Cell, to: Cell) -> Option<bool> {
        let far = (0..3).map(|i| (from[i] - to[i]).abs()).max().unwrap_or(0);
        if from == to || !self.kinds.contains_key(&from) || far > LINK_REACH {
            return None;
        }
        if self.children.get(&from).is_some_and(|c| c.contains(&to)) {
            if let Some(c) = self.children.get_mut(&from) {
                c.remove(&to);
                if c.is_empty() {
                    self.children.remove(&from);
                }
            }
            self.unlink_parent(from, to);
            return Some(false);
        }
        let crowded = |map: &BTreeMap<Cell, BTreeSet<Cell>>, at: &Cell| {
            map.get(at).is_some_and(|s| s.len() >= MAX_LINKS_EACH)
        };
        if crowded(&self.children, &from)
            || crowded(&self.parents, &to)
            || self.link_count() >= MAX_LINKS
        {
            return None;
        }
        self.children.entry(from).or_default().insert(to);
        self.parents.entry(to).or_default().insert(from);
        self.pending.insert(to);
        Some(true)
    }

    /// E on an activator: it turns. Whether it was one.
    pub fn press(&mut self, at: Cell) -> bool {
        if self.kinds.get(&at) != Some(&Kind::Activator) {
            return false;
        }
        let on = !self.on.remove(&at);
        if on {
            self.on.insert(at);
        }
        self.pressed.push((at, on));
        self.wake_children(at);
        true
    }

    fn wake_children(&mut self, at: Cell) {
        if let Some(children) = self.children.get(&at) {
            self.pending.extend(children.iter().copied());
        }
    }

    /// Whether a step could change anything.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || !self.pressed.is_empty()
            || self.kinds.values().any(|k| *k == Kind::Pulse)
    }

    /// One tick: what turned on or off, each voxel with its state now. Every voxel looked at
    /// goes by what its parents were the tick before.
    pub fn step(&mut self) -> Vec<(Cell, bool)> {
        self.tick += 1;
        let phase = self.tick % BEAT;
        let beat = phase >= BEAT - FLASH;
        let mut todo: BTreeSet<Cell> = std::mem::take(&mut self.pending);
        if phase == 0 || phase == BEAT - FLASH {
            todo.extend(
                self.kinds
                    .iter()
                    .filter(|(_, k)| **k == Kind::Pulse)
                    .map(|(at, _)| *at),
            );
        }
        let mut changed = Vec::new();
        let pressed = std::mem::take(&mut self.pressed);
        for at in todo {
            let parents = self.parents.get(&at);
            let count = parents.map_or(0, BTreeSet::len);
            let lit = parents.map_or(0, |p| p.iter().filter(|p| self.on.contains(*p)).count());
            let was = self.on.contains(&at);
            let now = match self.kinds.get(&at) {
                Some(Kind::And) => count > 0 && lit == count,
                Some(Kind::Or | Kind::Pull | Kind::Push) => lit > 0,
                Some(Kind::Not) => lit == 0,
                Some(Kind::Xor) => lit % 2 == 1,
                Some(Kind::Pulse) => (count == 0 || lit > 0) && beat,
                Some(Kind::Activator) => {
                    // A signal coming turns it; one going does nothing.
                    let coming = lit > 0 && !self.armed.contains(&at);
                    if lit > 0 {
                        self.armed.insert(at);
                    } else {
                        self.armed.remove(&at);
                    }
                    was ^ coming
                }
                None => lit > 0,
            };
            if now != was {
                changed.push((at, now));
            }
        }
        // All at once, then their children answer at the next tick.
        for &(at, now) in &changed {
            if now {
                self.on.insert(at);
            } else {
                self.on.remove(&at);
            }
            if let Some(children) = self.children.get(&at) {
                self.pending.extend(children.iter().copied());
            }
        }
        // What was turned by hand is told too, last (it may have turned again since).
        for (at, _) in pressed {
            changed.retain(|(c, _)| *c != at);
            changed.push((at, self.on.contains(&at)));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Circuit, ticks: usize) {
        for _ in 0..ticks {
            c.step();
        }
    }

    fn gate(kind: Kind, a: bool, b: bool) -> bool {
        let (x, y, g) = ([0, 0, 0], [1, 0, 0], [2, 0, 0]);
        let mut c = Circuit::new(
            [
                (x, Kind::Activator.paint()),
                (y, Kind::Activator.paint()),
                (g, kind.paint()),
            ],
            [(x, g), (y, g)],
            [],
        );
        if a {
            c.press(x);
        }
        if b {
            c.press(y);
        }
        run(&mut c, 4);
        c.is_on(g)
    }

    #[test]
    fn the_gates_say_what_their_names_say() {
        for (a, b) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(gate(Kind::And, a, b), a && b, "and {a} {b}");
            assert_eq!(gate(Kind::Or, a, b), a || b, "or {a} {b}");
            assert_eq!(gate(Kind::Xor, a, b), a ^ b, "xor {a} {b}");
            assert_eq!(gate(Kind::Not, a, b), !(a || b), "not {a} {b}");
        }
    }

    #[test]
    fn a_signal_goes_down_a_chain_a_step_a_tick() {
        let cells: Vec<Cell> = (0..5).map(|i| [i, 0, 0]).collect();
        let mut voxels = vec![(cells[0], Kind::Activator.paint())];
        voxels.extend(cells[1..].iter().map(|c| (*c, Kind::Or.paint())));
        let links: Vec<_> = cells.windows(2).map(|w| (w[0], w[1])).collect();
        let mut c = Circuit::new(voxels, links, []);
        run(&mut c, 3);
        assert!(!c.busy());
        c.press(cells[0]);
        for (i, at) in cells.iter().enumerate().skip(1) {
            assert!(!c.is_on(*at));
            c.step();
            assert!(c.is_on(*at), "{i}");
        }
        // A plain voxel as a child shows its parent: a door, a lamp.
        let lamp = [9, 0, 0];
        assert_eq!(c.link(cells[4], lamp), Some(true));
        c.step();
        assert!(c.is_on(lamp));
        // Taken off, the gate takes its links with it.
        c.set(cells[4], 0);
        c.step();
        assert!(!c.is_on(lamp));
        assert!(
            c.links()
                .iter()
                .all(|(a, b)| *a != cells[4] && *b != cells[4])
        );
    }

    #[test]
    fn a_pulse_beats_and_an_activator_counts_its_beats() {
        let (pulse, switch) = ([0, 0, 0], [0, 1, 0]);
        let mut c = Circuit::new(
            [
                (pulse, Kind::Pulse.paint()),
                (switch, Kind::Activator.paint()),
            ],
            [(pulse, switch)],
            [],
        );
        let mut flashes = 0;
        let mut turns = 0;
        let mut was = false;
        for _ in 0..(BEAT * 6) {
            for (at, on) in c.step() {
                if at == pulse && on {
                    flashes += 1;
                }
                if at == switch {
                    assert_ne!(on, was);
                    was = on;
                    turns += 1;
                }
            }
        }
        assert_eq!(flashes, 6);
        assert_eq!(turns, 6, "each beat turns the switch once");
        // A NOT fed back to itself just beats, and does not lock up.
        let mut c = Circuit::new(
            [([0, 0, 0], Kind::Not.paint())],
            [([0, 0, 0], [0, 0, 0])],
            [],
        );
        assert!(c.links().is_empty(), "no link to itself");
        let (a, b) = ([0, 0, 0], [1, 0, 0]);
        c.set(b, Kind::Not.paint());
        c.link(a, b);
        c.link(b, a);
        let states: Vec<bool> = (0..8)
            .map(|_| {
                c.step();
                c.is_on(a)
            })
            .collect();
        assert!(
            states.contains(&true) && states.contains(&false),
            "{states:?}"
        );
    }

    #[test]
    fn paints_and_links_have_their_limits() {
        for kind in KINDS {
            assert_eq!(Kind::of(kind.paint()), Some(kind));
            assert_eq!(Kind::of(look(kind.paint(), true)), Some(kind));
            assert_eq!(unlit(look(kind.paint(), true)), kind.paint());
        }
        assert_eq!(Kind::of(FIRST - 1), None);
        assert_eq!(Kind::of(LAST + 1), None);
        // Every paint is a kind's, on or off, and only a laser's look somewhere.
        for paint in FIRST..=LAST {
            let kind = Kind::of(paint).unwrap();
            assert_eq!(look(unlit(paint), is_lit(paint)), paint);
            assert_eq!(way_of(paint).is_some(), kind.is_laser());
            for way in WAYS {
                let there = turned(paint, way);
                assert_eq!(Kind::of(there), Some(kind));
                assert_eq!(is_lit(there), is_lit(paint));
                assert_eq!(way_of(there), kind.is_laser().then_some(way));
            }
        }
        assert_eq!(turned(7, WAYS[0]), 7);
        let mut c = Circuit::new([([0, 0, 0], Kind::Or.paint())], [], []);
        assert_eq!(c.link([5, 5, 5], [0, 0, 0]), None, "from no gate");
        assert_eq!(c.link([0, 0, 0], [LINK_REACH + 1, 0, 0]), None);
        assert_eq!(c.link([0, 0, 0], [1, 0, 0]), Some(true));
        assert_eq!(
            c.link([0, 0, 0], [1, 0, 0]),
            Some(false),
            "a second time unlinks"
        );
        // Activators keep their state, the rest is worked out again.
        c.set([3, 0, 0], Kind::Activator.paint());
        c.press([3, 0, 0]);
        let kept = Circuit::new(
            [([3, 0, 0], Kind::Activator.paint())],
            c.links(),
            c.latched(),
        );
        assert!(kept.is_on([3, 0, 0]));
    }
}
