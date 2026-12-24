//! The galaxy's state: its clock, the players who have come aboard (where each stands on
//! Everlasting Encounter and which quests they have done), the station's changed voxels, and the
//! ships built.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use mmo_protocol::caves::{self, Ore};
use mmo_protocol::logic::{self, Circuit};
use mmo_protocol::nav::{self, Anchor, Frame, Nav, Warp, Way};
use mmo_protocol::procgen::galaxy_info;
use mmo_protocol::rules::{self, distance};
use mmo_protocol::shipyard::{self, Design};
use mmo_protocol::sights::SIGHTS;
use mmo_protocol::sol::sol;
use mmo_protocol::{
    GalaxyInfo, MAX_BASE_REACH, MAX_SHIP_REACH, Place, SPECIAL, ServerMessage, Ship, ShipPlace,
    TESTING, VoxelEdit, Welcome,
};
use mmo_protocol::{city, deck, laser};
use serde::{Deserialize, Serialize};

mod platform;
mod tractor;

/// The save file's format. A file of another format is set aside, not read: the galaxy starts
/// over (v0.4.0 left the probe behind for people aboard Everlasting Encounter).
const FORMAT: u32 = 4;

/// The longest quest id kept, and the most quests one player can have done.
const MAX_QUEST_ID: usize = 64;
const MAX_QUESTS: usize = 256;

/// The place everyone has in their bookmarks at first: the planet found around Proxima Centauri.
const FIRST_BOOKMARK: &str = "Proxima b";

/// How far from the station's origin a voxel may be changed (in its voxels: 2 km), how many
/// paints there are at most, and how many changed voxels are kept.
const MAX_EDIT_REACH: i32 = 8_000;
const MAX_PAINT: u8 = logic::LAST;
const MAX_EDITS: usize = 1_000_000;

/// Ships in the galaxy at most, ships a player may have started, and voxels a ship may have.
const MAX_SHIPS: usize = 1_000;
const MAX_SHIPS_EACH: usize = 16;
const MAX_SHIP_VOXELS: usize = 1_000_000;
/// Bases one may have, and how far from where they stand they may start one, metres.
const MAX_BASES_EACH: usize = 10;
const FOUND_REACH: f32 = 700.0;

/// How near their ship one has it drawn otherwise, metres.
const REDRAW_REACH: f32 = 40.0;

/// A design drawn at random for a ship.
fn any_design(id: u64) -> Design {
    Design::random(id.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ now().to_bits())
}

/// A ship as it is kept.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct ShipRecord {
    name: String,
    owner: String,
    place: ShipPlace,
    /// Its voxels but its core, by where they are.
    voxels: BTreeMap<[i32; 3], u8>,
    /// The ship its owner was given: its voxels are its design's (the first shuttle's without).
    starter: bool,
    design: Option<Design>,
    /// Given, and not flown yet: its owner may have it drawn otherwise.
    fresh: bool,
    /// Ore in its hold.
    hold: f32,
    /// Built on the ground of a world: no core, and nobody flies it.
    base: bool,
}

impl ShipRecord {
    /// How far round its place it stands, metres.
    fn room(&self) -> f32 {
        if self.starter {
            return 9.0;
        }
        let reach = self
            .voxels
            .keys()
            .map(|at| at[0].abs().max(at[2].abs()))
            .max()
            .unwrap_or(0);
        reach as f32 * 0.25 + 3.0
    }
}

/// A connection aboard: who, where they were last seen and when, and whether it is a bot.
struct Presence {
    name: String,
    place: Option<Place>,
    /// Where the next move is measured from, and when (seconds of the universe clock); the frame
    /// it is in: the station's, or that of the ground their ship landed on.
    from: [f32; 3],
    frame: Frame,
    since: f64,
    /// Extra room for the next move: just stepped off a ship.
    leeway: f32,
    bot: bool,
}

/// Where a ship's pilot last put it, and when: the next move is measured from there.
struct Flight {
    from: [f32; 3],
    since: f64,
    /// When its laser last took ore.
    mined: Option<f64>,
    /// Its boost, as the server counts it, and how fast it went last.
    boost: rules::Boost,
    speed: f32,
    /// Until when it is in ultra-boost: no move is taken before.
    arrives: f64,
    /// Its last ultra-boost, to stop it on the way.
    warp: Option<Warp>,
}

impl Flight {
    fn from(place: &ShipPlace, now: f64) -> Self {
        Flight {
            from: place.position,
            since: now,
            mined: None,
            boost: rules::Boost::default(),
            speed: 0.0,
            arrives: now,
            warp: None,
        }
    }
}

/// What a change to a ship's voxel did.
#[derive(Debug, PartialEq, Eq)]
pub enum ShipEdit {
    Refused,
    Taken,
    /// Its core taken off, the last of it: the ship is gone.
    Removed,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PlayerRecord {
    pub player_id: u64,
    /// Where they last stood; none until they first move.
    pub place: Option<Place>,
    #[serde(default)]
    pub quests_done: Vec<String>,
    /// The ore they have brought back, all told.
    #[serde(default)]
    pub ore: u64,
    /// The ship they were given.
    #[serde(default)]
    pub starter: Option<u64>,
    /// A bot, playing by itself.
    #[serde(default)]
    pub bot: bool,
    /// The ship whose controls they hold, or held when they went: they find them again on their
    /// return.
    #[serde(default)]
    pub helm: Option<u64>,
    /// The places they keep, by their beacons; none until they first come.
    #[serde(default)]
    pub bookmarks: Option<Vec<u32>>,
}

/// What is written to disk. The solar system is not: it is the same for everyone.
#[derive(Serialize, Deserialize, Debug)]
struct Saved {
    #[serde(default)]
    format: u32,
    id: String,
    seed: u64,
    /// When the universe clock read zero, in seconds since 1970.
    epoch: f64,
    players: BTreeMap<String, PlayerRecord>,
    /// The plan of the station's deck the places and the changed voxels are of.
    #[serde(default)]
    plan: u32,
    /// The station's changed voxels.
    #[serde(default)]
    station_edits: Vec<VoxelEdit>,
    /// The plan Special's platform was built from: only what was changed of it is kept.
    #[serde(default)]
    platform: u32,
    #[serde(default)]
    ships: BTreeMap<u64, SavedShip>,
    #[serde(default)]
    next_ship: u64,
    /// The station's logic: its links, and the activators on.
    #[serde(default)]
    station_links: Vec<([i32; 3], [i32; 3])>,
    #[serde(default)]
    station_latched: Vec<[i32; 3]>,
    /// The ore taken out of the caves: each cave by its frame, and its cells.
    #[serde(default)]
    gathered: Vec<(Frame, Vec<[i32; 3]>)>,
}

fn yes() -> bool {
    true
}

/// A ship on disk: its voxels as a list (JSON keys are strings only).
#[derive(Serialize, Deserialize, Debug)]
struct SavedShip {
    name: String,
    owner: String,
    place: ShipPlace,
    #[serde(with = "mmo_protocol::packed")]
    voxels: Vec<([i32; 3], u8)>,
    #[serde(default)]
    starter: bool,
    #[serde(default)]
    design: Option<Design>,
    /// (Those given before ships were drawn may be drawn once too.)
    #[serde(default = "yes")]
    fresh: bool,
    #[serde(default)]
    hold: u32,
    #[serde(default)]
    base: bool,
    #[serde(default)]
    links: Vec<([i32; 3], [i32; 3])>,
    #[serde(default)]
    latched: Vec<[i32; 3]>,
}

pub struct Galaxy {
    pub info: GalaxyInfo,
    path: PathBuf,
    epoch: f64,
    players: BTreeMap<String, PlayerRecord>,
    /// The station's changed voxels: what each is now, by where it is.
    station_edits: BTreeMap<[i32; 3], u8>,
    /// Who is aboard now, by connection.
    present: BTreeMap<u64, Presence>,
    next_presence: u64,
    ships: BTreeMap<u64, ShipRecord>,
    next_ship: u64,
    /// Who is at each ship's controls: not kept, everyone leaves them on going.
    pilots: HashMap<u64, String>,
    /// The ships being flown: where each was last put.
    flights: HashMap<u64, Flight>,
    /// The starter ships out on their pads (their owners are aboard): the pad of each. The others
    /// are stowed: nobody sees them.
    homes: HashMap<u64, [f32; 3]>,
    /// The cosmos as navigation knows it: where every beacon is, at any time.
    nav: Nav,
    /// The logic of each grid that has some: the station's (none) and the ships' and bases'.
    circuits: BTreeMap<Option<u64>, Circuit>,
    /// The ore taken out of the caves, by cave.
    gathered: HashMap<Frame, BTreeSet<[i32; 3]>>,
    /// How fast lasers move the ships nobody flies ([`tractor`]).
    drifts: BTreeMap<u64, laser::V3>,
    /// How fast gyroscopes turn them, about their own axes.
    spins: BTreeMap<u64, laser::V3>,
    /// The shapes of the ships lasers met, until they are built on again.
    hulls: HashMap<u64, tractor::Hull>,
    dirty: bool,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

impl Galaxy {
    pub fn load_or_create(data: &Path, id: &str, seed: u64) -> Result<Self> {
        std::fs::create_dir_all(data).with_context(|| format!("creating {}", data.display()))?;
        let path = data.join(format!("{id}.json"));
        if path.exists() {
            let text = std::fs::read_to_string(&path)?;
            match serde_json::from_str::<Saved>(&text) {
                Ok(mut saved) if saved.format == FORMAT => {
                    let replanned = saved.plan != deck::PLAN;
                    if replanned {
                        // The station was rebuilt: where people stood and what they changed of it
                        // would be in its new walls. The file as it was is kept aside.
                        let aside = path.with_extension(format!("plan-{}.json", saved.plan));
                        std::fs::copy(&path, &aside)?;
                        println!(
                            "the station was rebuilt: everyone starts again at the hangar's entrance, \
                             {} changed voxel(s) set aside in {}",
                            saved.station_edits.len(),
                            aside.display()
                        );
                        saved.station_edits.clear();
                        for record in saved.players.values_mut() {
                            record.place = None;
                        }
                    }
                    let renamed = rename_bots(&mut saved);
                    if replanned {
                        saved.station_links.clear();
                        saved.station_latched.clear();
                    }
                    let built = saved.platform;
                    for ship in saved.ships.values_mut() {
                        if ship.base && ship.place.frame == Frame::platform() {
                            let (voxels, links) =
                                mmo_protocol::platform::changed(&ship.voxels, &ship.links);
                            ship.voxels = voxels.into_iter().collect();
                            ship.links = links;
                        }
                    }
                    let mut circuits = BTreeMap::new();
                    circuits.insert(
                        None,
                        Circuit::new(
                            saved.station_edits.iter().map(|e| (e.at, e.voxel)),
                            saved.station_links.iter().copied(),
                            saved.station_latched.iter().copied(),
                        ),
                    );
                    for (&id, ship) in &saved.ships {
                        circuits.insert(
                            Some(id),
                            Circuit::new(
                                ship.voxels.iter().copied(),
                                ship.links.iter().copied(),
                                ship.latched.iter().copied(),
                            ),
                        );
                    }
                    circuits.retain(|_, c| !c.is_empty());
                    for (id, ship) in &saved.ships {
                        if ship.place.frame == Frame::platform()
                            && let Some(circuit) = circuits.get_mut(&Some(*id))
                        {
                            circuit.settle();
                        }
                    }
                    let mut galaxy = Self {
                        info: galaxy_info(&saved.id, saved.seed),
                        path,
                        epoch: saved.epoch,
                        players: saved.players,
                        station_edits: saved
                            .station_edits
                            .into_iter()
                            .map(|e| (e.at, e.voxel))
                            .collect(),
                        present: BTreeMap::new(),
                        next_presence: 1,
                        ships: saved
                            .ships
                            .into_iter()
                            .map(|(id, ship)| {
                                let voxels = if ship.starter {
                                    shipyard::given(ship.design)
                                } else {
                                    ship.voxels
                                };
                                let record = ShipRecord {
                                    name: ship.name,
                                    owner: ship.owner,
                                    place: ship.place,
                                    voxels: voxels.into_iter().collect(),
                                    starter: ship.starter,
                                    design: ship.design,
                                    fresh: ship.starter && ship.fresh,
                                    hold: ship.hold as f32,
                                    base: ship.base,
                                };
                                (id, record)
                            })
                            .collect(),
                        next_ship: saved.next_ship,
                        pilots: HashMap::new(),
                        flights: HashMap::new(),
                        homes: HashMap::new(),
                        nav: Nav::new(),
                        circuits,
                        gathered: saved
                            .gathered
                            .into_iter()
                            .map(|(cave, cells)| (cave, cells.into_iter().collect()))
                            .collect(),
                        drifts: BTreeMap::new(),
                        spins: BTreeMap::new(),
                        hulls: HashMap::new(),
                        dirty: replanned || renamed,
                    };
                    galaxy.ready_platform(built);
                    return Ok(galaxy);
                }
                _ => {
                    let aside = path.with_extension(format!("old-{}.json", now() as u64));
                    std::fs::rename(&path, &aside)?;
                    println!(
                        "{} is from an older version: set aside as {}, the galaxy starts over",
                        path.display(),
                        aside.display()
                    );
                }
            }
        }
        let mut galaxy = Self {
            info: galaxy_info(id, seed),
            path,
            epoch: now(),
            players: BTreeMap::new(),
            station_edits: BTreeMap::new(),
            present: BTreeMap::new(),
            next_presence: 1,
            ships: BTreeMap::new(),
            next_ship: 1,
            pilots: HashMap::new(),
            flights: HashMap::new(),
            homes: HashMap::new(),
            nav: Nav::new(),
            circuits: BTreeMap::new(),
            gathered: HashMap::new(),
            drifts: BTreeMap::new(),
            spins: BTreeMap::new(),
            hulls: HashMap::new(),
            dirty: true,
        };
        galaxy.ready_platform(mmo_protocol::platform::PLAN);
        Ok(galaxy)
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    /// The universe clock: seconds since the galaxy was created.
    pub fn time(&self) -> f64 {
        now() - self.epoch
    }

    /// Whether that name is someone else's: a bot's for a player, a player's for a bot.
    pub fn name_taken(&self, name: &str, bot: bool) -> bool {
        self.players.get(name).is_some_and(|r| r.bot != bot)
    }

    /// A player connects: a known one finds where they were, on foot or at the controls of the ship
    /// they flew, a new one is registered and will start at the station's arrival point. Their
    /// ship comes out onto a free pad, or where they left it: it is given too, when it was stowed
    /// (to tell everyone of it), and the small ships put back in place for Special's coming.
    pub fn arrive(&mut self, name: &str, bot: bool) -> (Welcome, Option<Ship>, Vec<ServerMessage>) {
        if !self.players.contains_key(name) {
            let record = PlayerRecord {
                player_id: self.players.len() as u64 + 1,
                place: None,
                quests_done: Vec::new(),
                ore: 0,
                starter: None,
                bot,
                helm: None,
                bookmarks: None,
            };
            self.players.insert(name.to_string(), record);
            self.dirty = true;
        }
        let starter = self.starter_of(name);
        if name == TESTING && !self.present.values().any(|p| p.name == name) {
            // Deep in the station again, their ship on a pad.
            if let Some(record) = self.players.get_mut(name) {
                record.place = Some(deep_in_the_station());
                record.helm = None;
            }
            if let Some(id) = starter {
                self.homes.remove(&id);
            }
        }
        let mut toys = Vec::new();
        if name == SPECIAL && !self.present.values().any(|p| p.name == name) {
            toys = self.special_comes(starter);
        }
        if bot
            && let Some(record) = self.players.get_mut(name)
            && record.place.is_some_and(|p| p.frame != Frame::Station)
        {
            // Cut off on an expedition: it starts again from the station, its ship on a pad.
            record.place = None;
            if let Some(id) = starter {
                self.homes.remove(&id);
            }
        }
        let helm = self.resume(name);
        // On the ground of a world, they are beside their ship, or nowhere.
        let ship = starter
            .and_then(|id| self.ships.get(&id))
            .map(|s| s.place.frame);
        if let Some(record) = self.players.get_mut(name) {
            record.place = record.place.filter(|p| match p.frame {
                // Never inside a wall.
                Frame::Station => {
                    let [x, _, z] = p.position;
                    let deck = deck::deck();
                    // (Or in the giant station round the deck.)
                    deck.on_deck(x, z, 0.2) || !deck.on_grid(x, z)
                }
                frame => frame.has_deck() || ship == Some(frame),
            });
            let first = || self.nav.beacons.iter().position(|b| b.en == FIRST_BOOKMARK);
            if record.bookmarks.is_none() {
                record.bookmarks = Some(first().map(|id| id as u32).into_iter().collect());
                self.dirty = true;
            }
        }
        let landed = self.players[name]
            .place
            .is_some_and(|p| p.frame != Frame::Station);
        let out = starter.and_then(|id| self.unstow(id, landed || helm == Some(id)));
        let record = &self.players[name];
        let welcome = Welcome {
            player_id: record.player_id,
            galaxy: self.info.clone(),
            system: sol(),
            universe_time: self.time(),
            place: record.place,
            quests_done: record.quests_done.clone(),
            players: self.players.len() as u64,
            station_edits: self.edits(),
            ships: self
                .ships
                .keys()
                .filter(|id| self.seen(**id))
                .filter_map(|&id| self.ship(id))
                .collect(),
            ore: record.ore,
            bookmarks: record.bookmarks.clone().unwrap_or_default(),
            station_links: self
                .circuits
                .get(&None)
                .map(Circuit::links)
                .unwrap_or_default(),
            station_lit: self
                .circuits
                .get(&None)
                .map(Circuit::lit)
                .unwrap_or_default(),
            gathered: self
                .gathered
                .iter()
                .map(|(cave, cells)| (*cave, cells.iter().copied().collect()))
                .collect(),
        };
        (welcome, out, toys)
    }

    /// The starter ship of a player, given now if they have none yet.
    fn starter_of(&mut self, name: &str) -> Option<u64> {
        let theirs = self.players.get(name)?.starter;
        if let Some(id) = theirs
            && let Some(ship) = self.ships.get(&id)
        {
            // One of the first shuttles, all alike: drawn at last.
            if ship.design.is_none() && !self.pilots.contains_key(&id) {
                self.draw(id, any_design(id));
            }
            return Some(id);
        }
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        let pad = rules::pads()[0];
        self.ships.insert(
            id,
            ShipRecord {
                name: format!("Navette de {name}"),
                owner: name.to_string(),
                place: ShipPlace {
                    position: pad,
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    frame: mmo_protocol::nav::Frame::Station,
                },
                voxels: BTreeMap::new(),
                starter: true,
                design: None,
                fresh: true,
                hold: 0.0,
                base: false,
            },
        );
        self.draw(id, any_design(id));
        if let Some(record) = self.players.get_mut(name) {
            record.starter = Some(id);
        }
        self.dirty = true;
        Some(id)
    }

    /// A given ship as a design has it, named after its model.
    fn draw(&mut self, id: u64, design: Design) {
        let Some(ship) = self.ships.get_mut(&id) else {
            return;
        };
        ship.design = Some(design);
        ship.voxels = design.voxels().into_iter().collect();
        ship.name = format!("{} de {}", design.model_name(true), ship.owner);
        self.hulls.remove(&id);
        self.dirty = true;
    }

    /// A player's own ship drawn otherwise, asked from beside it before its first flight: its id.
    pub fn redraw(&mut self, presence: u64, name: &str, design: Design) -> Option<u64> {
        let id = self.players.get(name)?.starter?;
        let here = self.present.get(&presence)?;
        let ship = self.ships.get(&id)?;
        let near = here.frame == ship.place.frame
            && distance(here.from, ship.place.position) < REDRAW_REACH;
        if !design.is_sane() || !ship.fresh || !near || self.pilots.contains_key(&id) {
            return None;
        }
        self.draw(id, design);
        Some(id)
    }

    /// A player on foot, lost far from their own ship ([`shipyard::lost`]), has it made anew where
    /// they are: on good ground beside them, on a free pad of the station, or at the platform's
    /// dock. Its id. On a world, they stand in its new frame from then on, where they were.
    pub fn rebuild(&mut self, presence: u64, name: &str, design: Design) -> Option<u64> {
        let id = self.players.get(name)?.starter?;
        let here = self.present.get(&presence)?;
        let (frame, at) = (here.frame, here.from);
        let old = self.ships.get(&id)?.place;
        if !design.is_sane()
            || !shipyard::lost(frame, at, &old)
            || self.pilots.contains_key(&id)
            || self.pilots.values().any(|p| p == name)
        {
            return None;
        }
        let place = match frame {
            Frame::Station => None,
            Frame::Ground { body, .. } => {
                let (_, _, terrain) = self.nav.body(body)?;
                let site = nav::Site::new(terrain, frame);
                let taken: Vec<(Frame, f32)> = self
                    .ships
                    .iter()
                    .filter(|(other, s)| {
                        let there =
                            matches!(s.place.frame, Frame::Ground { body: b, .. } if b == body);
                        **other != id && there && self.seen(**other)
                    })
                    .map(|(_, s)| (s.place.frame, s.room()))
                    .collect();
                let under = site.frame_under(at[0], at[2]);
                let frame = self.nav.landing_beside(under, 4.0, &taken)?;
                Some(ShipPlace {
                    position: [0.0, rules::PAD_HEIGHT, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    frame,
                })
            }
            _ => {
                let dock = mmo_protocol::platform::DOCK;
                let busy = self.ships.iter().any(|(other, s)| {
                    *other != id
                        && !s.base
                        && s.place.frame == frame
                        && self.seen(*other)
                        && distance(s.place.position, dock) < 12.0
                });
                if busy {
                    return None;
                }
                Some(ShipPlace {
                    position: dock,
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    frame,
                })
            }
        };
        self.homes.remove(&id);
        self.flights.remove(&id);
        self.drifts.remove(&id);
        self.spins.remove(&id);
        self.draw(id, design);
        let ship = self.ships.get_mut(&id)?;
        ship.hold = 0.0;
        ship.fresh = true;
        if let Some(place) = place {
            ship.place = place;
        }
        self.unstow(id, place.is_some());
        if let (Frame::Ground { body, .. }, Some(place)) = (frame, place) {
            let (_, _, terrain) = self.nav.body(body)?;
            let (position, turn) = nav::Site::new(terrain, place.frame).point_of(frame, at)?;
            let now = self.time();
            let here = self.present.get_mut(&presence)?;
            here.from = position;
            here.frame = place.frame;
            here.since = now;
            // (It fell or walked on meanwhile.)
            here.leeway = 20.0;
            let heading = here.place.map_or(0.0, |p| p.heading) + turn;
            here.place = Some(Place {
                position,
                heading,
                frame: place.frame,
            });
            let place = here.place;
            self.players.get_mut(name)?.place = place;
        }
        self.dirty = true;
        Some(id)
    }

    /// Whether a ship is to be seen: any but a stowed starter.
    fn seen(&self, id: u64) -> bool {
        self.ships
            .get(&id)
            .is_some_and(|s| !s.starter || self.homes.contains_key(&id))
    }

    /// The controls a player held when they went, theirs again: the ship. Not in the hangar, where
    /// another may wait on the pad by now: they then find themselves beside their ship, on foot.
    fn resume(&mut self, name: &str) -> Option<u64> {
        let record = self.players.get_mut(name)?;
        let id = record.helm?;
        let ship = self.ships.get(&id);
        let docked = ship
            .is_some_and(|s| s.place.frame == Frame::Station && rules::in_hangar(s.place.position));
        let theirs = ship.is_some_and(|s| !s.starter || s.owner == name);
        let free = self.pilots.get(&id).is_none_or(|p| p == name);
        if docked || record.bot || !theirs || !free {
            record.helm = None;
            self.dirty = true;
            return None;
        }
        let place = ship?.place;
        self.pilots.insert(id, name.to_string());
        let now = self.time();
        self.flights
            .entry(id)
            .or_insert_with(|| Flight::from(&place, now));
        Some(id)
    }

    /// A stowed starter out: onto a free pad, nose to the mouth, or where it was left if it is
    /// `flown`: the ship as it is now. None when it was out already.
    fn unstow(&mut self, id: u64, flown: bool) -> Option<Ship> {
        if self.homes.contains_key(&id) {
            return None;
        }
        let taken: Vec<[f32; 3]> = self.homes.values().copied().collect();
        let pads = rules::pads();
        let pad = pads
            .iter()
            .find(|p| !taken.contains(p))
            .copied()
            // Every pad taken: it waits over the first, out of reach for now.
            .unwrap_or([pads[0][0], rules::HANGAR_HEIGHT - 5.0, pads[0][2]]);
        let ship = self.ships.get_mut(&id)?;
        if !flown {
            ship.place = ShipPlace {
                position: pad,
                rotation: [0.0, 0.0, 0.0, 1.0],
                frame: mmo_protocol::nav::Frame::Station,
            };
        }
        self.homes.insert(id, pad);
        self.dirty = true;
        self.ship(id)
    }

    /// A connection comes aboard as `name` (after [`Self::arrive`]): the number that stands for it
    /// while it lasts, and everyone else already there, as the messages that tell of them.
    pub fn come_aboard(&mut self, name: &str, bot: bool) -> (u64, Vec<ServerMessage>) {
        let presence = self.next_presence;
        self.next_presence += 1;
        let others = self
            .present
            .iter()
            .map(|(&presence, p)| ServerMessage::Joined {
                presence,
                name: p.name.clone(),
                place: p.place,
                bot: p.bot,
            })
            .collect();
        let place = self.players.get(name).and_then(|r| r.place);
        self.present.insert(
            presence,
            Presence {
                name: name.to_string(),
                place,
                from: place.map_or(rules::ARRIVAL, |p| p.position),
                frame: place.map_or(Frame::Station, |p| p.frame),
                since: self.time(),
                leeway: 0.0,
                bot,
            },
        );
        (presence, others)
    }

    /// A connection ends: the ships whose pilot changed. Whoever held controls leaves them, to
    /// find them again on their return, unless they are still here on another connection.
    pub fn let_go(&mut self, presence: u64, name: &str) -> Vec<(u64, Option<String>)> {
        let elsewhere = self
            .present
            .iter()
            .any(|(id, p)| *id != presence && p.name == name);
        if elsewhere {
            return Vec::new();
        }
        let helm = self.players.get(name).and_then(|r| r.helm);
        let changed = self.pilot(presence, name, None);
        if let Some(record) = self.players.get_mut(name) {
            record.helm = helm;
        }
        changed
    }

    /// A connection is gone. When it was its owner's last, their starter ship is stowed: its id,
    /// to tell everyone it is gone from sight.
    pub fn leave(&mut self, presence: u64) -> Option<u64> {
        let gone = self.present.remove(&presence)?;
        if self.present.values().any(|p| p.name == gone.name) {
            return None;
        }
        let id = self.players.get(&gone.name)?.starter?;
        if self.pilots.contains_key(&id) {
            return None;
        }
        self.homes.remove(&id).map(|_| id)
    }

    fn edits(&self) -> Vec<VoxelEdit> {
        self.station_edits
            .iter()
            .map(|(&at, &voxel)| VoxelEdit {
                at,
                voxel,
                ship: None,
            })
            .collect()
    }

    /// A voxel of the station changed. Whether it was taken (nonsense and too many are not).
    pub fn edit(&mut self, mut edit: VoxelEdit) -> bool {
        if edit.ship.is_some() {
            return false;
        }
        edit.voxel = logic::unlit(edit.voxel);
        let sane = edit.at.iter().all(|c| c.abs() <= MAX_EDIT_REACH) && edit.voxel <= MAX_PAINT;
        let room =
            self.station_edits.len() < MAX_EDITS || self.station_edits.contains_key(&edit.at);
        if !(sane && room) {
            return false;
        }
        self.station_edits.insert(edit.at, edit.voxel);
        self.circuits
            .entry(None)
            .or_default()
            .set(edit.at, edit.voxel);
        self.dirty = true;
        true
    }

    /// Whether a connection is where a grid is: aboard for the station's, in the ship's or base's
    /// frame (or at its controls) for theirs.
    fn at_grid(&self, presence: u64, ship: Option<u64>) -> bool {
        let Some(here) = self.present.get(&presence) else {
            return false;
        };
        match ship {
            None => here.frame == Frame::Station,
            Some(id) => self.ships.get(&id).is_some_and(|s| {
                !s.starter
                    && (s.place.frame == here.frame
                        || self.pilots.get(&id).is_some_and(|p| *p == here.name))
            }),
        }
    }

    /// A link of a grid's logic made or taken away: whether it is there now, `None` if refused.
    pub fn link(
        &mut self,
        presence: u64,
        ship: Option<u64>,
        from: [i32; 3],
        to: [i32; 3],
    ) -> Option<bool> {
        if !self.at_grid(presence, ship) {
            return None;
        }
        let made = self.circuits.get_mut(&ship)?.link(from, to)?;
        self.dirty = true;
        Some(made)
    }

    /// E on a vein of ore in a cave: what it was, and what the player has brought back now, if
    /// it was ore, not taken yet, and within their reach.
    pub fn gather(
        &mut self,
        presence: u64,
        cave: Frame,
        at: [i32; 3],
    ) -> Option<(Ore, u64, String)> {
        let here = self.present.get(&presence)?;
        let (Frame::Ground { body, .. }, Frame::Ground { body: there, .. }) = (here.frame, cave)
        else {
            return None;
        };
        if body != there || self.gathered.get(&cave).is_some_and(|c| c.contains(&at)) {
            return None;
        }
        let (_, _, terrain) = self.nav.body(body)?;
        let found = caves::cave_of(&terrain, cave)?;
        let Some(caves::Stone::Ore(ore)) = caves::Shape::new(&terrain, found).stone(at) else {
            return None;
        };
        let cell = caves::seen_from(&terrain, here.frame, cave, at)?;
        let eye = [here.from[0], here.from[1] + 1.5, here.from[2]];
        let far = (0..3)
            .map(|k| (cell[k] - eye[k]).powi(2))
            .sum::<f32>()
            .sqrt();
        if far > rules::GATHER_REACH {
            return None;
        }
        let name = here.name.clone();
        self.gathered.entry(cave).or_default().insert(at);
        let record = self.players.get_mut(&name)?;
        record.ore += u64::from(ore.worth());
        let account = record.ore;
        self.dirty = true;
        Some((ore, account, name))
    }

    /// E on an activator: whether it was one.
    pub fn press(&mut self, presence: u64, ship: Option<u64>, at: [i32; 3]) -> bool {
        if !self.at_grid(presence, ship) {
            return false;
        }
        let pressed = self.circuits.get_mut(&ship).is_some_and(|c| c.press(at));
        self.dirty |= pressed;
        pressed
    }

    /// A tick of every grid's logic: what changed, to tell everyone.
    pub fn tick_logic(&mut self) -> Vec<ServerMessage> {
        let mut told = Vec::new();
        let resting = self.resting();
        for (&ship, circuit) in &mut self.circuits {
            if !circuit.busy() || resting.contains(&ship) {
                continue;
            }
            let changed = circuit.step();
            if changed.is_empty() {
                continue;
            }
            if changed
                .iter()
                .any(|(at, _)| circuit.kind(*at) == Some(logic::Kind::Activator))
            {
                self.dirty = true;
            }
            let (on, off): (Vec<_>, Vec<_>) = changed.into_iter().partition(|(_, on)| *on);
            told.push(ServerMessage::Signals {
                ship,
                on: on.into_iter().map(|(at, _)| at).collect(),
                off: off.into_iter().map(|(at, _)| at).collect(),
            });
        }
        told
    }

    /// A ship as it is sent.
    pub fn ship(&self, id: u64) -> Option<Ship> {
        let record = self.ships.get(&id)?;
        let links = self
            .circuits
            .get(&Some(id))
            .map(Circuit::links)
            .unwrap_or_default();
        let platform = self.is_platform(id);
        let (voxels, links) = if platform {
            mmo_protocol::platform::changes(&record.voxels, &links)
        } else if record.starter {
            (Vec::new(), links)
        } else {
            (
                record.voxels.iter().map(|(&at, &v)| (at, v)).collect(),
                links,
            )
        };
        Some(Ship {
            id,
            name: record.name.clone(),
            owner: record.owner.clone(),
            place: record.place,
            voxels,
            pilot: self.pilots.get(&id).cloned(),
            starter: record.starter,
            design: record.design,
            fresh: record.fresh,
            home: self.homes.get(&id).copied(),
            hold: record.hold as u32,
            base: record.base,
            links,
            platform,
            lit: self
                .circuits
                .get(&Some(id))
                .map(Circuit::lit)
                .unwrap_or_default(),
        })
    }

    /// A player starts a ship, its core there. Its id, unless they have too many already or the
    /// place is nonsense.
    pub fn new_ship(&mut self, owner: &str, place: ShipPlace) -> Option<u64> {
        let theirs = self
            .ships
            .values()
            .filter(|s| s.owner == owner && !s.starter && !s.base)
            .count();
        if !place.is_sane()
            || !place.frame.has_deck()
            || theirs >= MAX_SHIPS_EACH
            || self.ships.len() >= MAX_SHIPS
        {
            return None;
        }
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        let number = theirs + 1;
        self.ships.insert(
            id,
            ShipRecord {
                name: format!("Vaisseau {number} de {owner}"),
                owner: owner.to_string(),
                place,
                voxels: BTreeMap::new(),
                starter: false,
                design: None,
                fresh: false,
                hold: 0.0,
                base: false,
            },
        );
        self.dirty = true;
        Some(id)
    }

    /// A player starts a mining drone, whole, turned off, its core there. Its id, unless refused
    /// as any new ship is.
    pub fn new_drone(&mut self, owner: &str, place: ShipPlace) -> Option<u64> {
        let id = self.new_ship(owner, place)?;
        let (voxels, links) = mmo_protocol::drone::miner();
        let circuit = Circuit::new(voxels.iter().copied(), links, []);
        self.circuits.insert(Some(id), circuit);
        let ship = self.ships.get_mut(&id)?;
        ship.name = format!("Drone mineur {id} de {owner}");
        ship.voxels = voxels.into_iter().collect();
        Some(id)
    }

    /// A player sets the first voxel of a base on the ground of the world they stand on, not far
    /// from them. Its id, unless they have too many already or the place is nonsense.
    pub fn found(&mut self, presence: u64, owner: &str, frame: Frame, voxel: u8) -> Option<u64> {
        let here = self.present.get(&presence)?;
        let Frame::Ground { body, .. } = here.frame else {
            return None;
        };
        let (_, _, terrain) = self.nav.body(body)?;
        let Frame::Ground { face, cell, .. } = frame else {
            return None;
        };
        let columns = mmo_protocol::terrain::Terrain::columns(terrain.deepest());
        if face >= 6 || cell.iter().any(|c| *c >= columns) {
            return None;
        }
        let (at, _) = nav::Site::new(terrain, here.frame).seen_from_here(frame)?;
        let theirs = self
            .ships
            .values()
            .filter(|s| s.owner == owner && s.base)
            .count();
        if distance(at, here.from) > FOUND_REACH
            || voxel == 0
            || voxel > MAX_PAINT
            || theirs >= MAX_BASES_EACH
            || self.ships.len() >= MAX_SHIPS
        {
            return None;
        }
        let id = self.next_ship.max(1);
        self.next_ship = id + 1;
        let name = match theirs {
            0 => format!("Base de {owner}"),
            n => format!("Base {} de {owner}", n + 1),
        };
        self.ships.insert(
            id,
            ShipRecord {
                name,
                owner: owner.to_string(),
                place: ShipPlace {
                    position: [0.0, mmo_protocol::BASE_FOOT, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    frame,
                },
                voxels: BTreeMap::from([([0, 0, 0], voxel)]),
                starter: false,
                design: None,
                fresh: false,
                hold: 0.0,
                base: true,
            },
        );
        self.dirty = true;
        Some(id)
    }

    /// A voxel of a ship changed. Its core (at the origin) cannot be changed, but taken off when
    /// nothing else is left and nobody pilots it: the ship is gone then.
    pub fn edit_ship(&mut self, mut edit: VoxelEdit) -> ShipEdit {
        edit.voxel = logic::unlit(edit.voxel);
        let Some(id) = edit.ship else {
            return ShipEdit::Refused;
        };
        let piloted = self.pilots.contains_key(&id);
        let Some(ship) = self.ships.get_mut(&id) else {
            return ShipEdit::Refused;
        };
        if ship.starter {
            return ShipEdit::Refused;
        }
        if edit.at == [0, 0, 0] && !ship.base {
            if edit.voxel == 0 && ship.voxels.is_empty() && !piloted {
                self.ships.remove(&id);
                self.circuits.remove(&Some(id));
                self.dirty = true;
                return ShipEdit::Removed;
            }
            return ShipEdit::Refused;
        }
        let reach = if ship.base {
            MAX_BASE_REACH
        } else {
            MAX_SHIP_REACH
        };
        let sane = edit.at.iter().all(|c| c.abs() <= reach) && edit.voxel <= MAX_PAINT;
        let room = ship.voxels.len() < MAX_SHIP_VOXELS || ship.voxels.contains_key(&edit.at);
        if !(sane && room) {
            return ShipEdit::Refused;
        }
        self.hulls.remove(&id);
        if edit.voxel == 0 {
            ship.voxels.remove(&edit.at);
        } else {
            ship.voxels.insert(edit.at, edit.voxel);
        }
        self.dirty = true;
        if ship.base && ship.voxels.is_empty() {
            self.ships.remove(&id);
            self.circuits.remove(&Some(id));
            return ShipEdit::Removed;
        }
        let circuit = self.circuits.entry(Some(id)).or_default();
        circuit.set(edit.at, edit.voxel);
        if circuit.is_empty() {
            self.circuits.remove(&Some(id));
        }
        ShipEdit::Taken
    }

    /// A player asks for a ship's controls (or to leave whichever they hold, with `None`), on the
    /// connection `presence`. The ships whose pilot changed, and who pilots each now. Its controls
    /// are taken only from near its core (where one last stood), a starter only by its owner, a
    /// ship only when nobody else holds it.
    pub fn pilot(
        &mut self,
        presence: u64,
        name: &str,
        ship: Option<u64>,
    ) -> Vec<(u64, Option<String>)> {
        let mut changed = Vec::new();
        if let Some(id) = ship {
            let free = self.pilots.get(&id).is_none_or(|p| p == name);
            let reachable = self.ships.get(&id).is_some_and(|s| {
                let near = self.present.get(&presence).is_some_and(|p| {
                    (s.place.frame == p.frame
                        && distance(p.from, s.place.position) <= rules::BOARD_REACH)
                        || self.pilots.get(&id).is_some_and(|p| p == name)
                });
                near && !s.base && (!s.starter || s.owner == name) && self.seen(id)
            });
            if !free || !reachable {
                return self
                    .ships
                    .contains_key(&id)
                    .then(|| (id, self.pilots.get(&id).cloned()))
                    .into_iter()
                    .collect();
            }
        }
        let now = self.time();
        // One ship at a time: whatever they held, they leave, standing on it.
        let held: Vec<u64> = self
            .pilots
            .iter()
            .filter(|(id, p)| *p == name && Some(**id) != ship)
            .map(|(id, _)| *id)
            .collect();
        for id in held {
            self.pilots.remove(&id);
            self.flights.remove(&id);
            let at = self.ships.get(&id).map(|s| s.place);
            if let (Some(here), Some(at)) = (self.present.get_mut(&presence), at) {
                here.from = at.position;
                here.frame = at.frame;
                here.since = now;
                here.leeway = MAX_SHIP_REACH as f32 * 0.25 + 4.0;
            }
            changed.push((id, None));
        }
        if let Some(id) = ship {
            if !self.flights.contains_key(&id)
                && let Some(s) = self.ships.get(&id)
            {
                self.flights.insert(id, Flight::from(&s.place, now));
            }
            if self.pilots.insert(id, name.to_string()).is_none() {
                changed.push((id, Some(name.to_string())));
            }
        }
        if let Some(record) = self.players.get_mut(name)
            && record.helm != ship
        {
            record.helm = ship;
            self.dirty = true;
        }
        changed
    }

    /// Whether a player may leave the controls they hold: only by the station or landed (out in
    /// space there is nowhere to step off to).
    pub fn may_leave_controls(&self, name: &str) -> bool {
        self.pilots
            .iter()
            .filter(|(_, p)| *p == name)
            .all(|(id, _)| {
                let flying = self
                    .flights
                    .get(id)
                    .is_some_and(|f| self.time() < f.arrives);
                self.ships.get(id).is_none_or(|s| match s.place.frame {
                    Frame::Station => true,
                    Frame::Ground { .. } => !flying,
                    frame => frame.has_deck() && !flying,
                })
            })
    }

    /// Whether a frame is a portal's, and its ring within the portal's pull from there.
    fn in_portal_pull(&self, frame: Frame, at: [f32; 3]) -> bool {
        let Frame::Beacon(id) = frame else {
            return false;
        };
        self.nav
            .beacon(id)
            .is_some_and(|b| matches!(b.anchor, Anchor::Portal(_)))
            && distance(at, [0.0; 3]) < nav::PORTAL_ZONE
    }

    /// A ship moved: taken only from its pilot, only to a sane place in the frame it is in (a
    /// frame changes only by a warp or a portal), not in ultra-boost, and no faster than a ship
    /// flies: cruising, or boosting while its boost lasts, or drawn on by a portal.
    pub fn ship_moved(&mut self, name: &str, id: u64, place: ShipPlace) -> bool {
        if self.pilots.get(&id).is_none_or(|p| p != name) || !place.is_sane() {
            return false;
        }
        let now = self.time();
        let Some(frame) = self.ships.get(&id).map(|s| s.place.frame) else {
            return false;
        };
        let pulled = self.in_portal_pull(frame, place.position);
        let Some(flight) = self.flights.get_mut(&id) else {
            return false;
        };
        // Landed, a ship leaves the ground only by climbing.
        let landed = matches!(frame, Frame::Ground { .. });
        if place.frame != frame || landed || now < flight.arrives {
            return false;
        }
        let d = distance(flight.from, place.position);
        let dt = ((now - flight.since) as f32).max(1e-3);
        // Counted on a copy: a move refused (a late or bunched message) must not drain the boost
        // again over the same time at the next one.
        let mut boost = flight.boost;
        let allowed = if pulled {
            boost.step(false, dt);
            rules::within_speed(d, dt, nav::PORTAL_SPEED, rules::SHIP_SLACK)
        } else {
            boost.check(d, dt)
        };
        if !allowed {
            return false;
        }
        flight.boost = boost;
        let Some(ship) = self.ships.get_mut(&id) else {
            return false;
        };
        flight.speed = d / dt;
        flight.from = place.position;
        flight.since = now;
        // Out of the hangar, it is as it is.
        if frame != Frame::Station || !rules::in_hangar(place.position) {
            ship.fresh = false;
        }
        ship.place = place;
        self.dirty = true;
        true
    }

    /// Ultra-boost, asked by a ship's pilot: to a beacon of the system it is in, from out of the
    /// spaceport (far enough off the station), flying at speed, not already warping. The warp,
    /// for everyone; the ship is put at its arrival at once, but its moves are taken only once it
    /// is there.
    pub fn warp(&mut self, name: &str, id: u64, to: u32) -> Option<Warp> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let place = self.ships.get(&id)?.place;
        let beacon = self.nav.beacon(to)?.clone();
        let flight = self.flights.get(&id)?;
        let clear = place.frame != Frame::Station
            || distance(place.position, [0.0; 3]) >= rules::WARP_CLEARANCE;
        if now < flight.arrives
            || flight.speed < rules::WARP_SPEED
            || !clear
            || beacon.system != self.nav.system_of(place.frame)
            || beacon.frame(to) == place.frame
            // Nobody goes through a portal's ring in ultra-boost.
            || self
                .nav
                .ring_in_the_way(place.frame, place.position, to, now, 0.0)
        {
            return None;
        }
        let d = self.nav.warp_distance(place.frame, place.position, to, now);
        let warp = Warp {
            from: place.frame,
            from_position: place.position,
            to,
            start: now,
            duration: nav::warp_duration(d),
            way: Way::Boost,
        };
        self.send_off(id, warp)
    }

    /// A ship on its way: it is put at its arrival at once, but its moves are taken only once it
    /// is there.
    fn send_off(&mut self, id: u64, warp: Warp) -> Option<Warp> {
        let arrival = self.nav.arrival_place(&warp, id)?;
        let end = warp.start + warp.duration;
        let flight = self.flights.get_mut(&id)?;
        flight.from = arrival.position;
        flight.since = end;
        flight.arrives = end;
        flight.speed = 0.0;
        flight.warp = Some(warp);
        let ship = self.ships.get_mut(&id)?;
        ship.fresh = false;
        ship.place = arrival;
        self.dirty = true;
        Some(warp)
    }

    /// Down to the ground of a world, asked by a ship's pilot: from its beacon, not already on the
    /// way somewhere: beside the base asked for, else beside the last one started on that world, for
    /// what is built there to be found, else where the ground is good under the ship. The landing,
    /// for everyone.
    pub fn land(
        &mut self,
        name: &str,
        id: u64,
        body: u32,
        base: Option<u64>,
        spot: Option<[f32; 3]>,
    ) -> Option<Warp> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let place = self.ships.get(&id)?.place;
        if now < self.flights.get(&id)?.arrives || place.frame != Frame::Beacon(body) {
            return None;
        }
        let over = self.nav.world(place.frame, place.position, now);
        // What stands there already, ships and bases.
        let ground = self.nav.ground_of(body);
        let there =
            |s: &ShipRecord| matches!(s.place.frame, Frame::Ground { body: b, .. } if b == ground);
        let taken: Vec<(Frame, f32)> = self
            .ships
            .iter()
            .filter(|(other, s)| **other != id && there(s) && self.seen(**other))
            .map(|(_, s)| (s.place.frame, s.room()))
            .collect();
        let asked = base.and_then(|b| self.ships.get(&b)).filter(|s| s.base);
        let beside = asked
            .filter(|s| there(s))
            .or_else(|| {
                // (By the city, for the city.)
                if ground != body {
                    return None;
                }
                // One's own first, then a player's, then a bot's; the last one of them.
                let built = |of: &dyn Fn(&ShipRecord) -> bool| {
                    self.ships
                        .values()
                        .rev()
                        .find(|s| s.base && there(s) && of(s))
                };
                let by_bot = |s: &ShipRecord| self.players.get(&s.owner).is_some_and(|r| r.bot);
                built(&|s| s.owner == name)
                    .or_else(|| built(&|s| !by_bot(s)))
                    .or_else(|| built(&|_| true))
            })
            .and_then(|s| self.nav.landing_beside(s.place.frame, s.room(), &taken));
        let picked = spot.and_then(|s| self.nav.landing_at(ground, s.map(f64::from), &taken));
        let site = match (picked, beside) {
            (Some(site), _) | (None, Some(site)) => site,
            (None, None) => self.nav.landing_site(body, over, now, &taken)?,
        };
        self.send_off(
            id,
            Warp {
                from: place.frame,
                from_position: place.position,
                to: body,
                start: now,
                duration: nav::LANDING_SECONDS,
                way: Way::Land { site },
            },
        )
    }

    /// Up from the ground of a world to its beacon, asked by a ship's pilot.
    pub fn climb(&mut self, name: &str, id: u64) -> Option<Warp> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let place = self.ships.get(&id)?.place;
        let Frame::Ground { body, .. } = place.frame else {
            return None;
        };
        if now < self.flights.get(&id)?.arrives {
            return None;
        }
        self.send_off(
            id,
            Warp {
                from: place.frame,
                from_position: place.position,
                to: body,
                start: now,
                duration: nav::CLIMB_SECONDS,
                way: Way::Climb { site: place.frame },
            },
        )
    }

    /// A place kept in a player's bookmarks, or no longer.
    pub fn bookmark(&mut self, name: &str, beacon: u32, kept: bool) {
        if self.nav.beacon(beacon).is_none() {
            return;
        }
        if let Some(record) = self.players.get_mut(name) {
            let all = record.bookmarks.get_or_insert_default();
            all.retain(|b| *b != beacon);
            if kept {
                all.push(beacon);
            }
            self.dirty = true;
        }
    }

    /// Out of ultra-boost on the way, asked by a ship's pilot: where it is left.
    pub fn stop(&mut self, name: &str, id: u64) -> Option<ShipPlace> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let flight = self.flights.get_mut(&id)?;
        let warp = flight.warp?;
        // Nothing stops in the air of a world.
        if now >= flight.arrives || !self.nav.may_stop(&warp, now) {
            return None;
        }
        flight.warp = None;
        let place = self.nav.stop_place(&warp, now);
        flight.from = place.position;
        flight.since = now;
        flight.arrives = now;
        self.ships.get_mut(&id)?.place = place;
        self.dirty = true;
        Some(place)
    }

    /// Through a portal, asked by a ship's pilot: the ship must be in its ring. Where it comes out,
    /// past the ring of the portal's twin.
    pub fn jump(&mut self, name: &str, id: u64) -> Option<ShipPlace> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let place = self.ships.get(&id)?.place;
        let Frame::Beacon(gate) = place.frame else {
            return None;
        };
        let Anchor::Portal(portal) = self.nav.beacon(gate)?.anchor else {
            return None;
        };
        if now < self.flights.get(&id)?.arrives || !nav::in_portal(place.position) {
            return None;
        }
        let twin = nav::portal_beacon(&self.nav.beacons, nav::PORTALS[portal].twin);
        let out = ShipPlace {
            position: nav::portal_exit(id),
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Beacon(twin),
        };
        let flight = self.flights.get_mut(&id)?;
        flight.from = out.position;
        flight.since = now;
        self.ships.get_mut(&id)?.place = out;
        self.dirty = true;
        Some(out)
    }

    /// Between the stars, asked by a ship's pilot: from open space (clear of the station, not in
    /// the air of a world), at ultra-boost speed, not already on its way, to another system's
    /// star. Where it comes out, for everyone.
    pub fn leap(&mut self, name: &str, id: u64, to: u32) -> Option<ShipPlace> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let place = self.ships.get(&id)?.place;
        let beacon = self.nav.beacon(to)?.clone();
        let flight = self.flights.get(&id)?;
        let clear = match place.frame {
            Frame::Station => distance(place.position, [0.0; 3]) >= rules::WARP_CLEARANCE,
            Frame::Ground { .. } => false,
            _ => true,
        };
        if now < flight.arrives
            || flight.speed < rules::WARP_SPEED
            || !clear
            || beacon.anchor != Anchor::Star
            || beacon.system == self.nav.system_of(place.frame)
        {
            return None;
        }
        let out = ShipPlace {
            position: nav::leap_exit(id),
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Beacon(to),
        };
        let flight = self.flights.get_mut(&id)?;
        flight.from = out.position;
        flight.since = now;
        flight.warp = None;
        self.ships.get_mut(&id)?.place = out;
        self.dirty = true;
        Some(out)
    }

    /// The laser of a ship on the asteroid, said by its pilot: its hold fills with what the laser
    /// took since it was last said (a second at most), if the ship is in range. What its hold has
    /// now, and whether the laser took anything; none when it is not theirs to say.
    pub fn mine(&mut self, name: &str, id: u64) -> Option<(u32, bool)> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let now = self.time();
        let flight = self.flights.get_mut(&id)?;
        let ship = self.ships.get_mut(&id)?;
        let gap = flight
            .mined
            .map_or(rules::MINING_TICK as f64, |t| now - t)
            .clamp(0.0, rules::MINING_GAP as f64) as f32;
        flight.mined = Some(now);
        let full = ship.hold >= rules::HOLD as f32;
        let at = ship.place.position;
        let in_range = match ship.place.frame {
            Frame::Station => rules::within_mining_range(at),
            Frame::Beacon(id) => match self.nav.beacon(id).map(|b| b.anchor) {
                Some(Anchor::Sight(i)) => SIGHTS[i].within_mining_range(at),
                _ => false,
            },
            Frame::Ground { .. } | Frame::Open { .. } => false,
        };
        if full || !in_range {
            return Some((ship.hold as u32, false));
        }
        ship.hold = (ship.hold + gap * rules::MINING_RATE).min(rules::HOLD as f32);
        self.dirty = true;
        Some((ship.hold as u32, true))
    }

    /// The hold of a ship emptied into its pilot's account, in the hangar only: what they have
    /// brought back all told now; none when nothing was unloaded.
    pub fn unload(&mut self, name: &str, id: u64) -> Option<u64> {
        if self.pilots.get(&id).is_none_or(|p| p != name) {
            return None;
        }
        let ship = self.ships.get_mut(&id)?;
        let ore = ship.hold.floor() as u64;
        if ore == 0 || ship.place.frame != Frame::Station || !rules::in_hangar(ship.place.position)
        {
            return None;
        }
        ship.hold = 0.0;
        let record = self.players.get_mut(name)?;
        record.ore += ore;
        self.dirty = true;
        Some(record.ore)
    }

    /// Where a player stands now, on the connection `presence`. Nonsense (not a number, or far off
    /// the station) is ignored, and so is a step farther than one runs. Whether it was taken.
    pub fn moved(&mut self, presence: u64, name: &str, place: Place) -> bool {
        let sane = place
            .position
            .iter()
            .chain(std::iter::once(&place.heading))
            .all(|v| v.is_finite() && v.abs() < rules::STATION_REACH);
        let now = self.time();
        let Some(here) = self.present.get_mut(&presence) else {
            return false;
        };
        let d = distance(here.from, place.position);
        let dt = (now - here.since) as f32;
        let fast = !rules::within_speed(
            d,
            dt,
            rules::MAX_WALK_SPEED,
            rules::WALK_SLACK + here.leeway,
        );
        if !sane || fast || here.name != name || here.frame != place.frame {
            return false;
        }
        let Some(record) = self.players.get_mut(name) else {
            return false;
        };
        record.place = Some(place);
        self.dirty = true;
        here.place = Some(place);
        here.from = place.position;
        here.since = now;
        here.leeway = 0.0;
        true
    }

    /// A lift takes a player to another of its stops: where they step out. From beside a lift,
    /// on foot.
    pub fn lift(&mut self, presence: u64, name: &str, to: city::Stop) -> Option<Place> {
        let now = self.time();
        if self.pilots.values().any(|p| p == name) {
            return None;
        }
        let here = self.present.get_mut(&presence)?;
        if here.frame != Frame::Station || here.name != name {
            return None;
        }
        city::lift_near(here.from)?;
        let place = Place {
            position: to.exit()?,
            heading: std::f32::consts::PI,
            frame: Frame::Station,
        };
        here.place = Some(place);
        here.from = place.position;
        here.since = now;
        // (Down to the ground of a terrace.)
        here.leeway = 14.0;
        self.players.get_mut(name)?.place = Some(place);
        self.dirty = true;
        Some(place)
    }

    pub fn quest_done(&mut self, name: &str, quest: &str) {
        if let Some(record) = self.players.get_mut(name)
            && !quest.is_empty()
            && quest.len() <= MAX_QUEST_ID
            && record.quests_done.len() < MAX_QUESTS
            && !record.quests_done.iter().any(|q| q == quest)
        {
            record.quests_done.push(quest.to_string());
            self.dirty = true;
        }
    }

    pub fn save_if_dirty(&mut self) -> Result<()> {
        if self.dirty { self.save() } else { Ok(()) }
    }

    pub fn save(&mut self) -> Result<()> {
        let saved = Saved {
            format: FORMAT,
            id: self.info.id.clone(),
            seed: self.info.seed,
            epoch: self.epoch,
            plan: deck::PLAN,
            platform: mmo_protocol::platform::PLAN,
            players: self.players.clone(),
            station_edits: self.edits(),
            ships: self
                .ships
                .iter()
                .map(|(&id, ship)| {
                    let links = self
                        .circuits
                        .get(&Some(id))
                        .map(Circuit::links)
                        .unwrap_or_default();
                    let (voxels, links) = if self.is_platform(id) {
                        mmo_protocol::platform::changes(&ship.voxels, &links)
                    } else if ship.starter {
                        (Vec::new(), links)
                    } else {
                        (ship.voxels.iter().map(|(&at, &v)| (at, v)).collect(), links)
                    };
                    let saved = SavedShip {
                        name: ship.name.clone(),
                        owner: ship.owner.clone(),
                        place: ship.place,
                        voxels,
                        starter: ship.starter,
                        design: ship.design,
                        fresh: ship.fresh,
                        hold: ship.hold as u32,
                        base: ship.base,
                        links,
                        latched: self
                            .circuits
                            .get(&Some(id))
                            .map(Circuit::latched)
                            .unwrap_or_default(),
                    };
                    (id, saved)
                })
                .collect(),
            next_ship: self.next_ship,
            station_links: self
                .circuits
                .get(&None)
                .map(Circuit::links)
                .unwrap_or_default(),
            station_latched: self
                .circuits
                .get(&None)
                .map(Circuit::latched)
                .unwrap_or_default(),
            gathered: self
                .gathered
                .iter()
                .map(|(cave, cells)| (*cave, cells.iter().copied().collect()))
                .collect(),
        };
        // Written aside, then moved over the old file: a crash mid-write loses nothing.
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_string_pretty(&saved)?)?;
        std::fs::rename(&temporary, &self.path)?;
        self.dirty = false;
        Ok(())
    }
}

/// Where the player kept for tests starts: in the room whose way to the hangar is the longest.
fn deep_in_the_station() -> Place {
    static DEEP: std::sync::OnceLock<Place> = std::sync::OnceLock::new();
    *DEEP.get_or_init(|| {
        let deck = deck::deck();
        let mut rng = mmo_protocol::procgen::Rng::new(42);
        let out = [rules::ENTRANCE[0], rules::ENTRANCE[2]];
        let far = (0..deck::rooms().len())
            .filter(|room| *room != deck::HANGAR)
            .filter_map(|room| deck.somewhere(room, &mut rng))
            .map(|at| (deck.path(at, out).len(), at))
            .max_by_key(|(steps, _)| *steps)
            .map_or(out, |(_, at)| at);
        Place {
            position: [far[0], 0.0, far[1]],
            heading: 0.0,
            frame: Frame::Station,
        }
    })
}

/// Bots were once called `Bot-<star>`: they keep their records and their ships under the star's
/// name alone, unless a player has it. Whether any was renamed.
fn rename_bots(saved: &mut Saved) -> bool {
    let names: Vec<(String, String)> = saved
        .players
        .iter()
        .filter(|(_, record)| record.bot)
        .filter_map(|(old, _)| Some((old.clone(), old.strip_prefix("Bot-")?.to_string())))
        .filter(|(_, new)| !saved.players.contains_key(new))
        .collect();
    for (old, new) in &names {
        if let Some(record) = saved.players.remove(old) {
            saved.players.insert(new.clone(), record);
        }
        for ship in saved.ships.values_mut().filter(|s| s.owner == *old) {
            ship.owner = new.clone();
            ship.name = ship.name.replace(old, new);
        }
    }
    !names.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mmo-{name}-{}", std::process::id()))
    }

    #[test]
    fn a_player_keeps_where_they_stood_and_their_quests() {
        let dir = temp("galaxy-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 9).unwrap();
        let a = galaxy.arrive("Alpha", false).0;
        let b = galaxy.arrive("Beta", false).0;
        assert_ne!(a.player_id, b.player_id);
        assert!(a.place.is_none());
        assert_eq!(a.system.planets[2].name, "Earth");
        let (pa, _) = galaxy.come_aboard("Alpha", false);
        let place = Place {
            position: [5.0, 0.0, -78.0],
            heading: 1.5,
            frame: Frame::Station,
        };
        assert!(galaxy.moved(pa, "Alpha", place));
        // Farther than one runs in no time.
        assert!(!galaxy.moved(
            pa,
            "Alpha",
            Place {
                position: [5.0, 0.0, -10.0],
                heading: 0.0,
                frame: Frame::Station,
            },
        ));
        assert!(!galaxy.moved(
            pa,
            "Alpha",
            Place {
                position: [f32::NAN, 0.0, 0.0],
                heading: 0.0,
                frame: Frame::Station,
            },
        ));
        galaxy.quest_done("Alpha", "reach-ship");
        galaxy.quest_done("Alpha", "reach-ship");
        galaxy.save().unwrap();

        let mut again = Galaxy::load_or_create(&dir, "test", 9).unwrap();
        let a2 = again.arrive("Alpha", false).0;
        assert_eq!(a2.player_id, a.player_id);
        assert_eq!(a2.place, Some(place));
        assert_eq!(a2.quests_done, vec!["reach-ship".to_string()]);
        assert!(a2.universe_time >= 0.0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn everyone_aboard_is_known_to_who_comes() {
        let dir = temp("presence-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 9).unwrap();
        galaxy.arrive("Alpha", false);
        let (a, others) = galaxy.come_aboard("Alpha", false);
        assert!(others.is_empty());
        let place = Place {
            position: [5.5, 0.0, -78.0],
            heading: 0.5,
            frame: Frame::Station,
        };
        assert!(galaxy.moved(a, "Alpha", place));
        galaxy.arrive("Beta", false);
        let (b, others) = galaxy.come_aboard("Beta", false);
        assert_ne!(a, b);
        assert_eq!(
            others,
            vec![ServerMessage::Joined {
                presence: a,
                name: "Alpha".into(),
                place: Some(place),
                bot: false,
            }]
        );
        galaxy.leave(a);
        galaxy.arrive("Gamma", false);
        let (_, others) = galaxy.come_aboard("Gamma", false);
        assert!(
            matches!(&others[..], [ServerMessage::Joined { presence, place: None, .. }] if *presence == b)
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_old_save_is_set_aside() {
        let dir = temp("old-save-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("test.json"),
            r#"{"format":3,"id":"test","seed":1,"epoch":0,"next_home":4,"probes":{}}"#,
        )
        .unwrap();
        let galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert_eq!(galaxy.player_count(), 0);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn edits_are_kept_and_given_on_arrival() {
        let dir = std::env::temp_dir().join(format!("mmo-edits-{}", std::process::id()));
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert!(galaxy.edit(VoxelEdit {
            at: [1, 2, 3],
            voxel: 7,
            ship: None,
        }));
        assert!(galaxy.edit(VoxelEdit {
            at: [1, 2, 3],
            voxel: 0,
            ship: None,
        }));
        assert!(!galaxy.edit(VoxelEdit {
            at: [1, 2, 9_000_000],
            voxel: 7,
            ship: None,
        }));
        assert!(!galaxy.edit(VoxelEdit {
            at: [0, 0, 0],
            voxel: 200,
            ship: None,
        }));
        galaxy.save().unwrap();
        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let welcome = again.arrive("someone", false).0;
        assert_eq!(
            welcome.station_edits,
            vec![VoxelEdit {
                at: [1, 2, 3],
                voxel: 0,
                ship: None,
            }]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn place(x: f32) -> ShipPlace {
        ShipPlace {
            position: [x, 0.125, -150.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: mmo_protocol::nav::Frame::Station,
        }
    }

    fn ship_edit(ship: u64, at: [i32; 3], voxel: u8) -> VoxelEdit {
        VoxelEdit {
            at,
            voxel,
            ship: Some(ship),
        }
    }

    #[test]
    fn ships_are_built_kept_and_taken_apart() {
        let dir = temp("ships-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let id = galaxy.new_ship("Alpha", place(6.0)).unwrap();
        assert!(galaxy.new_ship("Alpha", place(f32::NAN)).is_none());
        assert_eq!(
            galaxy.edit_ship(ship_edit(id, [0, 0, 1], 7)),
            ShipEdit::Taken
        );
        assert_eq!(
            galaxy.edit_ship(ship_edit(id, [0, 0, 2], 7)),
            ShipEdit::Taken
        );
        assert_eq!(
            galaxy.edit_ship(ship_edit(id, [0, 0, 999], 7)),
            ShipEdit::Refused
        );
        assert_eq!(
            galaxy.edit_ship(ship_edit(99, [0, 0, 1], 7)),
            ShipEdit::Refused
        );
        // The core stays while anything else is left.
        assert_eq!(
            galaxy.edit_ship(ship_edit(id, [0, 0, 0], 0)),
            ShipEdit::Refused
        );
        assert_eq!(
            galaxy.edit_ship(ship_edit(id, [0, 0, 2], 0)),
            ShipEdit::Taken
        );
        // A station edit is not a ship's, nor the other way.
        assert!(!galaxy.edit(ship_edit(id, [0, 0, 3], 7)));
        galaxy.save().unwrap();

        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let welcome = again.arrive("Beta", false).0;
        // Alpha's, and the starter Beta was given.
        assert_eq!(
            welcome
                .ships
                .iter()
                .filter(|s| s.place.frame == Frame::Station)
                .count(),
            2
        );
        let ship = welcome.ships.iter().find(|s| s.id == id).unwrap();
        assert_eq!((ship.id, ship.owner.as_str()), (id, "Alpha"));
        assert_eq!(ship.name, "Vaisseau 1 de Alpha");
        assert_eq!(ship.voxels, vec![([0, 0, 1], 7)]);
        assert_eq!(ship.place, place(6.0));
        // A second ship gets an id of its own, even after a restart.
        let other = again.new_ship("Beta", place(-34.0)).unwrap();
        assert_ne!(other, id);
        // Taken apart: the last voxel, then the core.
        assert_eq!(
            again.edit_ship(ship_edit(id, [0, 0, 1], 0)),
            ShipEdit::Taken
        );
        assert_eq!(
            again.edit_ship(ship_edit(id, [0, 0, 0], 0)),
            ShipEdit::Removed
        );
        assert!(again.ship(id).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    /// Someone aboard, standing at `at`, as a connection of theirs.
    fn standing(galaxy: &mut Galaxy, name: &str, at: [f32; 3]) -> u64 {
        galaxy.arrive(name, false);
        let (presence, _) = galaxy.come_aboard(name, false);
        let here = galaxy.present.get_mut(&presence).unwrap();
        here.from = at;
        presence
    }

    #[test]
    fn one_pilot_at_a_time_and_only_they_move_it() {
        let dir = temp("pilot-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let a = galaxy.new_ship("Alpha", place(6.0)).unwrap();
        let b = galaxy.new_ship("Alpha", place(-34.0)).unwrap();
        let alpha = standing(&mut galaxy, "Alpha", [6.0, 0.0, -147.0]);
        let beta = standing(&mut galaxy, "Beta", [7.0, 0.0, -148.0]);
        assert_eq!(
            galaxy.pilot(alpha, "Alpha", Some(a)),
            vec![(a, Some("Alpha".to_string()))]
        );
        // Taken: Beta is told who has it, and gets nothing.
        assert_eq!(
            galaxy.pilot(beta, "Beta", Some(a)),
            vec![(a, Some("Alpha".to_string()))]
        );
        assert!(!galaxy.ship_moved("Beta", a, place(10.0)));
        assert!(galaxy.ship_moved("Alpha", a, place(10.0)));
        assert!(!galaxy.ship_moved("Alpha", a, place(1.0e9)));
        // Farther than a ship flies in no time.
        assert!(!galaxy.ship_moved("Alpha", a, place(900.0)));
        assert_eq!(galaxy.ship(a).unwrap().place, place(10.0));
        // Piloted, it cannot be taken apart.
        assert_eq!(
            galaxy.edit_ship(ship_edit(a, [0, 0, 0], 0)),
            ShipEdit::Refused
        );
        // Out of reach of the second ship (40 m off), Alpha still holds the first.
        assert_eq!(galaxy.pilot(alpha, "Alpha", Some(b)), vec![(b, None)]);
        assert_eq!(galaxy.pilot(alpha, "Alpha", None), vec![(a, None)]);
        // Stepped off, Alpha may walk off the ship where it is.
        assert!(galaxy.moved(
            alpha,
            "Alpha",
            Place {
                position: [10.0, 1.0, -150.0],
                heading: 0.0,
                frame: Frame::Station,
            }
        ));
        assert_eq!(
            galaxy.pilot(beta, "Beta", Some(a)),
            vec![(a, Some("Beta".to_string()))]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_starter_waits_on_a_pad_for_its_owner_alone() {
        let dir = temp("starter-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let (welcome, out, _) = galaxy.arrive("Alpha", false);
        let ship = out.expect("Alpha's ship comes out");
        assert!(ship.starter && ship.voxels.is_empty());
        assert_eq!(ship.home, Some(rules::pads()[0]));
        assert_eq!(
            welcome
                .ships
                .iter()
                .filter(|s| s.owner == "Alpha")
                .collect::<Vec<_>>(),
            vec![&ship]
        );
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        // A second one gets the next pad; their own, not Alpha's.
        let (_, second, _) = galaxy.arrive("Beta", false);
        let second = second.unwrap();
        assert_eq!(second.home, Some(rules::pads()[1]));
        let (beta, _) = galaxy.come_aboard("Beta", false);
        galaxy.present.get_mut(&beta).unwrap().from = rules::boarding_spot(rules::pads()[0]);
        assert_eq!(
            galaxy.pilot(beta, "Beta", Some(ship.id)),
            vec![(ship.id, None)]
        );
        // It cannot be built on.
        assert_eq!(
            galaxy.edit_ship(ship_edit(ship.id, [0, 3, 0], 7)),
            ShipEdit::Refused
        );
        // From the entrance it is out of reach; from its boarding spot it is taken.
        assert_eq!(
            galaxy.pilot(alpha, "Alpha", Some(ship.id)),
            vec![(ship.id, None)]
        );
        galaxy.present.get_mut(&alpha).unwrap().from = rules::boarding_spot(rules::pads()[0]);
        assert_eq!(
            galaxy.pilot(alpha, "Alpha", Some(ship.id)),
            vec![(ship.id, Some("Alpha".to_string()))]
        );
        // Gone, its owner's ship is stowed, and comes out again on their return.
        galaxy.pilot(alpha, "Alpha", None);
        assert_eq!(galaxy.leave(alpha), Some(ship.id));
        assert!(
            galaxy
                .arrive("Gamma", false)
                .0
                .ships
                .iter()
                .all(|s| s.id != ship.id)
        );
        let (back, again, _) = galaxy.arrive("Alpha", false);
        assert_eq!(again.unwrap().id, ship.id);
        assert!(back.ships.iter().any(|s| s.id == ship.id));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_ship_is_drawn_again_until_it_flies() {
        let dir = temp("redraw-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        assert!(ship.fresh && ship.design.is_some());
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        let wanted = Design {
            model: 5,
            livery: 2,
            seed: 7,
        };
        // From far off, no; for nonsense, never.
        galaxy.present.get_mut(&alpha).unwrap().from = [0.0, 0.0, 400.0];
        assert_eq!(galaxy.redraw(alpha, "Alpha", wanted), None);
        let pad = rules::boarding_spot(rules::pads()[0]);
        galaxy.present.get_mut(&alpha).unwrap().from = pad;
        let wrong = Design {
            model: 99,
            ..wanted
        };
        assert_eq!(galaxy.redraw(alpha, "Alpha", wrong), None);
        assert_eq!(galaxy.redraw(alpha, "Alpha", wanted), Some(ship.id));
        let drawn = galaxy.ship(ship.id).unwrap();
        assert_eq!(
            (drawn.design, drawn.name.as_str()),
            (Some(wanted), "Soucoupe de Alpha")
        );
        assert!(drawn.voxels.is_empty());
        // Kept.
        galaxy.save().unwrap();
        let again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let kept = again.ship(ship.id).unwrap();
        assert!(kept.fresh && kept.design == Some(wanted));
        assert_eq!(again.ships[&ship.id].voxels.len(), wanted.voxels().len());
        // Beside their ship in the hangar, nobody is lost.
        assert_eq!(galaxy.rebuild(alpha, "Alpha", wanted), None);
        // Flown out, it is as it is.
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        galaxy.flights.get_mut(&ship.id).unwrap().since -= 1e3;
        let mut out = drawn.place;
        out.position = [0.0, 60.0, rules::pads()[0][2] - 200.0];
        assert!(galaxy.ship_moved("Alpha", ship.id, out));
        galaxy.pilot(alpha, "Alpha", None);
        galaxy.present.get_mut(&alpha).unwrap().from = out.position;
        assert_eq!(galaxy.redraw(alpha, "Alpha", wanted), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_lost_have_a_ship_made_where_they_are() {
        let dir = temp("rebuild-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        let moon = galaxy.nav.beacons.iter().position(|b| b.en == "Moon");
        let moon = moon.unwrap() as u32;
        let site = galaxy
            .nav
            .landing_at(moon, [0.3, 0.2, 1.0], &[])
            .expect("the Moon can be landed on");
        // On foot there, their ship still in the hangar.
        let here = galaxy.present.get_mut(&alpha).unwrap();
        here.frame = site;
        here.from = [30.0, 0.0, -20.0];
        let design = Design::random(5);
        assert_eq!(galaxy.rebuild(alpha, "Alpha", design), Some(ship.id));
        let made = galaxy.ship(ship.id).unwrap();
        assert!(made.fresh && made.design == Some(design));
        // Beside it, in its frame, and at its controls once there.
        let here = &galaxy.present[&alpha];
        assert_eq!(here.frame, made.place.frame);
        let far = distance(here.from, made.place.position);
        assert!((8.0..80.0).contains(&far), "{far}");
        assert!(galaxy.redraw(alpha, "Alpha", Design::random(6)).is_some());
        assert_eq!(galaxy.rebuild(alpha, "Alpha", design), None);
        galaxy.present.get_mut(&alpha).unwrap().from = [4.0, 0.0, 0.0];
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        assert!(galaxy.climb("Alpha", ship.id).is_some());
        assert!(!galaxy.ship(ship.id).unwrap().fresh);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ore_is_taken_out_of_a_cave_once_and_within_reach() {
        let dir = temp("cave-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Delver", false);
        let (delver, _) = galaxy.come_aboard("Delver", false);
        let body = galaxy
            .nav
            .beacons
            .iter()
            .position(|b| b.en == "Proxima b")
            .unwrap() as u32;
        let (_, _, terrain) = galaxy.nav.body(body).unwrap();
        // A cave, and a cell of ore in its rock.
        let cave = (0..4096)
            .find_map(|k| {
                let a = k as f64 * 0.37;
                let dir = [a.cos() * 0.6, 0.6, a.sin() * 0.6];
                let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                caves::caves_near(&terrain, body, dir.map(|c| c / l), 3_000.0)
                    .into_iter()
                    .next()
            })
            .unwrap();
        let shape = caves::Shape::new(&terrain, cave);
        let at = (0..40)
            .flat_map(|x| (0..30).map(move |y| [x, y, 0]))
            .find(|cell| matches!(shape.stone(*cell), Some(caves::Stone::Ore(_))))
            .unwrap();
        let middle = caves::Shape::center(at).map(|v| v as f32);
        let here = galaxy.present.get_mut(&delver).unwrap();
        here.frame = cave.frame;
        here.from = [middle[0] + 2.0, middle[1] - 1.5, middle[2]];
        let (ore, account, by) = galaxy.gather(delver, cave.frame, at).unwrap();
        assert_eq!(by, "Delver");
        assert_eq!(account, u64::from(ore.worth()));
        // Once only.
        assert!(galaxy.gather(delver, cave.frame, at).is_none());
        // Not from afar, nor what is no ore.
        galaxy.present.get_mut(&delver).unwrap().from[0] += 30.0;
        let other = (0..40)
            .flat_map(|x| (0..30).map(move |y| [x, y, 1]))
            .find(|cell| matches!(shape.stone(*cell), Some(caves::Stone::Ore(_))))
            .unwrap();
        assert!(galaxy.gather(delver, cave.frame, other).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ore_is_mined_in_range_and_unloaded_in_the_hangar() {
        let dir = temp("mining-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        galaxy.present.get_mut(&alpha).unwrap().from = rules::boarding_spot(ship.home.unwrap());
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        // In the hangar, the laser takes nothing.
        assert_eq!(galaxy.mine("Alpha", ship.id), Some((0, false)));
        assert_eq!(galaxy.unload("Alpha", ship.id), None);
        // Near the asteroid (the flight there skipped).
        let c = rules::ASTEROID_CENTER;
        let near = [c[0], c[1], c[2] + rules::ASTEROID_RADIUS * 1.2];
        galaxy.ships.get_mut(&ship.id).unwrap().place.position = near;
        galaxy.flights.get_mut(&ship.id).unwrap().from = near;
        galaxy.flights.get_mut(&ship.id).unwrap().mined = None;
        let (ore, mining) = galaxy.mine("Alpha", ship.id).unwrap();
        assert!(mining && ore == (rules::MINING_RATE * rules::MINING_TICK) as u32);
        // Nobody else mines with it.
        assert_eq!(galaxy.mine("Beta", ship.id), None);
        // Much time later, no more than the gap counts; then full.
        for _ in 0..200 {
            galaxy.flights.get_mut(&ship.id).unwrap().mined = Some(galaxy.time() - 30.0);
            galaxy.mine("Alpha", ship.id);
        }
        assert_eq!(galaxy.mine("Alpha", ship.id), Some((rules::HOLD, false)));
        // Not unloaded out there; in the hangar, into Alpha's account.
        assert_eq!(galaxy.unload("Alpha", ship.id), None);
        let home = ship.home.unwrap();
        galaxy.ships.get_mut(&ship.id).unwrap().place.position = home;
        assert_eq!(galaxy.unload("Alpha", ship.id), Some(rules::HOLD as u64));
        assert_eq!(galaxy.ship(ship.id).unwrap().hold, 0);
        galaxy.save().unwrap();
        let again = Galaxy::load_or_create(&dir, "test", 1)
            .unwrap()
            .arrive("Alpha", false)
            .0;
        assert_eq!(again.ore, rules::HOLD as u64);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_warp_then_the_portal_to_proxima() {
        let dir = temp("warp-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        galaxy.present.get_mut(&alpha).unwrap().from = rules::boarding_spot(ship.home.unwrap());
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        let gate = nav::portal_beacon(&galaxy.nav.beacons, 0);
        // At rest in the hangar: no warp.
        assert!(galaxy.warp("Alpha", ship.id, gate).is_none());
        // Out, at speed (the flight there skipped).
        let out = [0.0, 300.0, -2_000.0];
        galaxy.ships.get_mut(&ship.id).unwrap().place.position = out;
        let flight = galaxy.flights.get_mut(&ship.id).unwrap();
        flight.from = out;
        flight.speed = rules::CRUISE_SPEED;
        // Not to another system, nor by someone else.
        let proxima = (galaxy.nav.beacons.len() - 1) as u32;
        assert!(galaxy.warp("Alpha", ship.id, proxima).is_none());
        assert!(galaxy.warp("Beta", ship.id, gate).is_none());
        let warp = galaxy.warp("Alpha", ship.id, gate).unwrap();
        assert!(warp.duration > 20.0);
        // No move is taken until it arrives, and it is not yet in the ring.
        let mut there = galaxy.ships[&ship.id].place;
        assert_eq!(there.frame, Frame::Beacon(gate));
        assert!(!galaxy.ship_moved("Alpha", ship.id, there));
        assert!(galaxy.jump("Alpha", ship.id).is_none());
        // Stopped on the way, by its pilot alone: in open space, flying from there.
        let now = galaxy.time();
        let flight = galaxy.flights.get_mut(&ship.id).unwrap();
        flight.warp.as_mut().unwrap().start = now - warp.duration * 0.5;
        flight.arrives = now + warp.duration * 0.5;
        assert!(galaxy.stop("Beta", ship.id).is_none());
        let stopped = galaxy.stop("Alpha", ship.id).unwrap();
        assert!(matches!(stopped.frame, Frame::Open { .. }));
        assert_eq!(galaxy.ships[&ship.id].place, stopped);
        assert!(galaxy.stop("Alpha", ship.id).is_none());
        let mut on = stopped;
        on.position[2] += 5.0;
        assert!(galaxy.ship_moved("Alpha", ship.id, on));
        assert!(!galaxy.may_leave_controls("Alpha"));
        // At speed again, on to the portal.
        galaxy.flights.get_mut(&ship.id).unwrap().speed = rules::CRUISE_SPEED;
        galaxy.warp("Alpha", ship.id, gate).unwrap();
        there = galaxy.ships[&ship.id].place;
        // Arrived (the clock moved on): drawn on by the portal, fast, into the ring.
        let now = galaxy.time();
        let flight = galaxy.flights.get_mut(&ship.id).unwrap();
        flight.arrives = now - 1.0;
        flight.since = now - 10.0;
        there.position = there.position.map(|v| v * 0.45);
        assert!(galaxy.ship_moved("Alpha", ship.id, there));
        there.position = [0.0; 3];
        let now = galaxy.time();
        galaxy.flights.get_mut(&ship.id).unwrap().since = now - 10.0;
        assert!(galaxy.ship_moved("Alpha", ship.id, there));
        // No stepping off out here; then through.
        assert!(!galaxy.may_leave_controls("Alpha"));
        let out = galaxy.jump("Alpha", ship.id).unwrap();
        let twin = nav::portal_beacon(&galaxy.nav.beacons, 1);
        assert_eq!(out.frame, Frame::Beacon(twin));
        assert_eq!(galaxy.nav.system_of(out.frame), nav::PROXIMA);
        // A frame changes only so: a move into another is refused.
        let mut elsewhere = out;
        elsewhere.frame = Frame::Station;
        assert!(!galaxy.ship_moved("Alpha", ship.id, elsewhere));
        // Neither mining nor unloading out there, whatever the numbers say.
        assert_eq!(galaxy.mine("Alpha", ship.id), Some((0, false)));
        std::fs::remove_dir_all(dir).ok();
    }

    /// What one builds on a world is kept, and another who comes later sees it and lands beside it.
    #[test]
    fn a_base_on_a_world_is_there_for_those_who_come_later() {
        let dir = temp("base-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let earth = galaxy
            .nav
            .beacons
            .iter()
            .position(|b| b.en == "Earth")
            .unwrap() as u32;
        galaxy.arrive("Alpha", false);
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        let now = galaxy.time();
        let over = galaxy.nav.beacon_world(earth, now);
        let site = galaxy.nav.landing_site(earth, over, now, &[]).unwrap();
        // Not from the station.
        assert!(galaxy.found(alpha, "Alpha", site, 3).is_none());
        let here = galaxy.present.get_mut(&alpha).unwrap();
        here.frame = site;
        here.from = [4.0, 0.0, 0.0];
        assert!(galaxy.found(alpha, "Alpha", site, 0).is_none());
        let id = galaxy.found(alpha, "Alpha", site, 3).unwrap();
        let edit = |at: [i32; 3], voxel: u8| VoxelEdit {
            at,
            voxel,
            ship: Some(id),
        };
        assert_eq!(galaxy.edit_ship(edit([0, 1, 0], 5)), ShipEdit::Taken);
        assert_eq!(galaxy.edit_ship(edit([300, 1, 0], 5)), ShipEdit::Taken);
        assert_ne!(galaxy.edit_ship(edit([1100, 1, 0], 5)), ShipEdit::Taken);
        // Its first voxel is like any other.
        assert_eq!(galaxy.edit_ship(edit([0, 0, 0], 0)), ShipEdit::Taken);
        // Nobody flies it.
        galaxy.pilot(alpha, "Alpha", Some(id));
        assert!(!galaxy.pilots.contains_key(&id));
        galaxy.save().unwrap();

        // Later, another: it is there, and their ship comes down beside it.
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let (welcome, _, _) = galaxy.arrive("Beta", false);
        let base = welcome.ships.iter().find(|s| s.id == id).unwrap();
        assert!(base.base && base.owner == "Alpha" && base.place.frame == site);
        assert_eq!(base.voxels.len(), 2);
        let ship = galaxy.ships.values().find(|s| s.owner == "Beta").is_some();
        assert!(ship);
        let room = galaxy.ships[&id].room();
        let beside = galaxy
            .nav
            .landing_beside(site, room, &[(site, room)])
            .unwrap();
        assert_ne!(beside, site);
        // Its last voxels off, it is gone.
        assert_eq!(galaxy.edit_ship(edit([300, 1, 0], 0)), ShipEdit::Taken);
        assert_eq!(galaxy.edit_ship(edit([0, 1, 0], 0)), ShipEdit::Removed);
        assert!(!galaxy.ships.contains_key(&id));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn one_comes_back_where_one_was_even_in_flight() {
        let dir = temp("return-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        galaxy.present.get_mut(&alpha).unwrap().from = rules::boarding_spot(ship.home.unwrap());
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        // Far out, at a beacon (the way there skipped).
        let mut far = galaxy.ships[&ship.id].place;
        far.position = [1_200.0, 40.0, -900.0];
        far.frame = Frame::Beacon(3);
        galaxy.ships.get_mut(&ship.id).unwrap().place = far;
        // A second connection of theirs going does not take the controls away.
        galaxy.arrive("Alpha", false);
        let (twice, _) = galaxy.come_aboard("Alpha", false);
        assert!(galaxy.let_go(twice, "Alpha").is_empty());
        galaxy.leave(twice);
        assert_eq!(galaxy.let_go(alpha, "Alpha"), vec![(ship.id, None)]);
        assert_eq!(galaxy.leave(alpha), Some(ship.id));
        galaxy.save().unwrap();

        // The server restarted meanwhile: at the controls again, out there.
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let (welcome, out, _) = galaxy.arrive("Alpha", false);
        let out = out.unwrap();
        assert_eq!((out.place, out.pilot.as_deref()), (far, Some("Alpha")));
        assert!(welcome.ships.contains(&out));
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        let mut on = far;
        on.position[2] -= 5.0;
        assert!(galaxy.ship_moved("Alpha", ship.id, on));

        // Gone from inside the hangar: on foot, the ship on a pad.
        let dock = galaxy.ships.get_mut(&ship.id).unwrap();
        dock.place.frame = Frame::Station;
        dock.place.position = [0.0, 20.0, -150.0];
        galaxy.let_go(alpha, "Alpha");
        galaxy.leave(alpha);
        let out = galaxy.arrive("Alpha", false).1.unwrap();
        assert_eq!((out.pilot, Some(out.place.position)), (None, out.home));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_rebuilt_station_puts_everyone_back_at_its_entrance() {
        let dir = temp("plan-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        galaxy.arrive("Alpha", false);
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        let place = Place {
            position: [5.0, 0.0, -80.0],
            heading: 0.0,
            frame: Frame::Station,
        };
        assert!(galaxy.moved(alpha, "Alpha", place));
        galaxy.quest_done("Alpha", "reach-ship");
        galaxy.edit(VoxelEdit {
            at: [1, 2, 3],
            voxel: 4,
            ship: None,
        });
        galaxy.save().unwrap();
        // As a server of the older plan would have written it.
        let path = dir.join("test.json");
        let text = std::fs::read_to_string(&path).unwrap();
        let older = text.replace(&format!("\"plan\": {}", deck::PLAN), "\"plan\": 1");
        assert_ne!(text, older);
        std::fs::write(&path, &older).unwrap();
        let mut again = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let welcome = again.arrive("Alpha", false).0;
        assert!(welcome.place.is_none() && welcome.station_edits.is_empty());
        assert_eq!(welcome.quests_done, vec!["reach-ship".to_string()]);
        let aside = std::fs::read_to_string(dir.join("test.plan-1.json")).unwrap();
        assert_eq!(aside, older);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn bots_lose_their_prefix_and_keep_their_ships() {
        let dir = temp("bot-names-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let vega = galaxy.arrive("Bot-Vega", true).1.unwrap();
        galaxy.arrive("Bot-Rigel", true);
        galaxy.arrive("Rigel", false);
        galaxy.save().unwrap();
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        assert!(!galaxy.players.contains_key("Bot-Vega"));
        let ship = galaxy.arrive("Vega", true).1.unwrap();
        assert_eq!((ship.id, ship.owner.as_str()), (vega.id, "Vega"));
        assert!(ship.name.ends_with(" de Vega"), "{}", ship.name);
        // A player and a bot never share a name.
        assert!(galaxy.players.contains_key("Bot-Rigel"));
        assert!(galaxy.name_taken("Rigel", true) && !galaxy.name_taken("Rigel", false));
        assert!(galaxy.name_taken("Vega", false) && !galaxy.name_taken("Vega", true));
        assert!(!galaxy.name_taken("Altair", true));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn boosting_is_not_for_ever() {
        let dir = temp("boost-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 1).unwrap();
        let ship = galaxy.arrive("Alpha", false).1.unwrap();
        let (alpha, _) = galaxy.come_aboard("Alpha", false);
        galaxy.present.get_mut(&alpha).unwrap().from = rules::boarding_spot(ship.home.unwrap());
        galaxy.pilot(alpha, "Alpha", Some(ship.id));
        let mut place = galaxy.ships[&ship.id].place;
        let mut refused = 0;
        // A second at a time at top speed, for a while: refused once the boost and its grace run
        // out.
        for _ in 0..20 {
            let now = galaxy.time();
            galaxy.flights.get_mut(&ship.id).unwrap().since = now - 1.0;
            place.position[2] -= rules::MAX_SHIP_SPEED * 0.95;
            if !galaxy.ship_moved("Alpha", ship.id, place) {
                refused += 1;
                place.position[2] += rules::MAX_SHIP_SPEED * 0.95;
            }
        }
        assert!(refused > 5, "{refused}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_ship_lands_is_left_and_climbs_again() {
        let dir = temp("landing-test");
        let mut galaxy = Galaxy::load_or_create(&dir, "test", 9).unwrap();
        let (welcome, _, _) = galaxy.arrive(TESTING, false);
        let b = galaxy
            .nav
            .beacons
            .iter()
            .position(|b| b.en == FIRST_BOOKMARK)
            .unwrap() as u32;
        assert_eq!(welcome.bookmarks, vec![b]);
        // Deep in the station: far from the hangar.
        let deep = welcome.place.unwrap().position;
        assert!(distance(deep, rules::ENTRANCE) > 60.0);
        let (me, _) = galaxy.come_aboard(TESTING, false);
        let id = galaxy.players[TESTING].starter.unwrap();
        let pad = galaxy.ships[&id].place.position;
        galaxy.present.get_mut(&me).unwrap().from = rules::boarding_spot(pad);
        assert_eq!(galaxy.pilot(me, TESTING, Some(id)).len(), 1);
        assert!(
            galaxy.climb(TESTING, id).is_none()
                && galaxy.land(TESTING, id, b, None, None).is_none()
        );
        // As if it had come by the portal.
        galaxy.ships.get_mut(&id).unwrap().place = ShipPlace {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: Frame::Beacon(b),
        };
        let warp = galaxy.land(TESTING, id, b, None, None).unwrap();
        let Way::Land { site } = warp.way else {
            panic!("{warp:?}");
        };
        assert!(!galaxy.may_leave_controls(TESTING));
        galaxy.epoch -= warp.duration - 5.0;
        // In the air: nothing stops it.
        assert!(galaxy.stop(TESTING, id).is_none());
        galaxy.epoch -= 6.0;
        assert!(galaxy.may_leave_controls(TESTING));
        assert_eq!(galaxy.pilot(me, TESTING, None), vec![(id, None)]);
        let walked = |x: f32, frame| Place {
            position: [x, 0.5, 0.0],
            heading: 0.0,
            frame,
        };
        assert!(!galaxy.moved(me, TESTING, walked(6.0, Frame::Station)));
        assert!(galaxy.moved(me, TESTING, walked(6.0, site)));
        assert_eq!(galaxy.pilot(me, TESTING, Some(id)).len(), 1);
        let up = galaxy.climb(TESTING, id).unwrap();
        assert_eq!((up.to, up.way), (b, Way::Climb { site }));
        galaxy.epoch -= up.duration + 1.0;
        assert_eq!(galaxy.ships[&id].place.frame, Frame::Beacon(b));
        galaxy.bookmark(TESTING, 4, true);
        galaxy.bookmark(TESTING, b, false);
        // Gone and back: deep in the station again, the ship on a pad, the bookmarks kept.
        galaxy.let_go(me, TESTING);
        galaxy.leave(me);
        let (again, _, _) = galaxy.arrive(TESTING, false);
        assert_eq!(again.place.unwrap().position, deep);
        assert_eq!(again.bookmarks, vec![4]);
        assert_eq!(galaxy.ships[&id].place.frame, Frame::Station);
        std::fs::remove_dir_all(dir).ok();
    }
}
