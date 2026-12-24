//! Playing with one's fingers, on a phone or a tablet: a stick that comes under the left thumb
//! wherever it lands, the view turned by the right one, and round buttons for what can be done
//! here and now, no others.
//!
//! The fingers are turned into what the rest of the game already hears: keys, the buttons and the
//! motion of a mouse. The interface's own buttons are pressed on letting go, so that a list can be
//! dragged by its rows; and by any finger, not only the first (Bevy's own way).

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input::touch::Touches;
use bevy::prelude::*;
use bevy::ui::{FocusPolicy, UiStack, UiSystems};
use bevy::window::PrimaryWindow;
use mmo_protocol::nav::Frame;

use crate::compas::Compas;
use crate::context::Context;
use crate::graphics::Graphics;
use crate::lang::t;
use crate::player::Mouse;
use crate::ship::{Helm, Helmed, Ship};
use crate::typing::Typing;
use crate::ui::{self, ACCENT, BRIGHT, GO, INK, QUIET, WARM};
use crate::{InGame, Screen};

pub struct TouchPlugin {
    /// `--touch`: as if on a phone, to try it on a computer.
    pub given: bool,
}

impl Plugin for TouchPlugin {
    fn build(&self, app: &mut App) {
        ON.store(self.given || a_phone(), Ordering::Relaxed);
        app.init_resource::<Thumbs>()
            .add_systems(PreUpdate, fingers.after(UiSystems::Focus))
            .add_systems(OnEnter(Screen::Playing), spawn_pads)
            .add_systems(OnExit(Screen::Playing), let_go)
            .add_systems(
                Update,
                (offer, draw_stick).run_if(in_state(Screen::Playing)),
            )
            .add_systems(Update, write.run_if(on))
            .add_systems(PostUpdate, hide_caps);
    }
}

static ON: AtomicBool = AtomicBool::new(false);

/// Whether the game is played with the fingers: from the start on a phone, else from the first
/// touch until a key is pressed.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether what it runs on has no finer pointer than a finger.
pub fn a_phone() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let is = |query: &str| {
            web_sys::window()
                .and_then(|w| w.match_media(query).ok().flatten())
                .is_some_and(|m| m.matches())
        };
        is("(pointer: coarse)") && !is("(any-pointer: fine)")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg!(target_os = "android")
    }
}

/// What the thumbs ask, read by what walks and flies.
#[derive(Resource, Default)]
pub struct Thumbs {
    /// The stick: x to the right, y forward, one at its rim.
    pub stick: Vec2,
    fingers: Vec<Finger>,
    /// Held by the stick or a pad; pressed for one frame only.
    held: Vec<Press>,
    once: Vec<Press>,
    /// Pressed on the interface last frame.
    pressed: Vec<Entity>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    Key(KeyCode),
    Mouse(MouseButton),
}

struct Finger {
    id: u64,
    does: Role,
    from: Vec2,
    /// Where it was last frame. (Bevy keeps telling the last move of a finger that stays still.)
    last: Vec2,
    /// How far it went from where it landed, at most.
    strayed: f32,
    since: f32,
}

#[derive(Debug)]
enum Role {
    Stick,
    Look,
    Pad(Press),
    Interface(Vec<Entity>),
}

/// The stick's reach, in the window's logical pixels; beyond this share of it, one runs.
const REACH: f32 = 58.0;
const RUNS: f32 = 0.92;
/// A finger that stayed within this pressed what it is on; one that went further dragged it.
const STILL: f32 = 11.0;
/// How much the view turns for a finger, against a mouse.
const LOOK: f32 = 2.4;
/// Turning a ship: held aside this far, it turns at most this fast, radians a second.
const DEFLECT: f32 = 110.0;
const TURN: f32 = 1.15;

/// How far the stick is pushed, without the middle, where a thumb rests.
fn pushed(off: Vec2) -> Vec2 {
    let far = off.length() / REACH;
    if far < 0.14 {
        return Vec2::ZERO;
    }
    let share = ((far - 0.14) / 0.86).min(1.0);
    Vec2::new(off.x, -off.y).normalize_or_zero() * share
}

/// How fast a ship turns for a finger held aside: gently near the middle.
fn deflected(off: Vec2) -> Vec2 {
    let far = (off.length() / DEFLECT).min(1.0);
    if far < 0.08 {
        return Vec2::ZERO;
    }
    off.normalize_or_zero() * far.powf(1.6) * TURN
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fingers(
    time: Res<Time>,
    touches: Res<Touches>,
    (windows, screen): (Query<&Window, With<PrimaryWindow>>, Res<State<Screen>>),
    stack: Res<UiStack>,
    typing: Res<Typing>,
    graphics: Res<Graphics>,
    (mouse, helm, compas): (Res<Mouse>, Option<Res<Helm>>, Option<Res<Compas>>),
    mut typed: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut thumbs: ResMut<Thumbs>,
    mut context: ResMut<Context>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    (nodes, clips, parents, pads): (
        Query<(
            &ComputedNode,
            &UiGlobalTransform,
            &InheritedVisibility,
            Option<&FocusPolicy>,
            Has<Interaction>,
        )>,
        Query<(&ComputedNode, &UiGlobalTransform, &Node)>,
        Query<&ChildOf, Without<bevy::ui::OverrideClip>>,
        Query<(
            &Pad,
            &ComputedNode,
            &UiGlobalTransform,
            &InheritedVisibility,
        )>,
    ),
    mut interactions: Query<(Entity, &mut Interaction)>,
) {
    if touches.any_just_pressed() {
        ON.store(true, Ordering::Relaxed);
    } else if typed.read().count() > 0 && !a_phone() && touches.iter().next().is_none() {
        ON.store(false, Ordering::Relaxed);
    }
    let thumbs = &mut *thumbs;
    for press in thumbs.once.drain(..) {
        let_up(press, &mut keys, &mut buttons);
    }
    let Ok(window) = windows.single() else {
        return;
    };
    if !on() {
        if !thumbs.held.is_empty() || !thumbs.fingers.is_empty() {
            for press in thumbs.held.drain(..) {
                let_up(press, &mut keys, &mut buttons);
            }
            thumbs.fingers.clear();
            thumbs.stick = Vec2::ZERO;
        }
        return;
    }
    let playing = *screen.get() == Screen::Playing;
    let building = compas.is_some_and(|c| c.active);
    let flying = helm.is_some_and(|h| h.ship.is_some());

    // What each new finger lands on: a pad, the interface, else the world.
    let factor = window.scale_factor();
    let under = |at: Vec2| -> Vec<Entity> {
        let at = at * factor;
        let mut found = Vec::new();
        for entity in stack.uinodes.iter().rev() {
            let Ok((node, place, seen, policy, answers)) = nodes.get(*entity) else {
                continue;
            };
            if !seen.get()
                || !node.contains_point(*place, at)
                || !bevy::ui::clip_check_recursive(at, *entity, &clips, &parents)
            {
                continue;
            }
            if answers {
                found.push(*entity);
            }
            if policy.is_none_or(|p| *p == FocusPolicy::Block) {
                break;
            }
        }
        found
    };
    for touch in touches.iter_just_pressed() {
        let at = touch.position();
        let pad = pads.iter().find(|(_, node, place, seen)| {
            let around = node.size().x / 2.0 + 6.0 * factor;
            seen.get() && place.translation.distance(at * factor) < around
        });
        let taken = |role: fn(&Role) -> bool| thumbs.fingers.iter().any(|f| role(&f.does));
        let does = if let Some((pad, ..)) = pad {
            Role::Pad(pad.does.press())
        } else {
            let hits = under(at);
            if !hits.is_empty() || !playing {
                Role::Interface(hits)
            } else if at.x < window.width() * 0.42 && !taken(|r| matches!(r, Role::Stick)) {
                Role::Stick
            } else {
                Role::Look
            }
        };
        if let Role::Pad(press) = does {
            push(press, &mut keys, &mut buttons);
        }
        thumbs.fingers.push(Finger {
            id: touch.id(),
            does,
            from: at,
            last: at,
            strayed: 0.0,
            since: time.elapsed_secs(),
        });
    }

    // What they do while they are down.
    let dt = time.delta_secs().clamp(0.001, 0.05);
    let mut hovered: Vec<Entity> = Vec::new();
    let mut pressed: Vec<Entity> = Vec::new();
    let mut held: Vec<Press> = Vec::new();
    thumbs.stick = Vec2::ZERO;
    let mut fingers = std::mem::take(&mut thumbs.fingers);
    fingers.retain_mut(|finger| {
        let ended = touches
            .get_released(finger.id)
            .or_else(|| {
                // (Pressed and let go of within a frame.)
                touches.iter_just_released().find(|t| t.id() == finger.id)
            })
            .copied();
        let Some(touch) = touches.get_pressed(finger.id).copied().or(ended) else {
            // Taken by the system: nothing was meant.
            return false;
        };
        let off = touch.position() - finger.from;
        let moved = touch.position() - std::mem::replace(&mut finger.last, touch.position());
        finger.strayed = finger.strayed.max(off.length());
        let quick = finger.strayed < STILL && time.elapsed_secs() - finger.since < 0.45;
        match &finger.does {
            Role::Stick => {
                thumbs.stick = pushed(off);
                if thumbs.stick.length() > RUNS {
                    held.push(Press::Key(KeyCode::ShiftLeft));
                }
                for (key, share) in [
                    (KeyCode::KeyW, thumbs.stick.y),
                    (KeyCode::KeyS, -thumbs.stick.y),
                    (KeyCode::KeyD, thumbs.stick.x),
                    (KeyCode::KeyA, -thumbs.stick.x),
                ] {
                    if share > 0.3 {
                        held.push(Press::Key(key));
                    }
                }
            }
            Role::Look if flying => {
                let turns = deflected(off) * dt;
                motion.delta += turns / (crate::ship::MOUSE * graphics.mouse().abs());
            }
            Role::Look => motion.delta += moved * LOOK,
            Role::Pad(press) => {
                if ended.is_none() {
                    held.push(*press);
                }
            }
            Role::Interface(hits) => {
                if finger.strayed >= STILL {
                    let moved = moved.y;
                    if moved != 0.0 {
                        scroll.unit = MouseScrollUnit::Pixel;
                        scroll.delta.y += moved;
                    }
                }
                hovered.extend(hits.iter().copied());
                if ended.is_some() && finger.strayed < STILL {
                    pressed.extend(hits.iter().copied());
                }
            }
        }
        // A tap on the world: what is there; or it closes what is open over it.
        let on_world = matches!(finger.does, Role::Look | Role::Stick);
        if ended.is_some() && on_world && quick && playing {
            if mouse.open {
                thumbs.once.push(Press::Mouse(MouseButton::Left));
            } else if !building {
                context.asked = Some(finger.from);
            }
        }
        ended.is_none()
    });
    thumbs.fingers = fingers;

    // Keys: only those this let go of or took.
    if typing.0.is_some() {
        held.clear();
        thumbs.stick = Vec2::ZERO;
    }
    for press in std::mem::take(&mut thumbs.held) {
        if !held.contains(&press) {
            let_up(press, &mut keys, &mut buttons);
        }
    }
    for press in held.iter().chain(&thumbs.once) {
        push(*press, &mut keys, &mut buttons);
    }
    thumbs.held = held;

    // The interface: what is under a finger is lit, what it let go of is pressed, for a frame.
    if touches.iter().next().is_some()
        || !pressed.is_empty()
        || !hovered.is_empty()
        || !thumbs.pressed.is_empty()
        || window.cursor_position().is_none()
    {
        for (entity, mut interaction) in &mut interactions {
            let wanted = if pressed.contains(&entity) {
                Interaction::Pressed
            } else if hovered.contains(&entity) {
                Interaction::Hovered
            } else {
                Interaction::None
            };
            interaction.set_if_neq(wanted);
        }
        // (What hears clicks as a mouse's does: the fields one types in.)
        if !pressed.is_empty() {
            thumbs.once.push(Press::Mouse(MouseButton::Left));
            push(Press::Mouse(MouseButton::Left), &mut keys, &mut buttons);
        }
        thumbs.pressed = pressed;
    }
}

fn push(press: Press, keys: &mut ButtonInput<KeyCode>, buttons: &mut ButtonInput<MouseButton>) {
    match press {
        Press::Key(key) => keys.press(key),
        Press::Mouse(button) => buttons.press(button),
    }
}

fn let_up(press: Press, keys: &mut ButtonInput<KeyCode>, buttons: &mut ButtonInput<MouseButton>) {
    match press {
        Press::Key(key) => keys.release(key),
        Press::Mouse(button) => buttons.release(button),
    }
}

fn let_go(
    mut thumbs: ResMut<Thumbs>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
) {
    let thumbs = &mut *thumbs;
    for press in thumbs.held.drain(..).chain(thumbs.once.drain(..)) {
        let_up(press, &mut keys, &mut buttons);
    }
    thumbs.fingers.clear();
    thumbs.stick = Vec2::ZERO;
}

/// A field touched has its line written with the phone's own keyboard.
#[allow(clippy::type_complexity)]
fn write(
    touched: Query<
        (Entity, &Interaction),
        (
            Changed<Interaction>,
            Or<(With<crate::menu::NameField>, With<crate::typing::Field>)>,
        ),
    >,
    mut names: Query<&mut bevy::text::EditableText, With<crate::menu::NameField>>,
    mut fields: Query<&mut crate::typing::Field>,
    mut asked: Local<Option<Entity>>,
) {
    use crate::phone;
    for (entity, interaction) in &touched {
        if *interaction != Interaction::Pressed {
            continue;
        }
        *asked = Some(entity);
        if let Ok(name) = names.get(entity) {
            let longest = mmo_protocol::MAX_NAME_CHARS;
            phone::ask(
                t("Your name", "Votre nom"),
                &name.value().to_string(),
                longest,
            );
        } else if let Ok(field) = fields.get(entity) {
            phone::ask(&field.hint, &field.text, crate::typing::LONGEST);
        }
    }
    let Some(entity) = *asked else {
        return;
    };
    let Some(text) = phone::written() else {
        return;
    };
    *asked = None;
    if let Ok(mut name) = names.get_mut(entity) {
        name.queue_edit(bevy::text::TextEdit::SelectAll);
        name.queue_edit(bevy::text::TextEdit::Insert(text.trim().into()));
    } else if let Ok(mut field) = fields.get_mut(entity) {
        field.text = text.trim().chars().take(crate::typing::LONGEST).collect();
    }
}

// ---- The round buttons ----

/// What a pad is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Does {
    Jump,
    Act,
    Build,
    Up,
    Down,
    Laser,
    Stop,
    Leave,
    Wonder,
    Climb,
    Place,
    Take,
    Undo,
    Materials,
    PutAway,
}

impl Does {
    fn press(self) -> Press {
        Press::Key(match self {
            Does::Jump | Does::Up | Does::Climb => KeyCode::Space,
            Does::Act => KeyCode::KeyE,
            Does::Build | Does::PutAway => KeyCode::KeyB,
            Does::Down => KeyCode::KeyC,
            Does::Laser | Does::Take => return Press::Mouse(MouseButton::Left),
            Does::Place => return Press::Mouse(MouseButton::Right),
            Does::Stop => KeyCode::KeyX,
            Does::Leave => KeyCode::KeyF,
            Does::Wonder => KeyCode::KeyG,
            Does::Undo => KeyCode::Backspace,
            Does::Materials => KeyCode::KeyI,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Does::Jump => t("Jump", "Sauter"),
            Does::Act => t("Do it", "Agir"),
            Does::Build => t("Build", "Bâtir"),
            Does::Up => t("Up", "Monter"),
            Does::Down => t("Down", "Descendre"),
            Does::Laser => "Laser",
            Does::Stop => "Stop",
            Does::Leave => t("Get up", "Se lever"),
            Does::Wonder => t("Wonder", "Merveille"),
            Does::Climb => t("Take off", "Décoller"),
            Does::Place => t("Place", "Poser"),
            Does::Take => t("Remove", "Ôter"),
            Does::Undo => t("Undo", "Annuler"),
            Does::Materials => t("Blocks", "Blocs"),
            Does::PutAway => t("Done", "Fini"),
        }
    }

    /// How wide it is, and how far its middle is from the bottom right corner.
    fn place(self) -> (f32, Vec2) {
        let (wide, x, y) = match self {
            Does::Jump | Does::Up | Does::Climb => (76.0, 62.0, 62.0),
            Does::Place => (76.0, 62.0, 142.0),
            Does::Act => (68.0, 146.0, 50.0),
            Does::Build => (52.0, 54.0, 138.0),
            Does::Down => (60.0, 142.0, 48.0),
            Does::Laser => (68.0, 60.0, 144.0),
            Does::Stop => (58.0, 136.0, 120.0),
            Does::Leave => (52.0, 212.0, 42.0),
            Does::Wonder => (52.0, 206.0, 106.0),
            Does::Take => (62.0, 140.0, 120.0),
            Does::Undo => (50.0, 54.0, 218.0),
            Does::Materials => (52.0, 214.0, 100.0),
            Does::PutAway => (52.0, 212.0, 38.0),
        };
        (wide, Vec2::new(x, y))
    }

    fn color(self) -> Color {
        match self {
            Does::Jump | Does::Place | Does::Climb => ACCENT,
            Does::Act => GO,
            Does::Laser | Does::Stop => WARM,
            _ => QUIET,
        }
    }
}

const ALL: [Does; 15] = [
    Does::Jump,
    Does::Act,
    Does::Build,
    Does::Up,
    Does::Down,
    Does::Laser,
    Does::Stop,
    Does::Leave,
    Does::Wonder,
    Does::Climb,
    Does::Place,
    Does::Take,
    Does::Undo,
    Does::Materials,
    Does::PutAway,
];

#[derive(Component)]
struct Pad {
    does: Does,
}

/// How the player is, for what the pads offer.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Now {
    building: bool,
    flying: bool,
    landed: bool,
    warping: bool,
    steered: bool,
    mines: bool,
    /// Something asks for E.
    asks: bool,
    wonders: bool,
}

fn offered(does: Does, now: Now) -> bool {
    let free = now.flying && !now.landed && !now.warping;
    match does {
        Does::Place | Does::Take | Does::Undo | Does::Materials | Does::PutAway => now.building,
        Does::Jump | Does::Build => !now.flying && !now.building,
        Does::Act => now.asks && !now.building && !free,
        Does::Up | Does::Down => free,
        Does::Laser => free && now.mines,
        Does::Stop => now.flying && (now.warping || now.steered),
        Does::Leave => now.flying && !now.warping,
        Does::Wonder => free && now.wonders,
        Does::Climb => now.flying && now.landed && !now.steered,
    }
}

/// The stick's ring, and what is in it.
#[derive(Component)]
struct Ring;
#[derive(Component)]
struct Knob;

const RING: f32 = 118.0;
const KNOB: f32 = 50.0;

fn spawn_pads(mut commands: Commands) {
    for does in ALL {
        let (wide, at) = does.place();
        let color = does.color();
        let ink = if color == QUIET { BRIGHT } else { INK };
        commands.spawn((
            InGame,
            Pad { does },
            Visibility::Hidden,
            GlobalZIndex(3),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(at.x - wide / 2.0),
                bottom: Val::Px(at.y - wide / 2.0),
                width: Val::Px(wide),
                height: Val::Px(wide),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(color.with_alpha(0.8)),
            children![(
                Pickable::IGNORE,
                ui::label(does.name(), if wide > 60.0 { 13.0 } else { 11.0 }, 700, ink),
            )],
        ));
    }
    let round = |wide: f32| Node {
        position_type: PositionType::Absolute,
        width: Val::Px(wide),
        height: Val::Px(wide),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    commands.spawn((
        InGame,
        Ring,
        Visibility::Hidden,
        GlobalZIndex(3),
        Pickable::IGNORE,
        round(RING),
        BackgroundColor(QUIET.with_alpha(0.45)),
    ));
    commands.spawn((
        InGame,
        Knob,
        Visibility::Hidden,
        GlobalZIndex(4),
        Pickable::IGNORE,
        round(KNOB),
        BackgroundColor(BRIGHT.with_alpha(0.8)),
    ));
}

/// Only what can be done here and now.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn offer(
    mouse: Res<Mouse>,
    helm: Res<Helm>,
    compas: Res<Compas>,
    autopilot: Res<crate::travel::Autopilot>,
    contact: Res<crate::contact::Contact>,
    thumbs: Res<Thumbs>,
    flown: Query<(&Ship, &Transform), With<Helmed>>,
    asking: Query<(&ui::Asks, &InheritedVisibility)>,
    mut pads: Query<(&Pad, &mut Visibility, &mut BackgroundColor)>,
) {
    let busy = !on() || mouse.open || contact.open();
    let ship = flown.single().ok();
    let asked = |key: KeyCode| asking.iter().any(|(a, seen)| a.0 == key && seen.get());
    let now = Now {
        building: compas.active,
        flying: helm.ship.is_some(),
        landed: ship.is_some_and(|(s, _)| matches!(s.frame, Frame::Ground { .. })),
        warping: ship.is_some_and(|(s, _)| s.warp.is_some()),
        steered: autopilot.engaged(),
        mines: ship.is_some_and(|(s, at)| crate::ship::may_mine(s.frame, at.translation)),
        asks: asked(KeyCode::KeyE),
        wonders: ship.is_some_and(|(s, _)| {
            s.frame == Frame::Station || crate::sights::sight_of(s.frame).is_some()
        }),
    };
    for (pad, mut seen, mut color) in &mut pads {
        seen.set_if_neq(ui::shown(!busy && offered(pad.does, now)));
        let held = thumbs.held.contains(&pad.does.press());
        color.set_if_neq(BackgroundColor(pad.does.color().with_alpha(if held {
            1.0
        } else {
            0.78
        })));
    }
}

/// The stick where the thumb landed; at rest, faint, where one may land.
#[allow(clippy::type_complexity)]
fn draw_stick(
    thumbs: Res<Thumbs>,
    mouse: Res<Mouse>,
    contact: Res<crate::contact::Contact>,
    scale: Res<UiScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut parts: Query<
        (&mut Node, &mut Visibility, &mut BackgroundColor, Has<Knob>),
        Or<(With<Ring>, With<Knob>)>,
    >,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let held = (thumbs.fingers.iter()).find(|f| matches!(f.does, Role::Stick));
    let rest = Vec2::new(108.0, window.height() / scale.0 - 100.0);
    let middle = held.map_or(rest, |f| f.from / scale.0);
    let out = Vec2::new(thumbs.stick.x, -thumbs.stick.y) * REACH / scale.0;
    let seen = on() && (held.is_some() || !(mouse.open || contact.open()));
    for (mut node, mut visible, mut color, knob) in &mut parts {
        visible.set_if_neq(ui::shown(seen));
        let (wide, at) = if knob {
            (KNOB, middle + out)
        } else {
            (RING, middle)
        };
        let (left, top) = (Val::Px(at.x - wide / 2.0), Val::Px(at.y - wide / 2.0));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
        let strong = match (knob, held.is_some()) {
            (true, true) => ACCENT,
            (true, false) => BRIGHT.with_alpha(0.3),
            (false, true) => QUIET.with_alpha(0.6),
            (false, false) => QUIET.with_alpha(0.3),
        };
        color.set_if_neq(BackgroundColor(strong));
    }
}

/// No key caps where there is no keyboard.
fn hide_caps(mut caps: Query<(&ui::Cap, &mut Node)>, mut was: Local<bool>) {
    let now = on();
    for (cap, mut node) in &mut caps {
        let wanted = if now || cap.0 {
            Display::None
        } else {
            Display::Flex
        };
        if (now || *was) && node.display != wanted {
            node.display = wanted;
        }
    }
    *was = now;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stick_rests_then_walks_then_runs() {
        assert_eq!(pushed(Vec2::new(4.0, 2.0)), Vec2::ZERO);
        let walk = pushed(Vec2::new(0.0, -30.0));
        assert!(walk.y > 0.3 && walk.y < RUNS && walk.x == 0.0);
        assert!(pushed(Vec2::new(200.0, 0.0)).x > RUNS);
    }

    #[test]
    fn no_two_pads_offered_together_overlap() {
        for bits in 0..256u32 {
            let bit = |k: u32| bits >> k & 1 == 1;
            let now = Now {
                building: bit(0),
                flying: bit(1),
                landed: bit(2) && bit(1),
                warping: bit(3) && bit(1) && !bit(2),
                steered: bit(4),
                mines: bit(5),
                asks: bit(6),
                wonders: bit(7),
            };
            if now.building && now.flying {
                continue;
            }
            let shown: Vec<_> = ALL.into_iter().filter(|d| offered(*d, now)).collect();
            for (i, a) in shown.iter().enumerate() {
                let (wide, at) = a.place();
                assert!(at.min_element() >= wide / 2.0 + 10.0, "{a:?} at the edge");
                for b in &shown[..i] {
                    let (other, there) = b.place();
                    let gap = at.distance(there) - (wide + other) / 2.0;
                    assert!(gap >= 4.0, "{a:?} and {b:?}: {gap}, {now:?}");
                }
            }
        }
    }
}
