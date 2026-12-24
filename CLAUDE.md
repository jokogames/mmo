# MMO

A space MMO in our own universe, a "small Star Citizen" or "small EVE Online": real sizes, real
distances, real gravity, the cosmos to be generated as in No Man's Sky. The player is a person,
an explorer leaving Everlasting Encounter, humanity's first giant station, to look for a way out
of the Big Rip. Multiplayer, one server per galaxy. Rust everywhere it fits: a Bevy 0.19 client, a
tokio server and a shared protocol crate. The details live in `docs/` (start at `docs/README.md`).
The project will be renamed (probably "Big Rip").

## Standing decisions (from the user)

- 2026-12-01: The pivot. A "small Star Citizen" or "small EVE Online", a big game designed by the
  user and built by Claude. The probe and all its lore are dropped completely; the player is a
  person (first-person view since 2026-12-23). The probe-era decisions (probe, payload, home systems, core mode,
  no manual flight, no up) no longer hold; see git history before v0.4.0 for them.
- 2026-12-01: The lore. The Big Rip has been proven, beyond appeal, to be right, inevitable and
  near: everything will be torn apart. The year is 2144. The player is one of the explorers,
  investigators and scientists sent on open-ended missions to look anywhere in the cosmos, to the
  far end of everything if need be, for solutions nobody can find. The character was trained, but
  is above all extremely gifted; they joined the station three months ago and must now leave for
  good. "Big Rip" is probably the game's name.
- 2026-12-01: Every player first arrives at the same place: Everlasting Encounter (French:
  Éternelle Rencontre), humanity's first giant station, this far out, at the Sun–Earth L2 point
  where JWST flew; the arrival and departure point, for a long time to come, of every explorer.
  It has gravity: nobody floats at the start.
- 2026-12-01: Aboard, it is "night": the deck looks out at the Milky Way, always oriented as the
  real sky is (since 2026-12-21 made of the real stars, not a map).
- 2026-12-01: The player can move at once on arrival. A message, "Rejoignez votre vaisseau sur le
  spatioport", fades out quickly; a quest is added to the journal, with a very discreet "Une quête
  a été ajoutée" by the journal's button. Clear directions lead to the ship in under two minutes
  of walking or running.
- 2026-12-01: Classic controls (ZQSD etc.). The ship's control comes next.
- 2026-12-01: Graphics stay basic for now; making the game beautiful comes in later increments.
  Test assets are CC0 (or free, credited in `crates/client/assets/CREDITS.md`).
- 2026-12-01: "Ultra ambitious": real sizes, real distances, realistic gravity, procedural
  generation like No Man's Sky to come. Speeds are cheated (fast) in the first iterations; warp
  travel and the rest come later. As the universe is shared there is no time warp: one universe
  clock (see `docs/roadmap.md`).
- 2026-11-30: Tests run discreetly: a capture's window opens off-screen and without the focus.
- 2026-11-25: Whatever can sensibly be written in Rust is written in Rust.
- 2026-11-25: One server instance is one galaxy. Galaxies will be linked, so a player must be able
  to move from one server to another.
- 2026-12-15: The game must be playable with `./run.ps1`, or `./run.sh` on Linux (it builds, starts
  a local server and opens the game), in release unless given `-Debug`; `-Test` runs the tests. The
  options are the same in every Joko Games project: keep them so.
- 2026-12-03: Online in the browser, its server on the same machine behind Apache, deployed by
  GitHub Actions.
- 2026-12-08: The publisher is Joko Games: the repository is `jokogames/mmo` on GitHub and
  the game is at https://jokogames.com/mmo/ (it was at primo-ideas.xyz before). The deploy
  target comes only from the `DEPLOY_HOST`, `DEPLOY_USER` and `DEPLOY_SSH_KEY` secrets.
- 2026-12-08: CI and deployment run only on a version tag (`v*`, matching the version in
  `Cargo.toml`), as in the user's other repositories: `.github/workflows/ci.yml`, a Build job
  (format, clippy, tests) then a Deploy job. A push to `main` deploys nothing; Claude pushes the
  tag when the user asks for a release.

- 2026-12-08: Gigantism: the station is seen from its deck as kilometres of baroque architecture
  (towers, a palace, habitat rings, sister stations), through every window and the spaceport's
  mouth. (Its baroque style was dropped on 2026-12-14; the shapes stayed, restyled.) The ships were taken off the pads: they will come back differently.
- 2026-12-08: The world's four kinds of things, in the vein of StarMade's: characters, stations,
  ships, celestial bodies.
  - Characters are the players, the only things not made of voxels: simple, friendly, cheap
    shapes; everyone sees everyone; deeply customisable later.
  - Stations and ships are voxels. A station is a ship nobody can move by any means: only the
    astronomical forces move it. Players edit stations and ships only in build mode; the engine
    can change any voxel from anywhere else (damage, events). Attacking and destroying them comes
    later.
  - Build mode: every character carries a small building module on their back, in a holder; in
    build mode the module flies out and the player *is* the module, flying round to place and
    take off voxels, made as easy as possible. Named "le Compas" for now (the user may rename it).
  - Planets: at their real size, in voxels (2026-12-15, which replaces the polyhedra once planned).
- 2026-12-14: The baroque look is dropped: everything is classic science fiction (white panels,
  gunmetal, chrome, cyan and magenta neon, screens, holograms). The paints keep their order
  (`station/futurist.rs`; voxel edits and the starter ship name them by index).
- 2026-12-14: Every player is given a ship that waits for them in the hangar, on a pad of its own
  (a shuttle, `mmo_protocol::starter`); taking its controls there launches it out of the hangar
  by itself, then space is theirs. The first aim of the game is to mine a great asteroid
  (`rules::ASTEROID_CENTER`) and bring the ore back to the hangar.
- 2026-12-14: Bots, many of them, seen living: players that play by themselves, with exactly the
  same possibilities and restrictions as players (they connect over the same WebSocket and the
  server checks the same rules: `crates/bots`, run by the server, `--bots 24`). They mine and come
  back, arriving and leaving the hangar often. They are not the NPCs, which come later.
- 2026-12-14: Ships collide with each other, with the station and its outside, the asteroid and
  the bodies. The boost (Shift) is not free: a gauge of a few seconds that refills slowly, counted
  by the server too (`rules::Boost`).
- 2026-12-14: Navigation in the vein of EVE Online: Tab lists the places (beacons, `nav.rs`), pick
  one and "Pilote auto" finds the way, gathers speed, then ultra-boost (warp). A huge portal turns
  around Jupiter (assumed orbiting it, not encircling it) and leads to Proxima Centauri, whose
  bodies are drawn. Every planet of the solar system is drawn simply, with its rings, its main
  moons, and the main asteroid belts (main belt, Trojans, Kuiper belt).
- 2026-12-15: The names of the bodies are shown in flight. Ultra-boost (speed: the ship flies
  there) and the portal (a warp: the view fades, an effect, and one is there) must look nothing
  alike. The pilot can stop whenever they want, in ultra-boost too (X).
- 2026-12-15: One starts at the entrance of the hangar (no longer in a cabin), facing the ships and
  space. Behind it, the rest of the station is a large maze, pleasant and well thought out: many
  rooms and corridors (lounges, technical and scientific centres, cabins) that can all be visited.
  It is peopled with NPCs that do nothing for now, and the bots stroll in it, without aim for now.
  On reconnecting, one is where one was last.
- 2026-12-15: Bots have no "Bot-" in their names: the "bot" tag beside it says it.
- 2026-12-15: The way back to one's ship is drawn on the ground, the quickest one, clear and good
  looking, from anywhere in the station. (This replaces "no arrows on the ground", of the same
  day.) It belongs to the journal: a click on a quest follows it, another stops, and all the
  guidance with it.
- 2026-12-15: E is "use, interact". Holding Alt frees the mouse. The navigation's button is as
  prominent as the journal's.
- 2026-12-15: The interface must look good, not like a test: no lines of raw text over the view,
  but icons, gauges, panels and drawn keys. Distances are seen changing during ultra-boost.
- 2026-12-15: Everything is voxels but the players: the portals, the planets, the moons, the stars
  and the rocks too. Planets have their real size and weigh next to nothing in memory and storage
  while nobody is near: the nearer one comes, the finer they are generated, down to chunks of
  blocks on the ground.
- 2026-12-15: The autopilot works on foot too. A right click on a place in the navigation is all a
  player does: they run to their ship, leave, travel, land, step out, and the autopilot is off once
  they stand on the ground, free to walk. It can be stopped at any time, but (for now) leaving the
  hangar and crossing an atmosphere.
- 2026-12-15: The navigation keeps bookmarks and lists them; the first is Proxima b, the real
  exoplanet. The player named "Testing" (`mmo_protocol::TESTING`) is put back deep in the station
  each time they connect, for trying the whole trip.
- 2026-12-15: The first sounds and an ambient music. All are written in Rust (`sound/synth.rs`), no
  recorded file.
- 2026-12-15: Movements in space must be very smooth: nothing starts, turns or stops at once.
- 2026-12-15: Every bridge of the station joins two buildings (a test checks both ends).
- 2026-12-16: The station's bridges have no arches: there is no gravity out there to hold up.
- 2026-12-16: The Sun is shown as it dazzles, but nobody ever looks at it unprotected: outdoors the
  visor comes down, and the panes facing space (station, ships) tint themselves the same way.
- 2026-12-16: Graphics settings, about as many as World of Warcraft has.
- 2026-12-16: With the mouse free, a right click on anything visible opens a menu; for now "Head
  there" and "Infos".
- 2026-12-16: Ultra-boost never goes through a portal: ships arrive at relay points around its
  ring, and take the portal from there, both ways. (2026-12-21: the relays' gates and lanes of
  lights are gone; the points are plain places in space.)
- 2026-12-21: Navigation flows: curves, no visible waypoints, turning toward the goal at once and
  gathering speed while turning; faster ultra-boosts. "Go to" works on nearly everything; a right
  click on a star of the sky gives what the catalogues know of it.
- 2026-12-21: The near stars are systems one goes to (`mmo_protocol::reach`: named stars within 60
  light years, or with known planets within 100; their real exoplanets, else generated ones), by a
  leap between the stars (`Leap`, from open space at speed, the portal's passage seen) to their
  star's beacon. They come after Sol and Proxima, nearest first: keep that order (saved frames
  name systems and beacons by number).
- 2026-12-16: One can build on the planets, and another player who comes later finds it.
- 2026-12-16: The worlds beyond the solar system have life, generated: from little crawlers to
  giants, as varied as can be. For now it takes no notice of the player.
- 2026-12-16: A landed ship is boarded again by hand (E beside it), not only by the autopilot.
- 2026-12-16: Planets have much more relief.
- 2026-12-16: The portal makes no sound.
- 2026-12-16: At random, bots also go exploring, and some of them build simple things on Proxima b.
- 2026-12-16: The Milky Way lies as the real one does (in the ecliptic's frame, as the planets are).
- 2026-12-21: No picture of the sky any more: the Milky Way is ours, made of every star we know
  (AT-HYG: Tycho-2, Gaia DR3, Hipparcos; the NASA Exoplanet Archive), each placed where it truly
  is, so every star the player sees is a real far system; beyond the catalogues, the rest of the
  galaxy is generated. What is far costs nothing (cells, brightest first, drawn as points or not
  at all). See `mmo_protocol::stars` and `crates/protocol/stars/README.md`.
- 2026-12-21: Logic voxels, linked parent to child (`mmo_protocol::logic`): AND, OR (the relay),
  NOT, XOR, the pulse (a beat a second) and the activator (E turns it, a signal coming turns it
  too). The server works every grid's circuit out, ten ticks a second, and tells everyone; a
  plain voxel linked is a door, open while its parents are on. In build mode the wheel offers
  them after the paints, V links (V on a gate, then V on its child; again to unlink).
- 2026-12-23: Active blocks (the logic's, a ship's piloting post) are small machines, no longer
  plain glowing cubes: `device.rs` draws the casing and `device.wgsl` the screens, their signs,
  the links' and the beams' light; the finish `Finish::Screen` is theirs. The same signs are on
  the tiles of the belt and the catalogue (`ui::Icon::Gate`).
- 2026-12-23: Pulling and pushing lasers (`mmo_protocol::laser`, protocol 18): two logic blocks,
  on while a parent is, that move ships and nothing else (the user's choice). They look away from
  what they are set on, a paint for each way. 150 m, 16 m/s at most, a ship drawn in is held 2 m
  off. A ship flown is moved by its pilot's game (`ship::fly`), the others by the server
  (`galaxy/tractor.rs`), which knows the hangar only by its box; ships landed on a world and bots
  in flight are not moved. Captures `laser`, `laser-push`, `logic-near`; one capture at a time,
  several lose the graphics device.
- 2026-12-23: Ships that fly by themselves by their logic (`mmo_protocol::drive`, protocol 19),
  for players to program: thrusters (they push away from their flame), gyroscopes, mining laser,
  unloader; sensors (hold full, in the hangar, obstacle, the way to the asteroid, to the hangar, to
  a beacon), the beacon and the delay. A sensor linked to parents looks only while one is on. The
  server works them out (`galaxy/tractor.rs`: `tick_senses`, the logic, `tick_moves`), on ships in
  space or at the station, whether their owner is there or not; at a ship's controls its drives
  rest. The seekers know the ways round the station (`drive::to_rock`, `to_hangar`), as the server
  does not know its outside. The mining drone (`mmo_protocol::drone`, Shift+N in build mode) is
  made of nothing but such blocks: a hundred ore a round, about 94 s. Paints of new kinds go in a
  new `logic::RUNS` entry at the end: saves keep paints by number. Capture `drone` follows a round
  and says what of the station it goes through.
- 2026-12-22: The Compas's materials are a belt of nine (1 to 9, the wheel) under the view, and a
  catalogue by family with a search (I, or Tab in build mode; a click, 1 to 9 over one, or a drag
  onto the belt): `inventory.rs`. The navigation (Tab) has three tabs, the system one is in, the
  bookmarks (forty at most) and the stars (every system one can go to, nearest first, a click
  looks into one), a search over all of them, and the card of the place picked with the way there:
  `places.rs`. Typed fields are `typing.rs`: while one has the keyboard the game's keys do nothing.
- 2026-12-22: Caves and ores (`mmo_protocol::caves`, protocol 17): about one region of two
  kilometres in two has a cave, a hill of rock over a hollow the ground sinks into, with a great
  hall, chambers, galleries and a way in; glowing crystals; veins of the world's three ores (iron,
  copper, titanium, cobalt, gold). E on a vein within 4.5 m takes it out (`Gather`, checked by the
  server, counted to the player's ore, kept in the save, the cell gone for everyone). Ships and
  bases never land on one. The client builds the caves near the player in the background
  (`caves.rs`); one walks in them. Captures `cave` and `cave-out`, once a named player has landed.
- 2026-12-22: Much more varied life: besides crawlers, worms, grazers, long-necked giants,
  striders, shells and drifters, flyers (wings beating, high over the ground, up to giants of the
  sky), hoppers going by leaps, eight-legged stilts and clawed crabs; one to three pairs of eyes,
  feelers, spiked tails, six coat patterns; 13, 12 and 8 species a world by size. Capture
  `wild:<size>:<plan>` looks at one of a plan.
- 2026-12-23: "Special" (`SPECIAL`) always starts on their own platform round TRAPPIST-1 e, their
  ship beside them: a base in the frame of the last beacon (`nav::Anchor::Platform`,
  `Frame::platform()`; new beacons go after the others, saves keep them by number), protocol 20. Its
  12 experiments of logic blocks are written in `mmo_protocol::platform` with their small ships
  (`toys`), the same on both sides: only changes travel and are saved. Changing the plan: raise
  `platform::PLAN`, which builds it anew. Its circuits rest while nobody is there; obstacle sensors
  of a station or a base see people too. Capture `platform` (`--name Special`): every experiment,
  the door on foot, in and out of the ship.
- 2026-12-23: First person by default (the wheel or the settings go behind the player), Escape opens
  the pause menu (`pause.rs`) after closing what is open; view, sensitivity and volumes are in the
  settings' "Play" page.
- 2026-12-23: The humans are sculpted from distance fields into one smooth mesh each (`human.rs`,
  `avatar.rs`: joints at the elbows and knees too), still the only things not made of voxels.
- 2026-12-23: Ways keep clear of obstacles: on foot a search round what stands ahead (`way.rs`),
  in flight the freest way near the wanted one (`way::dodge`, `travel::steer`), and ultra-boosts
  bend round the bodies (`nav::round_the_bodies`).
- 2026-12-23: Every star can be gone to (protocol 21): beyond the near systems, each star of the
  catalogues has a number of its own (`reach::FAR`, `reach::far`), its system made when asked for.
  The infos say discreetly whether a thing is real data, a real star with made planets, or made
  (`Source`).
- 2026-12-23: The rare objects, in realistic numbers (`mmo_protocol::exotic`, drawn by `astro.rs`
  and `astro.wgsl`): the known black holes, pulsars, the double pulsar, remnants and planetary
  nebulae, then made ones, a supernova under way among them. They come after the older systems.
- 2026-12-23: Everlasting Encounter is immense and all of it can be visited
  (`mmo_protocol::city`): each tower, the Nave, the turning rings, the sister stations have their
  storeys, their halls (made again from their place when one comes near: `station/halls.rs`,
  nothing is kept or sent), a lift in the middle of each storey and every fourth hall
  (`station/lift.rs`, `ClientMessage::Lift`, checked by the server), and terraces outside. One
  walks out of the hangar's mouth onto the hull. `station/outside.rs` draws from the same places.
- 2026-12-23: The bots' great work on Proxima b (`mmo_bots::work`) is a city round the first spire,
  two hundred metres high; bases reach 250 m from their first voxel. Lists of voxels travel and are
  saved packed (`mmo_protocol::packed`; old lists are still read).
- 2026-12-23: Special's platform is the heart of a research station with a style of its own (white
  shells, teal glass, amber: `mmo_protocol::research`), part of the platform's plan. `PLAN` was not
  raised, on purpose: what Special changed is kept as differences from the plan.
- 2026-12-24: The game is played on phones too, in the browser and as an Android APK, and must be
  perfectly comfortable there: any new panel or key must have its way for thumbs (`touch.rs`).
- 2026-12-24: The interface must not look expected: no glass, no cyan, no thin glowing lines; paper
  cut with scissors (`ui.rs` says how).
- 2026-12-24: Ships very varied, the first one drawn at random and drawn again at will until its
  first take-off; one lost far from theirs makes and shapes a new ship on the spot.
- 2026-12-24: Contemplation, in the spirit of EVE: places worth the trip, reached rather quickly by
  the autopilot.
- 2026-12-24: Three powers: the solar system, democratic; Proxima, a military dictatorship in the
  vein of the novel Starship Troopers; TRAPPIST-1, beer, holidays and show business, with a party
  city in the vein of Treno or the Gold Saucer. Three first contacts with aliens, in known and
  interesting systems. Every known moon, realistic ones elsewhere.
- The user writes in French; the game's texts are in French and English (`lang::t`).

## Status

v0.1.0: a menu with a random name and a connect button; a local server; the probe wakes up (fade
from black, and the wake-up log on the first arrival); flight in a procedural home system; the
server saves the probe's position. v0.1.1: the probe redrawn as frame, core and payload; a free
view with roll and no fixed up. v0.1.2: the probe shaped as a drop pulled backwards; core mode (Tab). v0.1.3: navigation by
right-click "Move to" with an autopilot, no manual flight of the structure; the core moved by
hand around the structure, with an arrow on screen pointing to it. v0.1.4: the core moves along
the view (up and down as on screen); the structure is a hull of three petals, no longer a cage.
v0.1.5: station cores built with lasers, and a building mode on them (blocks placed and taken
off, kept by the server). v0.1.6: fix, the probe no longer backs away from a station it holds
near while blocks are placed. v0.1.7: the probe redesigned from scratch as a crystal-cut comet.
v0.2.0: real scale and gravity (roadmap phase 1): SI units, systems at real size, Kepler orbits on
a universe clock kept by the server, the probe falling freely under every body's gravity, the
drive and orbit insertion ("Go into orbit around"), its predicted orbit drawn, stations on
orbits, a floating origin. Old saves are set aside. v0.3.0: planets you can approach (roadmap
phase 2): ground from each planet's seed on a cube-sphere, streamed in chunks with levels of
detail, seas, biomes and snow on the viable world; atmospheres drawn by a shader; "Go into low
orbit around", 15 km above the highest ground; the probe collides with the relief.
v0.4.0: the pivot. The probe and its lore are gone; the player is a person aboard Everlasting
Encounter (Éternelle Rencontre in French), the station at the Sun–Earth L2 point, in our real solar
system (the Sun and eight planets on their J2000 orbits, the universe clock starting in 2144). A
third-person character (a CC0 test model) walks and runs on the deck under artificial gravity,
ZQSD; the deck faces away from the Sun, under the real Milky Way (NASA's star map, oriented
exactly); on arrival a brief message and a journal quest lead along glowing chevrons to the
player's ship on the spaceport, about 100 m away; the server keeps where each player stands and
the quests they have done. v0.5.0: the station twice as large and better looking (a cabin with
bed and desk, the promenade with trees, benches and kiosks under a glass roof, the boarding
gallery, a 132 m spaceport with four ships, lofted hulls, and the giant station outside: habitat
rings, lit spires, solar arrays); glitches fixed (walls flickering at their foot, holes over
doorways, the Sun lighting the deck from beneath, the camera going through ceilings, the marker
over the HUD and the arrival message). Then the web: the server and the game speak WebSocket,
the client builds for wasm (WebGL2), and the game is online at https://jokogames.com/mmo/,
deployed by GitHub Actions on every push to `main`. The menu and the HUD fit narrow windows.

v0.6.0: voxels. Everything aboard is built of voxels (a quarter of a metre), the station restyled
as a baroque space opera (marbles, gold, velvet, stained glass, chandeliers, statues); the
character redrawn as a figure of simple smooth shapes (not voxels), the Compas in a holder on
their back; the ships taken off the pads; the view out made gigantic (two crowns of towers with
skyways, a palace six kilometres wide under its dome ahead of the spaceport, two habitat rings
turning at 1 g, solar sails, sister stations tens of kilometres off), and the wall that hid it
behind the force field gone. Build mode (B): the player becomes the Compas, flies, takes voxels
off and sets them, undoes; the server keeps every change and passes it on to everyone connected. Then: voxels are
solid to the player (what is placed cannot be walked through; steps are climbed), lighter
rendering (no MSAA, dimmer bloom and glow, matter materials, cheaper shadows, solid shapes
outside) for 60 frames a second on a GTX 1050 Ti, and the station's parts linked by skyways,
bridges from the hull and a causeway to the palace. F3 shows the frame rate.

After v0.6.0: the others aboard. The server tells each player who else is connected and where
they stand, then who comes, where each walks and who goes (protocol 7: `Joined`, `Walked`,
`Left`, by connection); the game sends where the player stands ten times a second while they
move, and draws everyone else with the same figure, gliding between the places it is told and
swinging its limbs as it walks or runs, their name over their head within 40 m (`others.rs`).

Then: ships built and flown (protocol 8). In build mode N sets a ship's piloting post (its core,
a block of cyan light) where the Compas aims; the ship is a voxel grid of its own around it,
built like the station (the Compas aims at whichever is nearest). On foot F near the core takes
the controls (one pilot at a time, decided by the server); F again leaves them, the player set on
the ship's top, over the deck only. In flight: ZQSD thrust, Space and C up and down, the mouse
for heading and pitch, A and E roll, Shift full thrust (30 and 400 m/s, cheated), flight assist
stopping it when nothing is pushed; it stops on the station's voxels (not yet on other ships nor
on the giant station outside, which is only drawn), and players walk on ships. The server keeps
every ship, its voxels and place, and passes them on (`ship.rs`, capture scenarios `ship` and
`ship-fly`).

Then: a loading screen between EMBARQUER and the deck (`loading.rs`, state `Screen::Loading`).
Behind it the station is built and its meshes sent (a larger triangle budget meanwhile), the view
turns once around the player so every pipeline that can be seen is compiled, and it waits until
the render world has no pipeline left compiling (45 s at most); then it fades out. Controls are
held until then, and the journal's notice and the captures count from that arrival (`Arrived`).

Then (protocol 9, 2026-12-14): the futurist restyle; the rules in `mmo_protocol::rules` (hangar,
40 pads, the way out, the asteroid, mining rate and hold, top speeds, reach), checked by the
server for everyone: walking and flying no faster than allowed, controls taken only from beside a
ship, a starter only by its owner, ore only within the laser's range, unloaded only in the hangar.
Each player's starter shuttle comes out on a free pad when they arrive and is stowed when they go.
The great asteroid (`asteroid.rs`), the mining laser (left button), the hold and the account of ore,
a second quest. Bots (`mmo-bots`): they walk from their cabin to their pad, launch, mine, come back
and unload, a few trips, then walk off and leave; a small "bot" follows their name. Capture
scenarios `launch` and `mine`.

Then (protocol 10, 2026-12-15): frames and beacons (`mmo_protocol::nav`: the Sun, the planets,
15 moons, the belts, the two portals, Proxima and its three planets), each ship in the frame of
the station or of a beacon; ultra-boost (`Warp`, checked and timed by the server, 4 to 40 s since 2026-12-21) and
the portal (`Jump`, from within its ring); the boost gauge; collisions (`ship.rs`); the system
drawn (`system.rs`: rings, moons, belts as points and rocks at their beacons, the portals, the
stars of the neighbouring systems); the navigation list and the autopilot (`travel.rs`). Capture
scenarios `warp`, `portal`, `saturn`, `proxima`, `proxima-end`, `return`, `panel`.

Then (protocol 11, 2026-12-15): `Stop`, out of ultra-boost anywhere on the way, the ship left in
open space (`Frame::Open`, a point going along with the nearest planet, or fixed by the star); the
portal's passage (`travel::Passage`: white, a tunnel of light, white, the other side); the names
(`names.rs`); the client's universe clock no longer lags after long frames (`space::keep_time`).
Capture scenarios `tunnel`, `stop`, `stopped`.

Then (protocol 12, 2026-12-15): the station's plan moved to `mmo_protocol::deck`, shared by the
game, the server and the bots: a hangar of 232 by 140 m with 84 pads, the gate, then thirty rooms
and fourteen cabins along corridors that all loop. The light along a corridor's edges tells the
quarter (green: science, amber: the works, magenta: living quarters, white: the middle), the
rooms' names are over their doors. Its
tests check that every room can be reached and left; change `deck::PLAN` when rooms move (the
server then sets the old save aside, places and voxel changes of the old plan being lost). The
furniture is in `station/furniture.rs`; the people (`Npc`, placed by the plan), the lights and what
walls hide (`life::Sight`: neither drawn nor lit) in `station/life.rs`. Bots stroll
(`mmo-bots`). A player comes back where they were, at the controls of the ship they flew if they
were in flight (`PlayerRecord::helm`); the game remembers their name (`memory.rs`), by which the
server knows them. `--name` gives one, for tests.

Then (2026-12-15): the interface redrawn. `ui.rs` is what it is all made of (colours, panels of cut paper,
key caps, gauges, icons drawn by code; the font is Saira): use it for anything new. `hud.rs` has
what is always there (name and place, what is followed, messages, the Navigation and Journal
buttons, the journal, the card of the keys on H, the marker), `cockpit.rs` what a pilot reads and
the prompt of E, `travel.rs` the list of places, open on foot too. `trail.rs` draws the green lane
to the player's ship, from `Deck::guide`. The mouse turns the view after a click in the game, and
is let go of while Alt is held or a panel is open (`player::Mouse`). `nav::warp_fraction` spreads
the way over the whole ultra-boost. Capture scenario `places`.

Then (protocol 13, 2026-12-15): worlds of blocks one lands on. `mmo_protocol::terrain` gives the
ground of any planet or moon from its seed, on a cube-sphere split down to blocks of half a metre,
the same for the server and the game; nothing of it is stored. `terrain.rs` (client) draws it in
chunks of 32 by 32 columns, each level twice as fine as the one above, only what is near and above
the horizon; `blocks.rs` makes the meshes of the other things in blocks. A ship lands (`Land`) and
climbs back (`Climb`) as warps do, on rails everyone works out from the universe clock
(`nav::warp_pose`); the server refuses `Stop` in the air (`nav::may_stop`). Landed, it is in
`Frame::Ground`, flat and fixed to the world, where players walk (`nav::Site`, `player::Footing`).
The trip on foot is `travel::walk_to_ship`. Capture scenario `trip`: the whole of it, with
`--name Testing`, a picture at each step.

Then (2026-12-15): `sound/mod.rs` listens to what the game shows and plays; nothing else calls for a
sound. Loops (engines, wind, the station, three layers of music of different lengths) follow the
moment; M turns the music off, then everything, then back on (kept by `memory.rs`). A capture is
silent: it prints the sounds instead. To hear them in files: `SOUNDS=<folder> cargo test -p
mmo-client write_sounds -- --ignored`. The helm eases thrust and turns (`ship::Helm::gather`), the
view follows a little behind. Anything placed from both the camera and a planet must take both at
the same instant (planets go at 30 km/s and more): see `space::ride_rails`.

Then (protocol 14, 2026-12-16): relays round the portals (`nav::relays`, 36 of them, 40 km out; the
autopilot goes round the ring to its face, `Phase::Round`). Bases on worlds (`Found`): a grid kept
like a ship's, fixed in `Frame::Ground`, ten at most for each player; the ground itself is not dug.
`lens.rs` and `lens.wgsl`: the Sun's glare, the visor and the tinted panes, over the whole picture.
`graphics.rs`: every setting in one table (`SPECS`) with its presets, kept by `memory.rs`; read
them through `Graphics`; `settings.rs` is their panel (O, and the menu). `context.rs`: the right
click, what it meets, its menu and infos; the autopilot also flies to a plain point
(`travel::Goal`). Captures: `--show settings:<page>|menu:x,y|infos:x,y` opens them over any
scenario, `--graphics` gives settings, scenario `found:<beacon>` builds a house on a world.

Then (2026-12-16): `Terrain::landforms` (ranges, lone massifs, plateaus in steps, canyons, dunes,
craters; by wavelengths in metres, in regions of their own). `fauna.rs`: creatures of blocks, client
side only; species from the world's seed, herds from the ground's columns, places from the universe
clock, so everyone sees the same; they go round bases and ships, and one walks through them.
`mmo_bots::explore`: expeditions (`MMO_EXPLORE=1` makes every trip one); one base for each bot,
fourteen in all. A ship lands beside its owner's last base there, else a player's, else a bot's.
Captures on a world, once a named player has landed there: `wild:<0 to 2>`, `base`.

Then (protocol 22, 2026-12-24): `mmo_protocol::moons` (every known moon, from `stars/moons.tsv`,
NASA/JPL) and made ones elsewhere; `sights.rs`: eight wonders round the station, the seats of three
powers (`powers.rs`), the places of three alien peoples (`client/contact.rs` holds what they say);
`town.rs` on both sides: the party city on TRAPPIST-1 d, built plot by plot in the background.
The client is a library with a thin `main.rs`, so that `android/` starts it too. `touch.rs` turns
fingers into the keys and mouse the rest hears; `ui::Asks(key)` on a hint makes its round button
show; `ui::Cap` hides key caps; `ui::press` heads a hint's text. `phone.rs` asks the browser or the
Android activity for a line of text. Try it on a computer: `--touch --size 844x390`. Android:
`android/build.sh`, built by `.github/workflows/build-android.yml`, signed with the repo's secrets.

Next: what NPCs and strolling bots do; more systems; the project's name (probably "Big Rip").
