//! Logic voxels in the game ([`mmo_protocol::logic`]): their paints, dim off and bright on (the
//! blocks themselves are drawn by [`crate::device`]); the links, drawn while building; V in build mode links a gate (the parent) to another voxel (its
//! child), V on it again cancels, and V on a link already there takes it away; E on foot, aimed
//! at an activator, turns it. The server works the circuits out and tells everyone what turned
//! on or off: a gate's look changes, a plain voxel linked opens as a door (it is not there while
//! its parents say so).

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use mmo_protocol::logic::{self, Cell, FIRST, KINDS, Kind, LAST};
use mmo_protocol::nav::Frame;
use mmo_protocol::{ClientMessage, ServerMessage, platform};

use crate::Session;
use crate::compas::{Bodies, Compas, meet};
use crate::device::{ScreenMaterial, link_color};
use crate::lang::t;
use crate::net::Connection;
use crate::player::{CameraRig, Footing, Player};
use crate::voxel::{AIR, Faces, Finish, Grid, Voxel};
use crate::{InGame, Screen};

/// Each kind's colour, off then lit.
pub const COLORS: [[f32; 3]; 20] = [
    [0.15, 0.45, 1.6], // AND, blue
    [0.2, 1.5, 0.45],  // OR, green
    [1.7, 0.18, 0.12], // NOT, red
    [1.1, 0.25, 1.7],  // XOR, violet
    [1.8, 0.95, 0.1],  // pulse, amber
    [1.5, 1.6, 1.7],   // activator, white
    [0.1, 1.5, 1.4],   // pulling laser, turquoise
    [1.8, 0.3, 0.85],  // pushing laser, pink
    [1.7, 1.3, 0.2],   // delay, yellow
    [0.3, 1.1, 1.9],   // beacon, sky
    [1.9, 0.6, 0.1],   // hold full, orange
    [0.5, 0.75, 1.8],  // in the hangar, periwinkle
    [1.4, 1.5, 0.3],   // unloader, lime
    [0.35, 0.95, 1.9], // thruster, blue flame
    [1.2, 0.5, 1.8],   // gyroscope, lilac
    [1.9, 0.35, 1.5],  // drill, magenta
    [1.8, 0.75, 0.25], // way to the asteroid, copper
    [0.25, 1.6, 0.8],  // way to the hangar, mint
    [0.3, 1.1, 1.9],   // way to a beacon, as the beacon
    [1.8, 0.3, 0.2],   // obstacle, red
];

/// Links on one grid that make those far off not worth drawing.
const MANY: usize = 400;
/// How far from the eyes an activator is turned, metres.
const PRESS_REACH: f32 = 4.0;

/// The logic's paints, at the indices the protocol gives them: the grid's palette is filled up to
/// there with spare paints, which no wheel offers.
pub fn paints(grid: &mut Grid) {
    assert!(
        grid.paint_count() <= FIRST as usize,
        "the station's paints run into the logic's"
    );
    grid.pad_to(FIRST as usize);
    for paint in FIRST..=LAST {
        let c = Kind::of(paint).map_or([1.0; 3], |k| COLORS[k.index()]);
        let color = if logic::is_lit(paint) {
            c.map(|c| c * 2.0)
        } else {
            c.map(|c| c * 0.07 + 0.02)
        };
        grid.add_paint(color, Finish::Screen);
    }
}

/// The paints the Compas offers, in the order of its wheel: the station's, then the logic's.
pub fn choices(grid: &Grid) -> Vec<Voxel> {
    (1..grid.paint_count().min(FIRST as usize) as Voxel)
        .filter(|v| !grid.is_spare(*v))
        .chain(KINDS.iter().map(|k| k.paint()))
        .collect()
}

/// What the logic of each grid is, as the server tells it (the station's grid is `None`).
#[derive(Resource, Default)]
pub struct Wiring {
    links: HashMap<Option<u64>, BTreeSet<(Cell, Cell)>>,
    /// Looks still to be put on the voxels: a grid not drawn yet waits for it, a while.
    pending: Vec<(Option<u64>, Cell, bool, f64)>,
    /// The doors open: their paints, to close them again.
    open: HashMap<(Option<u64>, Cell), Voxel>,
    /// The gate picked as a parent in build mode.
    parent: Option<(Option<u64>, IVec3)>,
    /// The lasers on, as last told ([`crate::laser`]).
    pub firing: BTreeSet<(Option<u64>, Cell)>,
}

impl Wiring {
    fn lit(
        &mut self,
        ship: Option<u64>,
        cells: impl IntoIterator<Item = Cell>,
        on: bool,
        now: f64,
    ) {
        self.pending
            .extend(cells.into_iter().map(|c| (ship, c, on, now + 30.0)));
    }
}

/// What the server says of the logic, waiting to be applied.
#[derive(Resource, Default)]
pub struct LogicNews(pub Vec<ServerMessage>);

#[derive(Component)]
struct PressHint;

/// Whether an activator near is aimed at: E is for it, then, not for a ship's controls.
#[derive(Resource, Default)]
pub struct Aimed(pub bool);

/// The panel that tells what the experiment one stands at is, on Special's platform; its title
/// (true) and its words.
#[derive(Component)]
struct Explained;
#[derive(Component)]
struct ExplainedText(bool);

/// The experiment near, on Special's platform, told.
fn explain(
    helm: Res<crate::ship::Helm>,
    compas: Option<Res<Compas>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    mut panels: Query<&mut Visibility, With<Explained>>,
    mut texts: Query<(&mut Text, &ExplainedText)>,
) {
    let near = players
        .single()
        .ok()
        .filter(|(_, f)| f.frame == Frame::platform() && helm.ship.is_none())
        .and_then(|(at, _)| {
            // (Building, one is where the Compas flies.)
            let at = match compas.as_ref().filter(|c| c.active) {
                Some(compas) => compas.at,
                None => at.translation,
            };
            platform::experiment_at(at.x, at.z)
                .map(|(i, e)| (Some(i + 1), e.name, e.words))
                .or_else(|| {
                    let module = mmo_protocol::research::module_at(at.x, at.z)?;
                    Some((None, module.name, module.words))
                })
        });
    for mut panel in &mut panels {
        panel.set_if_neq(if near.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Some((number, name, about)) = near else {
        return;
    };
    let language = usize::from(crate::lang::french());
    for (mut text, title) in &mut texts {
        let words = match number {
            Some(number) if title.0 => format!("{number}  ·  {}", name[language]),
            None if title.0 => name[language].to_string(),
            _ => about[language].to_string(),
        };
        if text.0 != words {
            text.0 = words;
        }
    }
}

#[derive(Component)]
struct ParentHint;

#[derive(Component)]
struct ParentText;

pub struct LogicPlugin;

impl Plugin for LogicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wiring>()
            .init_resource::<Aimed>()
            .init_resource::<LogicNews>()
            .add_systems(Startup, beams)
            .add_systems(OnEnter(Screen::Playing), (start, spawn_hints))
            .add_systems(
                Update,
                (receive, apply, link, press, explain, draw)
                    .chain()
                    .after(crate::compas::apply_remote)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

fn start(session: Res<Session>, time: Res<Time>, mut wiring: ResMut<Wiring>) {
    let now = time.elapsed_secs_f64();
    *wiring = Wiring::default();
    let welcome = &session.welcome;
    wiring
        .links
        .insert(None, welcome.station_links.iter().copied().collect());
    wiring.lit(None, welcome.station_lit.iter().copied(), true, now);
    for ship in &welcome.ships {
        wiring.links.insert(Some(ship.id), links_of(ship));
        wiring.lit(Some(ship.id), ship.lit.iter().copied(), true, now);
    }
}

/// A ship's links: of Special's platform, only what was changed of them is told.
fn links_of(ship: &mmo_protocol::Ship) -> BTreeSet<(Cell, Cell)> {
    if ship.platform {
        platform::changed(&[], &ship.links).1.into_iter().collect()
    } else {
        ship.links.iter().copied().collect()
    }
}

fn receive(time: Res<Time>, mut news: ResMut<LogicNews>, mut wiring: ResMut<Wiring>) {
    let now = time.elapsed_secs_f64();
    for message in news.0.drain(..) {
        match message {
            ServerMessage::Linked {
                ship,
                from,
                to,
                made,
            } => {
                let links = wiring.links.entry(ship).or_default();
                if made {
                    links.insert((from, to));
                } else {
                    links.remove(&(from, to));
                }
            }
            ServerMessage::Signals { ship, on, off } => {
                wiring.lit(ship, on, true, now);
                wiring.lit(ship, off, false, now);
            }
            ServerMessage::ShipAdded { ship } => {
                wiring.links.insert(Some(ship.id), links_of(&ship));
                wiring.lit(Some(ship.id), ship.lit.iter().copied(), true, now);
            }
            ServerMessage::ShipRemoved { ship } => {
                wiring.links.remove(&Some(ship));
                wiring.open.retain(|(s, _), _| *s != Some(ship));
                wiring.firing.retain(|(s, _)| *s != Some(ship));
            }
            _ => {}
        }
    }
}

/// The looks put on the voxels, on the grids drawn.
fn apply(time: Res<Time>, mut wiring: ResMut<Wiring>, mut bodies: Bodies) {
    if wiring.pending.is_empty() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let pending = std::mem::take(&mut wiring.pending);
    for (ship, cell, on, until) in pending {
        let Some((_, mut body, _, _)) = bodies
            .iter_mut()
            .find(|(_, _, _, s)| s.map(|s| s.id) == ship)
        else {
            if until > now {
                wiring.pending.push((ship, cell, on, until));
            }
            continue;
        };
        let at = IVec3::from_array(cell);
        let voxel = body.grid.get(at);
        if let Some(kind) = Kind::of(voxel) {
            if on && kind.shines() {
                wiring.firing.insert((ship, cell));
            } else {
                wiring.firing.remove(&(ship, cell));
            }
            let look = logic::look(voxel, on);
            if look != voxel {
                body.set(at, look);
            }
        } else if on && voxel != AIR {
            // A door opens.
            wiring.open.insert((ship, cell), voxel);
            body.set(at, AIR);
        } else if !on
            && let Some(was) = wiring.open.remove(&(ship, cell))
            && voxel == AIR
        {
            body.set(at, was);
        }
    }
}

/// V in build mode: the gate aimed at becomes the parent; V on another voxel links it to it (or
/// unlinks it); V on the parent again lets it go.
fn link(
    keys: Res<ButtonInput<KeyCode>>,
    compas: Option<Res<Compas>>,
    connection: Option<Res<Connection>>,
    mut wiring: ResMut<Wiring>,
    bodies: Bodies,
) {
    let Some(compas) = compas else {
        return;
    };
    if !compas.active {
        wiring.parent = None;
        return;
    }
    if !keys.just_pressed(KeyCode::KeyV) {
        return;
    }
    let Some((body, ship, cell)) = compas.aimed() else {
        wiring.parent = None;
        return;
    };
    let is_gate = bodies
        .get(body)
        .is_ok_and(|(_, b, _, _)| Kind::of(b.grid.get(cell)).is_some());
    match wiring.parent {
        Some(parent) if parent == (ship, cell) => wiring.parent = None,
        Some((grid, from)) if grid == ship => {
            if let Some(connection) = &connection {
                connection.send(ClientMessage::Link {
                    ship,
                    from: from.to_array(),
                    to: cell.to_array(),
                });
            }
        }
        _ if is_gate => wiring.parent = Some((ship, cell)),
        _ => wiring.parent = None,
    }
}

/// E on foot, aimed at an activator near: it turns.
#[allow(clippy::too_many_arguments)]
fn press(
    keys: Res<ButtonInput<KeyCode>>,
    rig: Res<CameraRig>,
    compas: Option<Res<Compas>>,
    helm: Res<crate::ship::Helm>,
    connection: Option<Res<Connection>>,
    players: Query<(&Transform, &Footing), With<Player>>,
    bodies: Bodies,
    mut hints: Query<&mut Visibility, With<PressHint>>,
    mut at_one: ResMut<Aimed>,
) {
    let building = compas.as_ref().is_some_and(|c| c.active);
    let aimed = if let (false, None, Ok((at, footing))) = (building, helm.ship, players.single()) {
        let look = Quat::from_rotation_y(rig.yaw) * Quat::from_rotation_x(rig.pitch) * Vec3::NEG_Z;
        let eyes = at.translation + Vec3::Y * 1.6;
        let from = eyes - look * rig.distance;
        meet(
            &bodies,
            from,
            look,
            rig.distance + PRESS_REACH,
            footing.frame,
        )
        .filter(|aim| {
            bodies.get(aim.body).is_ok_and(|(_, b, t, _)| {
                Kind::of(b.grid.get(aim.cell)) == Some(Kind::Activator)
                    && t.transform_point(b.grid.center(aim.cell)).distance(eyes) < PRESS_REACH
            })
        })
    } else {
        None
    };
    at_one.0 = aimed.is_some();
    for mut hint in &mut hints {
        hint.set_if_neq(if aimed.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if let (Some(aim), true, Some(connection)) =
        (aimed, keys.just_pressed(KeyCode::KeyE), &connection)
    {
        connection.send(ClientMessage::Press {
            ship: aim.ship,
            at: aim.cell.to_array(),
        });
    }
}

/// A link drawn: a thin beam of light from parent to child, a child of the body.
#[derive(Component)]
struct LinkBeam;

/// What links are drawn with.
#[derive(Resource)]
struct Beams {
    /// A metre long along z, one for each kind's colour, off and on.
    links: Vec<[Handle<Mesh>; 2]>,
    material: Handle<ScreenMaterial>,
    /// Round the parent picked.
    frame: Handle<Mesh>,
    parent: Handle<StandardMaterial>,
}

/// A link's mesh: four sides a metre long along z, the light going from its start to its end.
fn link_mesh(color: [f32; 3], on: bool) -> Mesh {
    let color = link_color([color[0], color[1], color[2], 1.0], on);
    let mut faces = Faces::default();
    for (out, side) in [
        (Vec3::X, Vec3::Y),
        (Vec3::NEG_X, Vec3::Y),
        (Vec3::Y, Vec3::X),
        (Vec3::NEG_Y, Vec3::X),
    ] {
        let corners = [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)];
        faces.polygon(
            &corners.map(|(x, z)| out * 0.5 + side * x + Vec3::Z * (z - 0.5)),
            out,
            color,
            Some(&corners.map(|(x, z)| Vec2::new(x, z))),
        );
    }
    faces.build()
}

fn beams(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut screens: ResMut<Assets<ScreenMaterial>>,
) {
    let glow = |c: LinearRgba| StandardMaterial {
        base_color: c.into(),
        emissive: c,
        unlit: true,
        ..default()
    };
    commands.insert_resource(Beams {
        links: COLORS
            .iter()
            .map(|c| [false, true].map(|on| meshes.add(link_mesh(*c, on))))
            .collect(),
        material: screens.add(ScreenMaterial::default()),
        frame: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        parent: materials.add(glow(LinearRgba::rgb(1.5, 1.0, 0.2))),
    });
}

/// While building: the links of the grids near, from parent to child (a bead near the child),
/// and the parent picked; drawn again when they change, or a parent turns.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    compas: Option<Res<Compas>>,
    wiring: Res<Wiring>,
    beams: Option<Res<Beams>>,
    bodies: Bodies,
    drawn: Query<Entity, With<LinkBeam>>,
    mut hints: Query<&mut Visibility, With<ParentHint>>,
    mut texts: Query<&mut Text, With<ParentText>>,
    mut last: Local<(bool, f64)>,
) {
    let active = compas.as_ref().is_some_and(|c| c.active);
    let now = time.elapsed_secs_f64();
    let again = active != last.0 || wiring.is_changed() || (active && now - last.1 > 0.3);
    if again {
        *last = (active, now);
        for entity in &drawn {
            commands.entity(entity).despawn();
        }
    }
    let (Some(compas), Some(beams)) = (compas.filter(|c| c.active), beams) else {
        for mut v in &mut hints {
            v.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    if again {
        for (entity, body, at, ship) in bodies.iter() {
            let grid = ship.map(|s| s.id);
            let local = at.compute_affine().inverse().transform_point3(compas.at);
            // (Where there are very many, only those close by.)
            let many = wiring.links.get(&grid).is_some_and(|l| l.len() > MANY);
            let seen = if many { 16.0 } else { 60.0 };
            let near = |c: Vec3| c.distance(local) < seen;
            let along = |a: Vec3, b: Vec3, width: f32| {
                let length = a.distance(b).max(1e-4);
                Transform::from_translation((a + b) / 2.0)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, (b - a) / length))
                    .with_scale(Vec3::new(width, width, length))
            };
            if let Some(links) = wiring.links.get(&grid) {
                for (from, to) in links {
                    let (from, to) = (IVec3::from_array(*from), IVec3::from_array(*to));
                    let (a, b) = (body.grid.center(from), body.grid.center(to));
                    if !(near(a) || near(b)) {
                        continue;
                    }
                    let lit = body.grid.get(from);
                    let Some(kind) = Kind::of(lit) else {
                        continue;
                    };
                    let mesh = &beams.links[kind.index()][logic::is_lit(lit) as usize];
                    // The line, and a thicker end where it comes to the child.
                    let way = (b - a).normalize_or_zero() * body.grid.scale;
                    for (from, to, width) in [(a, b, 0.018), (b - way * 1.1, b - way * 0.5, 0.05)] {
                        commands.spawn((
                            LinkBeam,
                            ChildOf(entity),
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(beams.material.clone()),
                            along(from, to, width),
                            bevy::light::NotShadowCaster,
                        ));
                    }
                }
            }
            if let Some((g, cell)) = wiring.parent
                && g == grid
            {
                let c = body.grid.center(cell);
                // A frame of light round it, its edges.
                let r = body.grid.scale * 0.58;
                for axis in 0..3 {
                    for (u, v) in [(-r, -r), (r, -r), (r, r), (-r, r)] {
                        let mut a = Vec3::ZERO;
                        a[axis] = -r;
                        a[(axis + 1) % 3] = u;
                        a[(axis + 2) % 3] = v;
                        let mut b = a;
                        b[axis] = r;
                        commands.spawn((
                            LinkBeam,
                            ChildOf(entity),
                            Mesh3d(beams.frame.clone()),
                            MeshMaterial3d(beams.parent.clone()),
                            along(c + a, c + b, body.grid.scale * 0.05),
                            bevy::light::NotShadowCaster,
                        ));
                    }
                }
            }
        }
    }
    let name = compas
        .paint()
        .and_then(Kind::of)
        .map(|k| k.name(crate::lang::french()));
    let line = match (wiring.parent.is_some(), name) {
        (true, _) => t(
            "V on a voxel: link it to the gate (V again: unlink)",
            "V sur un voxel : le relier à la porte (V à nouveau : délier)",
        )
        .to_string(),
        (false, Some(name)) => format!(
            "{name}  ·  {}",
            compas
                .paint()
                .and_then(Kind::of)
                .and_then(about)
                .unwrap_or(t(
                    "V on a gate: pick it as parent",
                    "V sur une porte : la choisir comme parent"
                ))
        ),
        (false, None) => String::new(),
    };
    for mut v in &mut hints {
        v.set_if_neq(if line.is_empty() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    for mut text in &mut texts {
        if text.0 != line {
            text.0.clone_from(&line);
        }
    }
}

/// What the blocks that make a ship fly by itself do, in a line.
fn about(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Delay => t(
            "on a second after its signal, off with it",
            "s'allume une seconde après son signal, s'éteint avec lui",
        ),
        Kind::Beacon => t(
            "ships with a beacon sensor come to it; linked, only while its signal is on",
            "les vaisseaux à capteur de balise viennent à elle ; reliée, seulement quand son signal est allumé",
        ),
        Kind::Full => t(
            "on while the ship's hold is full",
            "allumé quand la soute du vaisseau est pleine",
        ),
        Kind::Dock => t(
            "on while the ship is in the hangar",
            "allumé quand le vaisseau est au hangar",
        ),
        Kind::Unload => t(
            "on in the hangar, empties the hold into its owner's account",
            "allumé au hangar, vide la soute sur le compte du propriétaire",
        ),
        Kind::Thruster => t(
            "pushes the ship away from its flame",
            "pousse le vaisseau à l'opposé de sa flamme",
        ),
        Kind::Gyro => t(
            "turns the ship's nose to where it looks; ahead or behind, rolls it",
            "tourne le nez du vaisseau vers où il regarde ; devant ou derrière, le fait rouler",
        ),
        Kind::Drill => t(
            "mines the asteroid ahead of it, within 250 m",
            "mine l'astéroïde devant lui, à moins de 250 m",
        ),
        Kind::SeekRock => t(
            "on while the way to the asteroid goes where it looks",
            "allumé tant que le chemin de l'astéroïde va où il regarde",
        ),
        Kind::SeekHome => t(
            "on while the way to the hangar goes where it looks",
            "allumé tant que le chemin du hangar va où il regarde",
        ),
        Kind::SeekBeacon => t(
            "on while the nearest beacon is where it looks",
            "allumé tant que la balise la plus proche est où il regarde",
        ),
        Kind::Range => t(
            "on when something is within 30 m where it looks, farther at speed",
            "allumé quand un obstacle est à moins de 30 m où il regarde, plus loin en vitesse",
        ),
        _ => return None,
    })
}

fn spawn_hints(mut commands: Commands) {
    use crate::ui::{self, BRIGHT, SOFT, WARM};
    commands
        .spawn((
            InGame,
            Explained,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Px(84.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    max_width: Val::Px(560.0),
                    ..ui::panel(UiRect::axes(Val::Px(16.0), Val::Px(10.0)))
                },
                ui::paper(WARM),
            ))
            .with_children(|panel| {
                panel.spawn((ExplainedText(true), ui::label("", 16.0, 600, BRIGHT)));
                panel.spawn((ExplainedText(false), ui::label("", 13.0, 400, SOFT)));
            });
        });
    for (hint, top, words) in [
        (
            true,
            58.0,
            format!(
                "{}{}",
                ui::press("E"),
                t("turn the activator", "actionner l'activateur")
            )
            .as_str(),
        ),
        (false, 84.0, ""),
    ] {
        let mut bar = commands.spawn((
            InGame,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(top),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ));
        bar.with_children(|bar| {
            bar.spawn((
                Node {
                    ..ui::panel(UiRect::axes(Val::Px(12.0), Val::Px(6.0)))
                },
                ui::paper(if hint { BRIGHT } else { WARM }),
            ))
            .with_children(|panel| {
                if hint {
                    panel.spawn(ui::label(words, 14.0, 500, BRIGHT));
                } else {
                    panel.spawn((ParentText, ui::label(words, 13.0, 500, SOFT)));
                }
            });
        });
        if hint {
            bar.insert((PressHint, ui::Asks(KeyCode::KeyE)));
        } else {
            bar.insert(ParentHint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logic_paints_are_where_the_protocol_says() {
        let mut grid = Grid::new(0.25);
        grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        paints(&mut grid);
        for kind in KINDS {
            let off = kind.paint();
            let on = logic::look(off, true);
            assert!((off as usize) < grid.paint_count() && (on as usize) < grid.paint_count());
            let (a, b) = (grid.color(off), grid.color(on));
            assert!(
                b[0] + b[1] + b[2] > 4.0 * (a[0] + a[1] + a[2]),
                "{kind:?} lights up"
            );
        }
        let wheel = choices(&grid);
        assert_eq!(wheel.len(), 1 + KINDS.len(), "no spare paint offered");
        assert!(wheel.iter().all(|v| !grid.is_spare(*v)));
    }
}
