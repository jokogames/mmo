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
//! - the pulling and the pushing lasers fire while any parent is on ([`crate::laser`]);
//! - the delay is on once a parent has been on for a second without a break;
//! - the beacon calls while any parent is on (always, unlinked);
//! - the sensors say something of where they are ([`crate::drive`]): a hold full, a ship in the
//!   hangar, something near ahead, the way to the asteroid, to the hangar, to a beacon. Linked to
//!   parents, they only look while one is on;
//! - the drives work while any parent is on, on a ship nobody pilots: thrusters, gyroscopes, the
//!   drill, the unloader.
//!
//! The lasers, thrusters, gyroscopes, drills, seekers and rangefinders look somewhere: each has a
//! paint for each of the six ways.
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
    /// On a second after its signal.
    Delay,
    /// Called to by [`Kind::SeekBeacon`].
    Beacon,
    /// The ship's hold is full.
    Full,
    /// The ship is in the hangar.
    Dock,
    /// Empties the hold, in the hangar.
    Unload,
    /// Pushes the ship away from where it looks.
    Thruster,
    /// Turns the ship's nose to where it looks (rolls it, looking ahead or behind).
    Gyro,
    /// Mines the asteroid it looks at.
    Drill,
    /// On while the way to the asteroid goes where it looks.
    SeekRock,
    /// On while the way home, to the hangar, goes where it looks.
    SeekHome,
    /// On while the nearest beacon calling is where it looks.
    SeekBeacon,
    /// On while something is near where it looks.
    Range,
}

pub const KINDS: [Kind; 20] = [
    Kind::And,
    Kind::Or,
    Kind::Not,
    Kind::Xor,
    Kind::Pulse,
    Kind::Activator,
    Kind::Pull,
    Kind::Push,
    Kind::Delay,
    Kind::Beacon,
    Kind::Full,
    Kind::Dock,
    Kind::Unload,
    Kind::Thruster,
    Kind::Gyro,
    Kind::Drill,
    Kind::SeekRock,
    Kind::SeekHome,
    Kind::SeekBeacon,
    Kind::Range,
];

/// The paint of the first kind; the others follow. A paint is what voxel edits keep: kinds are
/// only ever added in new runs at the end.
pub const FIRST: u8 = 50;

/// Kinds that follow each other, their paints together: all of them off, then all of them on;
/// those that look somewhere have a paint for each way ([`WAYS`]).
struct Run {
    paint: u8,
    kind: u8,
    kinds: u8,
    ways: u8,
}

impl Run {
    /// How many paints it has off; as many follow, on.
    const fn off(&self) -> u8 {
        self.kinds * self.ways
    }

    const fn end(&self) -> u8 {
        self.paint + 2 * self.off()
    }
}

const fn run(paint: u8, kind: u8, kinds: u8, ways: u8) -> Run {
    Run {
        paint,
        kind,
        kinds,
        ways,
    }
}

const RUNS: [Run; 4] = [
    run(FIRST, 0, 6, 1),
    run(62, 6, 2, 6),
    run(86, 8, 5, 1),
    run(96, 13, 7, 6),
];

/// The last paint of all.
pub const LAST: u8 = RUNS[3].end() - 1;

fn run_of(paint: u8) -> Option<&'static Run> {
    RUNS.iter().find(|r| (r.paint..r.end()).contains(&paint))
}

/// The ways a block may look, in the order of its paints.
pub const WAYS: [Cell; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];
/// Up: the way of a block nobody has placed yet.
const UP: u8 = 3;

/// Ticks a second.
pub const RATE: f64 = 10.0;
/// A pulse's beat, ticks, and how long it is on.
const BEAT: u64 = 10;
const FLASH: u64 = 2;
/// What a delay waits, ticks.
const DELAY: u64 = 10;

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
        let i = self.index() as u8;
        RUNS.iter()
            .find(|r| (r.kind..r.kind + r.kinds).contains(&i))
            .map_or(FIRST, |r| {
                r.paint + (i - r.kind) * r.ways + if r.ways > 1 { UP } else { 0 }
            })
    }

    /// Its paint, looking that way.
    pub fn facing(self, way: Cell) -> u8 {
        turned(self.paint(), way)
    }

    /// The kind a paint is, its look on as well.
    pub fn of(paint: u8) -> Option<Kind> {
        let r = run_of(paint)?;
        let i = (paint - r.paint) % r.off() / r.ways;
        KINDS.get((r.kind + i) as usize).copied()
    }

    /// Whether it says something of where it is rather than of its parents.
    pub fn is_sensor(self) -> bool {
        matches!(
            self,
            Kind::Full
                | Kind::Dock
                | Kind::SeekRock
                | Kind::SeekHome
                | Kind::SeekBeacon
                | Kind::Range
        )
    }

    /// Whether it makes the ship it is on do something.
    pub fn is_drive(self) -> bool {
        matches!(
            self,
            Kind::Unload | Kind::Thruster | Kind::Gyro | Kind::Drill
        )
    }

    /// Whether light goes out of it while it is on: the lasers, the drill, the thrusters.
    pub fn shines(self) -> bool {
        self.is_laser() || matches!(self, Kind::Drill | Kind::Thruster)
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
            (Kind::Delay, false) => "Delay (1 s)",
            (Kind::Delay, true) => "Minuterie (1 s)",
            (Kind::Beacon, false) => "Beacon",
            (Kind::Beacon, true) => "Balise",
            (Kind::Full, false) => "Sensor: hold full",
            (Kind::Full, true) => "Capteur : soute pleine",
            (Kind::Dock, false) => "Sensor: in the hangar",
            (Kind::Dock, true) => "Capteur : au hangar",
            (Kind::Unload, false) => "Unloader",
            (Kind::Unload, true) => "Déchargeur",
            (Kind::Thruster, false) => "Thruster",
            (Kind::Thruster, true) => "Propulseur",
            (Kind::Gyro, false) => "Gyroscope",
            (Kind::Gyro, true) => "Gyroscope",
            (Kind::Drill, false) => "Mining laser",
            (Kind::Drill, true) => "Laser de minage",
            (Kind::SeekRock, false) => "Sensor: way to the asteroid",
            (Kind::SeekRock, true) => "Capteur : cap astéroïde",
            (Kind::SeekHome, false) => "Sensor: way to the hangar",
            (Kind::SeekHome, true) => "Capteur : cap hangar",
            (Kind::SeekBeacon, false) => "Sensor: way to a beacon",
            (Kind::SeekBeacon, true) => "Capteur : cap balise",
            (Kind::Range, false) => "Sensor: obstacle",
            (Kind::Range, true) => "Capteur : obstacle",
        }
    }
}

/// Whether a paint is a look on.
pub fn is_lit(paint: u8) -> bool {
    run_of(paint).is_some_and(|r| paint - r.paint >= r.off())
}

/// The way a block looks, if it looks somewhere.
pub fn way_of(paint: u8) -> Option<Cell> {
    let r = run_of(paint).filter(|r| r.ways > 1)?;
    Some(WAYS[((paint - r.paint) % r.ways) as usize])
}

/// A paint turned to look that way when it looks somewhere; as it is otherwise.
pub fn turned(paint: u8, way: Cell) -> u8 {
    let to = WAYS.iter().position(|w| *w == way);
    match (run_of(paint).filter(|r| r.ways > 1), to) {
        (Some(r), Some(to)) => paint - (paint - r.paint) % r.ways + to as u8,
        _ => paint,
    }
}

/// The paint a voxel of that paint is set, off: its look on taken back to its kind's (it still
/// looks the same way).
pub fn unlit(paint: u8) -> u8 {
    match run_of(paint) {
        Some(r) if paint - r.paint >= r.off() => paint - r.off(),
        _ => paint,
    }
}

/// The paint it is drawn with, on or off.
pub fn look(paint: u8, on: bool) -> u8 {
    let off = unlit(paint);
    match run_of(off) {
        Some(r) if on => off + r.off(),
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
    /// The sensors that see what they look for, whether or not they are asked to look.
    sensed: BTreeSet<Cell>,
    /// Since when (tick) the signal of each delay has come.
    since: BTreeMap<Cell, u64>,
    /// Turned by hand since the last tick: to be told with it.
    pressed: Vec<(Cell, bool)>,
    tick: u64,
    /// Finding its state again: no activator turns.
    settling: bool,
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

    /// Its gates brought to what its activators say, none of these turning: for a circuit built
    /// or read again, whose signals are not to be taken for new ones.
    pub fn settle(&mut self) {
        self.settling = true;
        for _ in 0..64 {
            if self.pending.is_empty() {
                break;
            }
            self.step();
        }
        self.settling = false;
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

    /// The gates on that are of such a kind.
    pub fn working(&self, of: impl Fn(Kind) -> bool) -> impl Iterator<Item = (Cell, Kind)> {
        self.on.iter().filter_map(move |at| {
            let kind = *self.kinds.get(at)?;
            of(kind).then_some((*at, kind))
        })
    }

    /// Whether it has a gate of such a kind.
    pub fn has(&self, of: impl Fn(Kind) -> bool) -> bool {
        self.kinds.values().any(|k| of(*k))
    }

    /// The sensors asked to look: unlinked, or with a parent on.
    pub fn sensors(&self) -> impl Iterator<Item = (Cell, Kind)> + '_ {
        self.kinds
            .iter()
            .filter(|(at, k)| k.is_sensor() && self.asked(**at))
            .map(|(at, k)| (*at, *k))
    }

    fn asked(&self, at: Cell) -> bool {
        self.parents
            .get(&at)
            .is_none_or(|p| p.iter().any(|p| self.on.contains(p)))
    }

    /// What a sensor sees now.
    pub fn sense(&mut self, at: Cell, sees: bool) {
        let changed = if sees {
            self.sensed.insert(at)
        } else {
            self.sensed.remove(&at)
        };
        if changed {
            self.pending.insert(at);
        }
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
                    self.sensed.remove(&at);
                    self.since.remove(&at);
                    self.wake_children(at);
                    self.pending.insert(at);
                }
            }
            None => {
                if self.kinds.remove(&at).is_some() {
                    self.on.remove(&at);
                    self.sensed.remove(&at);
                    self.since.remove(&at);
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
        // The delays still counting: looked at again.
        let mut counting = Vec::new();
        for at in todo {
            let parents = self.parents.get(&at);
            let count = parents.map_or(0, BTreeSet::len);
            let lit = parents.map_or(0, |p| p.iter().filter(|p| self.on.contains(*p)).count());
            let was = self.on.contains(&at);
            let now = match self.kinds.get(&at) {
                Some(Kind::And) => count > 0 && lit == count,
                Some(
                    Kind::Or
                    | Kind::Pull
                    | Kind::Push
                    | Kind::Thruster
                    | Kind::Gyro
                    | Kind::Drill
                    | Kind::Unload,
                ) => lit > 0,
                Some(Kind::Beacon) => count == 0 || lit > 0,
                Some(
                    Kind::Full
                    | Kind::Dock
                    | Kind::SeekRock
                    | Kind::SeekHome
                    | Kind::SeekBeacon
                    | Kind::Range,
                ) => (count == 0 || lit > 0) && self.sensed.contains(&at),
                Some(Kind::Delay) if lit > 0 => {
                    let since = *self.since.entry(at).or_insert(self.tick);
                    let done = self.tick - since >= DELAY;
                    if !done {
                        counting.push(at);
                    }
                    done
                }
                Some(Kind::Delay) => {
                    self.since.remove(&at);
                    false
                }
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
                    was ^ (coming && !self.settling)
                }
                None => lit > 0,
            };
            if now != was {
                changed.push((at, now));
            }
        }
        self.pending.extend(counting);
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
    fn a_delay_waits_and_a_sensor_looks_when_asked() {
        let (switch, delay, sensor) = ([0, 0, 0], [1, 0, 0], [2, 0, 0]);
        let mut c = Circuit::new(
            [
                (switch, Kind::Activator.paint()),
                (delay, Kind::Delay.paint()),
                (sensor, Kind::Full.paint()),
            ],
            [(switch, delay), (switch, sensor)],
            [],
        );
        c.sense(sensor, true);
        run(&mut c, 3);
        assert!(!c.is_on(sensor) && c.sensors().count() == 0, "not asked");
        c.press(switch);
        run(&mut c, 1);
        assert!(c.is_on(sensor) && c.sensors().count() == 1);
        run(&mut c, DELAY as usize - 1);
        assert!(!c.is_on(delay));
        run(&mut c, 1);
        assert!(c.is_on(delay) && !c.busy());
        c.sense(sensor, false);
        c.press(switch);
        run(&mut c, 1);
        assert!(!c.is_on(delay) && !c.is_on(sensor));
    }

    #[test]
    fn paints_and_links_have_their_limits() {
        // Those already kept in saves stay what they were.
        assert_eq!(Kind::Activator.paint(), 55);
        assert_eq!(Kind::Pull.paint(), 65);
        assert_eq!(Kind::Push.paint(), 71);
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
            let looks = way_of(kind.paint()).is_some();
            assert_eq!(way_of(paint).is_some(), looks);
            for way in WAYS {
                let there = turned(paint, way);
                assert_eq!(Kind::of(there), Some(kind));
                assert_eq!(is_lit(there), is_lit(paint));
                assert_eq!(way_of(there), looks.then_some(way));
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
