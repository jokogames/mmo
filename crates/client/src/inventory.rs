//! What the Compas holds: a belt of nine materials at the bottom of the screen, and the catalogue
//! of all of them.
//!
//! In build mode the belt is always there. 1 to 9 take one of its materials in hand, and so does
//! the wheel, going along it. I (or Tab) opens the catalogue over the view: every material, by
//! family, with a search. A click on one puts it in the slot in hand; with the mouse over one, 1
//! to 9 put it in that slot; or it is dragged onto the slot wanted. The middle button, on a voxel
//! of the world, takes its material: from the belt if it is there, else into the slot in hand.
//! The game keeps the belt from one time to the next.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::events::{Drag, DragDrop, DragEnd, DragStart, Pointer, Press, Release};
use bevy::prelude::*;
use mmo_protocol::logic::{self, Kind};

use crate::compas::Compas;
use crate::lang::{french, t};
use crate::station::Insides;
use crate::typing::{Field, field, matches};
use crate::ui::{self, ACCENT, BRIGHT, Icon, Icons, SOFT, WARM};
use crate::voxel::{Finish, Grid, Voxel, VoxelBody};
use crate::{InGame, Screen};

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Belt>()
            .add_systems(
                OnEnter(Screen::Playing),
                (load, spawn_belt, spawn_catalogue),
            )
            .add_systems(
                Update,
                (
                    keys,
                    drag,
                    fill_catalogue,
                    show_belt,
                    show_catalogue,
                    scroll,
                )
                    .chain()
                    .before(crate::compas::act)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

/// How many slots the belt has.
pub const SLOTS: usize = 9;

/// The belt, the slot in hand, and the catalogue.
#[derive(Resource)]
pub struct Belt {
    pub slots: [Voxel; SLOTS],
    pub at: usize,
    /// Whether the catalogue is open.
    pub open: bool,
    /// The family shown in it (all of them when `None`).
    group: Option<Group>,
    /// What the catalogue's tiles were made for: the family and the search.
    made: Option<(Option<Group>, String)>,
    /// The material under the mouse in the catalogue.
    hovered: Option<Voxel>,
    /// What is being dragged: the material, and the slot it comes from if it does.
    dragged: Option<(Voxel, Option<usize>)>,
    /// How far the mouse went since it was pressed, in pixels: a click goes nowhere.
    went: f32,
}

impl Default for Belt {
    fn default() -> Self {
        Self {
            // The white panel, matte white, chrome, gunmetal, cyan neon, white light, cyan glass,
            // the relay and the activator.
            slots: [
                1,
                20,
                7,
                3,
                25,
                26,
                34,
                Kind::Or.paint(),
                Kind::Activator.paint(),
            ],
            at: 0,
            open: false,
            group: None,
            made: None,
            hovered: None,
            dragged: None,
            went: 0.0,
        }
    }
}

/// The families of the materials, in the catalogue's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Hull,
    Metal,
    Dark,
    Lacquer,
    Nature,
    Light,
    Glass,
    Logic,
    Autonomy,
    Other,
}

const GROUPS: [Group; 10] = [
    Group::Hull,
    Group::Metal,
    Group::Dark,
    Group::Lacquer,
    Group::Nature,
    Group::Light,
    Group::Glass,
    Group::Logic,
    Group::Autonomy,
    Group::Other,
];

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Hull => t("Hull", "Coque"),
            Group::Metal => t("Metals", "Métaux"),
            Group::Dark => t("Darks", "Sombres"),
            Group::Lacquer => t("Lacquers", "Laques"),
            Group::Nature => "Nature",
            Group::Light => t("Lights", "Lumières"),
            Group::Glass => t("Glass", "Verres"),
            Group::Logic => t("Logic", "Logique"),
            Group::Autonomy => t("Autopilot", "Autopilote"),
            Group::Other => t("Others", "Autres"),
        }
    }
}

/// The station's paints, in their order (`station/futurist.rs`, then the containers' lacquers):
/// English, French, family.
const NAMES: [(&str, &str, Group); 40] = [
    ("White panel", "Panneau blanc", Group::Hull),
    ("Grey seam", "Joint gris", Group::Hull),
    ("Gunmetal", "Gris canon", Group::Metal),
    ("Graphite", "Graphite", Group::Metal),
    ("Dark teal", "Sarcelle sombre", Group::Dark),
    ("Pale grey", "Gris pâle", Group::Hull),
    ("Chrome", "Chrome", Group::Metal),
    ("Steel", "Acier", Group::Metal),
    ("Dark steel", "Acier sombre", Group::Metal),
    ("Plum", "Prune", Group::Dark),
    ("Midnight blue", "Bleu nuit", Group::Dark),
    ("Trim", "Liseré", Group::Hull),
    ("Carbon", "Carbone", Group::Dark),
    ("Deep carbon", "Carbone profond", Group::Dark),
    ("Onyx", "Onyx", Group::Dark),
    ("Deep blue", "Bleu profond", Group::Dark),
    ("Plate", "Plaque", Group::Dark),
    ("Light plate", "Plaque claire", Group::Dark),
    ("Grout", "Joint sombre", Group::Dark),
    ("Matte white", "Blanc mat", Group::Hull),
    ("Leaves", "Feuillage", Group::Nature),
    ("Light leaves", "Feuillage clair", Group::Nature),
    ("Bark", "Écorce", Group::Nature),
    ("Soil", "Terre", Group::Nature),
    ("Cyan neon", "Néon cyan", Group::Light),
    ("White light", "Lumière blanche", Group::Light),
    ("Lit window", "Baie lumineuse", Group::Light),
    ("Screen", "Écran", Group::Light),
    ("Magenta neon", "Néon magenta", Group::Light),
    ("Green neon", "Néon vert", Group::Light),
    ("Amber neon", "Néon ambre", Group::Light),
    ("Red light", "Feu rouge", Group::Light),
    ("Magenta glass", "Verre magenta", Group::Glass),
    ("Cyan glass", "Verre cyan", Group::Glass),
    ("Violet glass", "Verre violet", Group::Glass),
    ("Teal glass", "Verre sarcelle", Group::Glass),
    ("Rust lacquer", "Laque rouille", Group::Lacquer),
    ("Grey lacquer", "Laque grise", Group::Lacquer),
    ("Blue lacquer", "Laque bleue", Group::Lacquer),
    ("Green lacquer", "Laque verte", Group::Lacquer),
];

/// A material's name and family.
pub fn name_of(voxel: Voxel) -> (String, Group) {
    if let Some(kind) = Kind::of(voxel) {
        let flies = kind.is_sensor() || kind.is_drive() || kind == Kind::Beacon;
        let group = if flies { Group::Autonomy } else { Group::Logic };
        return (kind.name(french()).to_string(), group);
    }
    match NAMES.get((voxel as usize).wrapping_sub(1)) {
        Some((en, fr, group)) => (t(en, fr).to_string(), *group),
        None => (
            format!("{} {voxel}", t("Material", "Matière")),
            Group::Other,
        ),
    }
}

/// What a logic block shows on its tile.
fn code(kind: Kind) -> &'static str {
    match kind {
        Kind::And => t("AND", "ET"),
        Kind::Or => t("OR", "OU"),
        Kind::Not => t("NOT", "NON"),
        Kind::Xor => t("XOR", "OUX"),
        Kind::Pulse => t("PLS", "IMP"),
        Kind::Activator => "ACT",
        Kind::Pull => t("PULL", "TIRER"),
        Kind::Push => t("PUSH", "POUSSER"),
        Kind::Delay => t("1 S", "1 S"),
        Kind::Beacon => t("CALL", "BALISE"),
        Kind::Full => t("FULL", "PLEIN"),
        Kind::Dock => t("DOCK", "HANGAR"),
        Kind::Unload => t("UNLOAD", "VIDER"),
        Kind::Thruster => t("THRUST", "MOTEUR"),
        Kind::Gyro => "GYRO",
        Kind::Drill => t("MINE", "MINER"),
        Kind::SeekRock => t("ROCK", "ROCHE"),
        Kind::SeekHome => t("HOME", "RETOUR"),
        Kind::SeekBeacon => t("TO CALL", "CAP"),
        Kind::Range => t("NEAR", "PROCHE"),
    }
}

/// How a material looks on a tile: its colour, the glow round it, what is written on it.
struct Look {
    fill: Color,
    glow: Option<Color>,
    /// An active block's: its sign, its word, their colour.
    code: Option<(Kind, Color)>,
}

fn look(grid: &Grid, voxel: Voxel) -> Look {
    if (voxel as usize) >= grid.paint_count() {
        return Look {
            fill: Color::BLACK,
            glow: None,
            code: None,
        };
    }
    let bright = |c: [f32; 4]| {
        let most = c[0].max(c[1]).max(c[2]).max(1e-3);
        Color::linear_rgb(c[0] / most, c[1] / most, c[2] / most)
    };
    if let Some(kind) = Kind::of(voxel) {
        let tint = bright(grid.color(logic::look(kind.paint(), true)));
        return Look {
            fill: Color::srgb(0.03, 0.05, 0.07).mix(&tint, 0.1),
            glow: Some(tint.with_alpha(0.22)),
            code: Some((kind, tint)),
        };
    }
    let c = grid.color(voxel);
    match grid.finish(voxel) {
        Finish::Glow => Look {
            fill: bright(c),
            glow: Some(bright(c).with_alpha(0.8)),
            code: None,
        },
        Finish::Glass => Look {
            fill: Color::linear_rgba(c[0].min(1.0), c[1].min(1.0), c[2].min(1.0), 0.55),
            glow: None,
            code: None,
        },
        _ => Look {
            fill: Color::linear_rgb(c[0].min(1.0), c[1].min(1.0), c[2].min(1.0)),
            glow: None,
            code: None,
        },
    }
}

impl Belt {
    /// The catalogue on a family, by its number (all of them when there is none).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn show_group(&mut self, group: Option<usize>) {
        self.group = group.and_then(|g| GROUPS.get(g).copied());
    }
}

fn load(mut belt: ResMut<Belt>) {
    *belt = Belt::default();
    let Some(kept) = crate::memory::belt() else {
        return;
    };
    let slots: Vec<Voxel> = kept
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if let Ok(slots) = <[Voxel; SLOTS]>::try_from(slots) {
        belt.slots = slots;
    }
}

fn keep(belt: &Belt) {
    let kept: Vec<String> = belt.slots.iter().map(|v| v.to_string()).collect();
    crate::memory::keep_belt(&kept.join(","));
}

const DIGITS: [KeyCode; SLOTS] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The keys and the wheel; what the Compas holds follows the belt.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    compas: Option<ResMut<Compas>>,
    bodies: Query<&VoxelBody, With<Insides>>,
    mut belt: ResMut<Belt>,
) {
    let Some(mut compas) = compas else {
        return;
    };
    if !compas.active {
        belt.open = false;
        belt.dragged = None;
        return;
    }
    let choices = bodies
        .single()
        .map(|b| crate::logic::choices(&b.grid))
        .unwrap_or_default();
    // (What a former game kept, and no longer is.)
    let default = Belt::default().slots;
    for (slot, default) in belt.slots.iter_mut().zip(default) {
        if !choices.is_empty() && !choices.contains(slot) {
            *slot = default;
        }
    }
    if keys.any_just_pressed([KeyCode::KeyI, KeyCode::Tab]) {
        belt.open = !belt.open;
    }
    if belt.open && keys.just_pressed(KeyCode::Escape) {
        belt.open = false;
    }
    let mut changed = false;
    for (i, key) in DIGITS.iter().enumerate() {
        if !keys.just_pressed(*key) {
            continue;
        }
        if let (true, Some(voxel)) = (belt.open, belt.hovered) {
            belt.slots[i] = voxel;
            changed = true;
        }
        belt.at = i;
    }
    if !belt.open {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if lines.abs() > 0.01 {
            let step = -lines.signum() as i32;
            belt.at = (belt.at as i32 + step).rem_euclid(SLOTS as i32) as usize;
        }
    }
    // The material taken from a voxel with the middle button.
    if let Some(picked) = compas.picked.take()
        && choices.contains(&picked)
    {
        match belt.slots.iter().position(|v| *v == picked) {
            Some(i) => belt.at = i,
            None => {
                let at = belt.at;
                belt.slots[at] = picked;
                changed = true;
            }
        }
    }
    compas.hold(belt.slots[belt.at]);
    if changed {
        keep(&belt);
    }
}

#[derive(Component)]
struct BeltRoot;
/// A slot of the belt.
#[derive(Component)]
struct Slot(usize);
#[derive(Component)]
struct SlotFace(usize);
#[derive(Component)]
struct SlotCode(usize);
/// And its sign.
#[derive(Component)]
struct SlotSign(usize);
/// The name of what is in hand, over the belt.
#[derive(Component)]
struct InHand;
#[derive(Component)]
struct InHandGroup;
/// What follows the mouse while a material is dragged.
#[derive(Component)]
struct Ghost;

fn spawn_belt(mut commands: Commands) {
    commands
        .spawn((
            InGame,
            BeltRoot,
            Visibility::Hidden,
            Pickable::IGNORE,
            GlobalZIndex(5),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(14.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                // (Clear of the round buttons, on a phone.)
                padding: UiRect::right(Val::Px(if crate::touch::on() { 84.0 } else { 0.0 })),
                ..default()
            },
        ))
        .with_children(|root| {
            // What is in hand, and the keys.
            root.spawn((
                Pickable::IGNORE,
                Node {
                    align_items: AlignItems::Baseline,
                    column_gap: Val::Px(9.0),
                    ..default()
                },
            ))
            .with_children(|line| {
                line.spawn((InHand, ui::floating("", 16.0, 700, BRIGHT)));
                line.spawn((InHandGroup, ui::kicker("", WARM)));
            });
            root.spawn((
                Pickable::IGNORE,
                Node {
                    align_items: AlignItems::End,
                    column_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: ui::corners(12.0),
                    ..default()
                },
                ui::veil(ACCENT),
            ))
            .with_children(|bar| {
                for i in 0..SLOTS {
                    bar.spawn(slot(i));
                }
                // (On a phone, a round button opens them all.)
                if crate::touch::on() {
                    return;
                }
                bar.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        row_gap: Val::Px(3.0),
                        margin: UiRect::left(Val::Px(6.0)),
                        height: Val::Px(52.0),
                        ..default()
                    },
                    children![
                        ui::small_key("I"),
                        ui::label(t("all", "tout"), 10.5, 600, SOFT),
                    ],
                ));
            });
        });
    commands.spawn((
        InGame,
        Ghost,
        Visibility::Hidden,
        Pickable::IGNORE,
        GlobalZIndex(30),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(40.0),
            height: Val::Px(40.0),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            ..default()
        },
        BorderColor::all(BRIGHT),
        BackgroundColor(Color::WHITE),
    ));
}

fn slot(i: usize) -> impl Bundle {
    (
        Slot(i),
        Button,
        Node {
            width: Val::Px(52.0),
            height: Val::Px(52.0),
            padding: UiRect::all(Val::Px(6.0)),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(9.0)),
            ..default()
        },
        BackgroundColor(ui::WELL),
        BorderColor::all(SOFT.with_alpha(0.25)),
        children![
            (
                SlotFace(i),
                Pickable::IGNORE,
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)),
                BoxShadow::default(),
                children![
                    (
                        SlotCode(i),
                        Pickable::IGNORE,
                        word_place(),
                        ui::label("", 7.5, 800, BRIGHT)
                    ),
                    (SlotSign(i), sign()),
                ],
            ),
            (
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(4.0),
                    top: Val::Px(1.0),
                    ..default()
                },
                ui::floating((i + 1).to_string(), 11.0, 700, BRIGHT),
            ),
        ],
    )
}

/// Where an active block's word goes on its tile: at the bottom, under its sign.
fn word_place() -> Node {
    Node {
        position_type: PositionType::Absolute,
        bottom: Val::Px(1.0),
        ..default()
    }
}

/// An active block's sign, over its tile; nothing on the others.
fn sign() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        ImageNode {
            color: Color::NONE,
            ..default()
        },
    )
}

/// Puts a material's sign over its tile, if it has one.
fn dress_sign(grid: &Grid, icons: &Icons, voxel: Voxel, image: &mut Mut<ImageNode>) {
    let (icon, tint) = match look(grid, voxel).code {
        Some((kind, tint)) => (icons.get(Icon::Gate(kind)), tint),
        None => (default(), Color::NONE),
    };
    if image.color != tint || image.image != icon {
        image.image = icon;
        image.color = tint;
    }
}

/// Puts a material's look on a face: its colour, its glow, its word.
fn dress(
    grid: &Grid,
    voxel: Voxel,
    fill: &mut BackgroundColor,
    shadow: Option<&mut BoxShadow>,
    text: Option<(&mut Text, &mut TextColor)>,
) {
    let look = look(grid, voxel);
    if fill.0 != look.fill {
        fill.0 = look.fill;
    }
    if let Some(shadow) = shadow {
        let wanted = match look.glow {
            Some(glow) => BoxShadow::new(glow, Val::ZERO, Val::ZERO, Val::Px(1.0), Val::Px(9.0)),
            None => BoxShadow::default(),
        };
        if *shadow != wanted {
            *shadow = wanted;
        }
    }
    if let Some((text, color)) = text {
        let (words, tint) = look
            .code
            .map_or(("", BRIGHT), |(kind, tint)| (code(kind), tint));
        if text.0 != words {
            text.0 = words.to_string();
        }
        if color.0 != tint {
            color.0 = tint;
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show_belt(
    compas: Option<Res<Compas>>,
    belt: Res<Belt>,
    bodies: Query<&VoxelBody, With<Insides>>,
    mut roots: Query<&mut Visibility, (With<BeltRoot>, Without<Ghost>)>,
    mut slots: Query<(&Slot, &Interaction, &mut BorderColor, &mut Node)>,
    mut faces: Query<(&SlotFace, &mut BackgroundColor, &mut BoxShadow), Without<Ghost>>,
    mut codes: Query<
        (&SlotCode, &mut Text, &mut TextColor),
        (Without<InHand>, Without<InHandGroup>),
    >,
    icons: Res<Icons>,
    mut signs: Query<(&SlotSign, &mut ImageNode)>,
    mut in_hand: Query<&mut Text, (With<InHand>, Without<SlotCode>, Without<InHandGroup>)>,
    mut in_hand_group: Query<&mut Text, (With<InHandGroup>, Without<SlotCode>, Without<InHand>)>,
) {
    let active = compas.is_some_and(|c| c.active);
    for mut seen in &mut roots {
        seen.set_if_neq(ui::shown(active));
    }
    let Ok(body) = bodies.single() else {
        return;
    };
    if !active {
        return;
    }
    for (slot, interaction, mut border, mut node) in &mut slots {
        let here = slot.0 == belt.at;
        border.set_if_neq(BorderColor::all(match (here, *interaction) {
            (true, _) => ACCENT,
            (false, Interaction::None) => SOFT.with_alpha(0.25),
            (false, _) => SOFT.with_alpha(0.7),
        }));
        // The slot in hand stands up a little.
        let lift = Val::Px(if here { 8.0 } else { 0.0 });
        if node.margin.bottom != lift {
            node.margin.bottom = lift;
        }
    }
    for (face, mut fill, mut shadow) in &mut faces {
        dress(
            &body.grid,
            belt.slots[face.0],
            &mut fill,
            Some(&mut shadow),
            None,
        );
    }
    for (code, mut text, mut color) in &mut codes {
        let mut fill = BackgroundColor(Color::NONE);
        dress(
            &body.grid,
            belt.slots[code.0],
            &mut fill,
            None,
            Some((&mut text, &mut color)),
        );
    }
    for (sign, mut image) in &mut signs {
        dress_sign(&body.grid, &icons, belt.slots[sign.0], &mut image);
    }
    let (name, group) = name_of(belt.slots[belt.at]);
    for mut text in &mut in_hand {
        ui::set_text(&mut text, &name);
    }
    for mut text in &mut in_hand_group {
        ui::set_text(&mut text, group.name().to_uppercase());
    }
}

// ---- The catalogue ----

#[derive(Component)]
struct CatalogueRoot;
/// The tiles' place.
#[derive(Component)]
struct Tiles;
/// A material of the catalogue.
#[derive(Component)]
struct Tile(Voxel);
/// A family's tab (`None`: all of them).
#[derive(Component)]
struct Tab(Option<Group>);
#[derive(Component)]
struct Search;
#[derive(Component)]
struct TileFace;

const TILE: f32 = 82.0;

fn spawn_catalogue(mut commands: Commands, icons: Res<Icons>) {
    commands
        .spawn((
            InGame,
            CatalogueRoot,
            Visibility::Hidden,
            Interaction::default(),
            GlobalZIndex(6),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                margin: UiRect::left(Val::Px(-410.0)),
                bottom: Val::Px(122.0),
                width: Val::Px(820.0),
                height: Val::Px(470.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                ..ui::panel(UiRect::all(Val::Px(14.0)))
            },
            ui::paper(ACCENT),
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    ..default()
                })
                .with_children(|top| {
                    top.spawn(ui::icon(&icons, Icon::Build, 24.0, WARM));
                    top.spawn(ui::label(t("Materials", "Matières"), 21.0, 700, BRIGHT));
                    top.spawn(Node {
                        width: Val::Px(6.0),
                        ..default()
                    });
                    top.spawn((
                        Search,
                        field(t("Search…", "Rechercher…"), Val::Px(240.0)),
                    ));
                    top.spawn((
                        Node {
                            margin: UiRect::left(Val::Auto),
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(6.0),
                            ..default()
                        },
                        children![
                            ui::label(t("close", "fermer"), 13.0, 500, SOFT),
                            ui::key("I"),
                        ],
                    ));
                });
            panel
                .spawn(Node {
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    column_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|body| {
                    body.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(3.0),
                        width: Val::Px(140.0),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|tabs| {
                        tabs.spawn(tab(None));
                        // (The others are seen among all of them.)
                        for group in GROUPS.into_iter().filter(|g| *g != Group::Other) {
                            tabs.spawn(tab(Some(group)));
                        }
                    });
                    body.spawn((
                        Tiles,
                        Node {
                            flex_grow: 1.0,
                            flex_wrap: FlexWrap::Wrap,
                            align_content: AlignContent::FlexStart,
                            column_gap: Val::Px(8.0),
                            row_gap: Val::Px(8.0),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                        ScrollPosition::default(),
                    ));
                });
            panel.spawn(ui::label(
                t(
                    "Click: into the slot in hand  ·  mouse over and 1–9: into that slot  ·  or drag it onto the belt",
                    "Clic : dans l'emplacement en main  ·  souris dessus et 1–9 : dans cet emplacement  ·  ou glisser sur la barre",
                ),
                12.0,
                500,
                SOFT,
            ));
        });
}

fn tab(group: Option<Group>) -> impl Bundle {
    (
        Tab(group),
        Button,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
            border: UiRect::left(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![(
            Pickable::IGNORE,
            ui::label(
                group.map_or(t("All", "Tout"), Group::name),
                14.0,
                600,
                BRIGHT
            )
        )],
    )
}

fn tile(voxel: Voxel) -> impl Bundle {
    let (name, _) = name_of(voxel);
    (
        Tile(voxel),
        Button,
        Node {
            width: Val::Px(TILE),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(4.0),
            padding: UiRect::all(Val::Px(5.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        BorderColor::all(Color::NONE),
        children![
            (
                TileFace,
                Pickable::IGNORE,
                Node {
                    width: Val::Px(48.0),
                    height: Val::Px(48.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)),
                BoxShadow::default(),
                children![
                    (
                        Pickable::IGNORE,
                        word_place(),
                        ui::label("", 8.5, 800, BRIGHT)
                    ),
                    sign(),
                ],
            ),
            (
                Pickable::IGNORE,
                ui::label(name, 11.0, 600, BRIGHT),
                TextLayout {
                    justify: Justify::Center,
                    ..default()
                },
            ),
        ],
    )
}

/// The tiles, made again when the family or the search changes; the tabs and the tiles lit.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fill_catalogue(
    mut commands: Commands,
    mut belt: ResMut<Belt>,
    bodies: Query<&VoxelBody, With<Insides>>,
    search: Query<&Field, With<Search>>,
    places: Query<Entity, With<Tiles>>,
    tabs: Query<(&Tab, &Interaction, &mut BackgroundColor, &mut BorderColor), Without<Tile>>,
    tiles: Query<(
        &Tile,
        &Interaction,
        &Children,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut faces: Query<
        (&mut BackgroundColor, &mut BoxShadow, &Children),
        (With<TileFace>, Without<Tile>, Without<Tab>),
    >,
    mut codes: Query<(&mut Text, &mut TextColor)>,
    icons: Res<Icons>,
    mut signs: Query<&mut ImageNode, Without<SlotSign>>,
) {
    if !belt.open {
        belt.hovered = None;
        return;
    }
    let (Ok(body), Ok(place)) = (bodies.single(), places.single()) else {
        return;
    };
    let mut tabs = tabs;
    for (tab, interaction, mut fill, mut edge) in &mut tabs {
        if *interaction == Interaction::Pressed {
            belt.group = tab.0;
        }
        let on = tab.0 == belt.group;
        fill.set_if_neq(BackgroundColor(if on {
            ACCENT.with_alpha(0.22)
        } else if *interaction == Interaction::Hovered {
            ui::FAINT
        } else {
            Color::NONE
        }));
        edge.set_if_neq(BorderColor::all(if on { ACCENT } else { Color::NONE }));
    }
    let searched = search.single().map(|f| f.text.clone()).unwrap_or_default();
    let wanted = (belt.group, searched.clone());
    if belt.made.as_ref() != Some(&wanted) {
        belt.made = Some(wanted);
        commands.entity(place).despawn_related::<Children>();
        let shown = crate::logic::choices(&body.grid).into_iter().filter(|v| {
            let (name, group) = name_of(*v);
            belt.group.is_none_or(|g| g == group) && matches(&name, &searched)
        });
        commands.entity(place).with_children(|tiles| {
            for voxel in shown {
                tiles.spawn(tile(voxel));
            }
        });
        return;
    }
    let mut tiles = tiles;
    let mut hovered = None;
    for (tile, interaction, children, mut fill, mut edge) in &mut tiles {
        if *interaction != Interaction::None {
            hovered = Some(tile.0);
        }
        let held = belt.slots[belt.at] == tile.0;
        fill.set_if_neq(BackgroundColor(match *interaction {
            Interaction::None => Color::NONE,
            _ => ui::FAINT,
        }));
        edge.set_if_neq(BorderColor::all(if held {
            ACCENT
        } else if *interaction != Interaction::None {
            SOFT.with_alpha(0.5)
        } else {
            Color::NONE
        }));
        for child in children.iter() {
            let Ok((mut face, mut shadow, inside)) = faces.get_mut(child) else {
                continue;
            };
            if let Some(mut image) = inside.get(1).and_then(|c| signs.get_mut(*c).ok()) {
                dress_sign(&body.grid, &icons, tile.0, &mut image);
            }
            let text = inside.first().and_then(|c| codes.get_mut(*c).ok());
            match text {
                Some((mut text, mut color)) => dress(
                    &body.grid,
                    tile.0,
                    &mut face,
                    Some(&mut shadow),
                    Some((&mut text, &mut color)),
                ),
                None => dress(&body.grid, tile.0, &mut face, Some(&mut shadow), None),
            }
        }
    }
    belt.hovered = hovered;
}

/// Clicks on the tiles and the slots, and materials dragged onto the belt.
#[allow(clippy::too_many_arguments)]
fn drag(
    mut pressed: MessageReader<Pointer<Press>>,
    mut released: MessageReader<Pointer<Release>>,
    mut started: MessageReader<Pointer<DragStart>>,
    mut moved: MessageReader<Pointer<Drag>>,
    mut dropped: MessageReader<Pointer<DragDrop>>,
    mut ended: MessageReader<Pointer<DragEnd>>,
    mut belt: ResMut<Belt>,
    tiles: Query<&Tile>,
    slots: Query<&Slot>,
    bodies: Query<&VoxelBody, With<Insides>>,
    mut ghost: Query<(&mut Node, &mut Visibility, &mut BackgroundColor), With<Ghost>>,
) {
    let mut changed = false;
    for press in pressed.read() {
        belt.went = 0.0;
        if let Ok(slot) = slots.get(press.entity) {
            belt.at = slot.0;
        }
    }
    for start in started.read() {
        if !belt.open {
            continue;
        }
        if let Ok(tile) = tiles.get(start.entity) {
            belt.dragged = Some((tile.0, None));
        } else if let Ok(slot) = slots.get(start.entity) {
            belt.dragged = Some((belt.slots[slot.0], Some(slot.0)));
        }
    }
    let mut at = None;
    for drag in moved.read() {
        belt.went = belt.went.max(drag.distance.length());
        at = Some(drag.pointer_location.position);
    }
    for drop in dropped.read() {
        let (Ok(slot), Some((voxel, from))) = (slots.get(drop.entity), belt.dragged) else {
            continue;
        };
        // From one slot to another, the two change places.
        if let Some(from) = from {
            belt.slots[from] = belt.slots[slot.0];
        }
        belt.slots[slot.0] = voxel;
        belt.at = slot.0;
        changed = true;
    }
    for release in released.read() {
        // A click on a tile, not a drag.
        if belt.went < 6.0
            && let Ok(tile) = tiles.get(release.entity)
        {
            let here = belt.at;
            belt.slots[here] = tile.0;
            changed = true;
        }
    }
    for _ in ended.read() {
        belt.dragged = None;
    }
    if let Ok((mut node, mut seen, mut fill)) = ghost.single_mut() {
        let dragging = belt.dragged.is_some() && belt.went >= 6.0;
        seen.set_if_neq(ui::shown(dragging));
        if let Some(at) = at {
            node.left = Val::Px(at.x - 20.0);
            node.top = Val::Px(at.y - 20.0);
        }
        if let (Some((voxel, _)), Ok(body)) = (belt.dragged, bodies.single()) {
            fill.set_if_neq(BackgroundColor(look(&body.grid, voxel).fill));
        }
    }
    if changed {
        keep(&belt);
    }
}

fn show_catalogue(belt: Res<Belt>, mut roots: Query<&mut Visibility, With<CatalogueRoot>>) {
    for mut seen in &mut roots {
        seen.set_if_neq(ui::shown(belt.open));
    }
}

/// The wheel goes through the tiles that do not fit.
fn scroll(
    belt: Res<Belt>,
    wheel: Res<AccumulatedMouseScroll>,
    mut tiles: Query<(&mut ScrollPosition, &ComputedNode), With<Tiles>>,
) {
    if !belt.open || wheel.delta.y == 0.0 {
        return;
    }
    for (mut at, node) in &mut tiles {
        let lines = match wheel.unit {
            MouseScrollUnit::Line => wheel.delta.y * 40.0,
            MouseScrollUnit::Pixel => wheel.delta.y,
        };
        let most = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y - lines).clamp(0.0, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::futurist::Paints;
    use mmo_protocol::logic::KINDS;

    #[test]
    fn every_material_has_its_name_where_its_paint_is() {
        let mut grid = Grid::new(0.25);
        let p = Paints::new(&mut grid);
        let named = |v: Voxel| NAMES[v as usize - 1].0;
        assert_eq!(named(p.panel), "White panel");
        assert_eq!(named(p.white), "Matte white");
        assert_eq!(named(p.neon_cyan), "Cyan neon");
        assert_eq!(named(p.glass_cyan), "Cyan glass");
        assert_eq!(named(p.glass_teal), "Teal glass");
        assert_eq!(named(p.chrome), "Chrome");
        assert_eq!(named(p.gunmetal), "Gunmetal");
        assert_eq!(named(p.light), "White light");
        // The lacquers follow.
        assert_eq!(grid.paint_count(), 37);
        let default = Belt::default().slots;
        assert_eq!(
            default[..7],
            [
                p.panel,
                p.white,
                p.chrome,
                p.gunmetal,
                p.neon_cyan,
                p.light,
                p.glass_cyan
            ]
        );
        assert!(KINDS.iter().all(|k| {
            let group = name_of(k.paint()).1;
            group == Group::Logic || group == Group::Autonomy
        }));
    }
}
