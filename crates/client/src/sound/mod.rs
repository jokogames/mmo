//! What is heard: the music, what goes on without a break (engines, wind, the station's hum) and
//! what happens once (a step, a click, a landing). The sounds are made by `synth.rs` when the game
//! starts, one at a time in the background; each is heard once it is ready.
//!
//! Nothing else in the game calls for a sound: this listens to what the game shows, and follows. M
//! turns the music off, then everything, then all back on; the choice is kept.

mod synth;

use std::collections::HashMap;

use bevy::audio::{AddAudioSource, AudioSink, AudioSinkPlayback, Volume};
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use mmo_protocol::nav::{AIR_TOP, Frame, Way};

use self::synth::Clip;
use crate::hud::{Toast, Toasts};
use crate::journal::Journal;
use crate::lang::t;
use crate::memory;
use crate::player::{Footing, Player};
use crate::ship::{Helm, Helmed, Ship};
use crate::space::Cosmos;
use crate::travel::{Autopilot, NavPanel, Passage};
use crate::ui::{ACCENT, Icon};
use crate::{Screen, Session};

pub struct SoundPlugin {
    /// Nothing is played, only told on the console: a test run makes no noise.
    pub silent: bool,
}

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        let kept = memory::sound().and_then(|s| s.parse().ok());
        app.add_audio_source::<Clip>()
            .insert_resource(Heard {
                silent: self.silent,
                choice: kept.unwrap_or_default(),
            })
            .init_resource::<Sounds>()
            .add_systems(Update, (make, choose, start_loops, clicks, tidy))
            .add_systems(
                Update,
                (steps, flight, events)
                    .run_if(in_state(Screen::Playing).and_then(crate::loading::loaded)),
            )
            .add_systems(PostUpdate, level);
    }
}

/// What the player wants to hear.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Choice {
    #[default]
    All,
    NoMusic,
    Nothing,
}

impl std::str::FromStr for Choice {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        match s.trim() {
            "all" => Ok(Choice::All),
            "no-music" => Ok(Choice::NoMusic),
            "nothing" => Ok(Choice::Nothing),
            _ => Err(()),
        }
    }
}

#[derive(Resource)]
struct Heard {
    silent: bool,
    choice: Choice,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Sound {
    StepDeck(u8),
    StepGround(u8),
    Landing,
    Click,
    Open,
    Close,
    Chime,
    AutopilotOn,
    AutopilotOff,
    PowerUp,
    PowerDown,
    Touchdown,
    Leap,
    FallBack,
    Portal,
    // Without a break, as loud as the moment asks.
    Engine,
    Fire,
    Rush,
    Wind,
    Station,
    Laser,
    Chords,
    Bells,
    Line,
}

use Sound::*;

/// In the order they are made: what is heard first, first.
const ALL: [Sound; 28] = [
    Click,
    Chords,
    StepDeck(0),
    StepDeck(1),
    StepDeck(2),
    Station,
    Open,
    Close,
    Landing,
    AutopilotOn,
    AutopilotOff,
    Chime,
    PowerUp,
    PowerDown,
    Engine,
    Fire,
    Bells,
    Leap,
    Rush,
    FallBack,
    Portal,
    Wind,
    Touchdown,
    StepGround(0),
    StepGround(1),
    StepGround(2),
    Laser,
    Line,
];

const LOOPS: [Sound; 9] = [
    Engine, Fire, Rush, Wind, Station, Laser, Chords, Bells, Line,
];

impl Sound {
    fn make(self) -> Clip {
        match self {
            StepDeck(k) => synth::step_deck(k.into()),
            StepGround(k) => synth::step_ground(k.into()),
            Landing => synth::landing(),
            Click => synth::click(),
            Open => synth::panel(true),
            Close => synth::panel(false),
            Chime => synth::chime(),
            AutopilotOn => synth::autopilot(true),
            AutopilotOff => synth::autopilot(false),
            PowerUp => synth::power(true),
            PowerDown => synth::power(false),
            Touchdown => synth::touchdown(),
            Leap => synth::leap(),
            FallBack => synth::fall_back(),
            Portal => synth::portal(),
            Engine => synth::engine(),
            Fire => synth::fire(),
            Rush => synth::rush(),
            Wind => synth::wind(),
            Station => synth::station(),
            Laser => synth::laser(),
            Chords => synth::chords(),
            Bells => synth::bells(),
            Line => synth::line(),
        }
    }

    fn music(self) -> bool {
        matches!(self, Chords | Bells | Line)
    }
}

#[derive(Resource, Default)]
struct Sounds {
    ready: HashMap<Sound, Handle<Clip>>,
    making: Option<(Sound, Task<Clip>)>,
    /// How loud each loop is wanted now, and how fast it plays.
    wanted: HashMap<Sound, (f32, f32)>,
}

/// One sound at a time, in the background.
fn make(mut sounds: ResMut<Sounds>, mut clips: ResMut<Assets<Clip>>) {
    if let Some((name, task)) = &mut sounds.making {
        if !task.is_finished() {
            return;
        }
        let name = *name;
        let clip = clips.add(block_on(task));
        sounds.ready.insert(name, clip);
        sounds.making = None;
    }
    if let Some(next) = ALL.iter().find(|n| !sounds.ready.contains_key(n)).copied() {
        let task = AsyncComputeTaskPool::get().spawn(async move { next.make() });
        sounds.making = Some((next, task));
    }
}

/// A sound heard once, since when.
#[derive(Component)]
struct Once(f64);

/// One that goes on, and how loud it is now.
#[derive(Component)]
struct Loop(Sound, f32);

/// What plays a sound once.
#[derive(bevy::ecs::system::SystemParam)]
struct Speaker<'w, 's> {
    commands: Commands<'w, 's>,
    sounds: Res<'w, Sounds>,
    heard: Res<'w, Heard>,
    time: Res<'w, Time>,
}

impl Speaker<'_, '_> {
    fn play(&mut self, name: Sound, loud: f32) {
        if self.heard.silent {
            println!("sound: {name:?} at {loud:.2}");
            return;
        }
        if self.heard.choice == Choice::Nothing {
            return;
        }
        if let Some(clip) = self.sounds.ready.get(&name) {
            self.commands.spawn((
                Once(self.time.elapsed_secs_f64()),
                AudioPlayer(clip.clone()),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(loud)),
            ));
        }
    }
}

/// Where there is nothing to play on, what should have been heard is let go of.
fn tidy(
    mut commands: Commands,
    time: Res<Time>,
    waiting: Query<(Entity, &Once), Without<AudioSink>>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, once) in &waiting {
        if now - once.0 > 2.0 {
            commands.entity(entity).despawn();
        }
    }
}

fn start_loops(
    mut commands: Commands,
    sounds: Res<Sounds>,
    heard: Res<Heard>,
    playing: Query<&Loop>,
) {
    if heard.silent {
        return;
    }
    for name in LOOPS {
        if let Some(clip) = sounds.ready.get(&name)
            && !playing.iter().any(|l| l.0 == name)
        {
            // (The clip itself goes round: it is played once, without an end.)
            commands.spawn((
                Loop(name, 0.0),
                AudioPlayer(clip.clone()),
                PlaybackSettings::ONCE.with_volume(Volume::Linear(0.0)),
            ));
        }
    }
}

/// The loops come and go, never at once.
fn level(
    time: Res<Time>,
    sounds: Res<Sounds>,
    heard: Res<Heard>,
    mut playing: Query<(&mut Loop, &mut AudioSink)>,
) {
    for (mut playing, mut sink) in &mut playing {
        let (loud, speed) = sounds.wanted.get(&playing.0).copied().unwrap_or((0.0, 1.0));
        let muted = match heard.choice {
            Choice::All => false,
            Choice::NoMusic => playing.0.music(),
            Choice::Nothing => true,
        };
        let loud = if muted { 0.0 } else { loud };
        let pace = if playing.0.music() { 0.6 } else { 3.0 };
        let k = 1.0 - (-pace * time.delta_secs()).exp();
        playing.1 += (loud - playing.1) * k;
        // What is not heard costs nothing.
        if playing.1 < 0.002 && loud == 0.0 {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        if sink.is_paused() {
            sink.play();
        }
        sink.set_volume(Volume::Linear(playing.1));
        sink.set_speed(speed);
    }
}

/// M, as it is written on the keyboard.
fn choose(
    keys: Res<ButtonInput<Key>>,
    screen: Res<State<Screen>>,
    mut heard: ResMut<Heard>,
    mut sounds: ResMut<Sounds>,
    toasts: Option<ResMut<Toasts>>,
) {
    // The music is there in the menu already.
    for (name, loud) in [(Chords, 0.3), (Bells, 0.13), (Line, 0.09)] {
        sounds.wanted.entry(name).or_insert((loud, 1.0));
    }
    if *screen.get() != Screen::Playing {
        for name in LOOPS.iter().filter(|n| !n.music()) {
            sounds.wanted.remove(name);
        }
        return;
    }
    let pressed = |m: &str| keys.just_pressed(Key::Character(m.into()));
    if !pressed("m") && !pressed("M") {
        return;
    }
    let (choice, kept, said) = match heard.choice {
        Choice::All => (
            Choice::NoMusic,
            "no-music",
            t("Music off", "Musique coupée"),
        ),
        Choice::NoMusic => (Choice::Nothing, "nothing", t("Sound off", "Son coupé")),
        Choice::Nothing => (
            Choice::All,
            "all",
            t("Sound and music on", "Son et musique activés"),
        ),
    };
    heard.choice = choice;
    memory::keep_sound(kept);
    if let Some(mut toasts) = toasts {
        toasts.say(Toast {
            icon: Icon::Keys,
            kicker: t("SOUND", "SON"),
            title: said.into(),
            color: ACCENT,
        });
    }
}

/// Whatever is pressed.
fn clicks(mut player: Speaker, pressed: Query<&Interaction, Changed<Interaction>>) {
    if pressed.iter().any(|i| *i == Interaction::Pressed) {
        player.play(Click, 0.35);
    }
}

/// The player's own feet: a step every so many metres, on metal or on the ground.
fn steps(
    mut player: Speaker,
    time: Res<Time>,
    players: Query<(&Player, &Footing)>,
    helm: Option<Res<Helm>>,
    mut gone: Local<(f32, u8)>,
    mut fall: Local<f32>,
) {
    let Ok((body, footing)) = players.single() else {
        return;
    };
    if helm.is_some_and(|h| h.ship.is_some()) {
        *fall = 0.0;
        return;
    }
    let outside = footing.frame != Frame::Station;
    if body.grounded && *fall < -3.0 {
        player.play(Landing, (-*fall / 14.0).clamp(0.2, 0.7));
        gone.0 = 0.0;
    }
    *fall = if body.grounded { 0.0 } else { body.velocity.y };
    let speed = body.velocity.xz().length();
    if !body.grounded || speed < 0.5 {
        return;
    }
    gone.0 += speed * time.delta_secs();
    // Longer strides at a run.
    let stride = 0.9 + speed * 0.17;
    if gone.0 > stride {
        gone.0 = 0.0;
        gone.1 = (gone.1 + 1) % 3;
        let loud = 0.14 + (speed * 0.02).min(0.14);
        let step = if outside {
            StepGround(gone.1)
        } else {
            StepDeck(gone.1)
        };
        player.play(step, loud);
    }
}

/// The ship flown, the air outside, the station: how loud each is now. And the music, which leaves
/// more room where there is more to hear.
#[allow(clippy::too_many_arguments)]
fn flight(
    time: Res<Time>,
    session: Res<Session>,
    cosmos: Res<Cosmos>,
    helm: Res<Helm>,
    passage: Res<Passage>,
    flown: Query<&Ship, With<Helmed>>,
    players: Query<&Footing, With<Player>>,
    mut sounds: ResMut<Sounds>,
) {
    let mut want = |name: Sound, loud: f32, speed: f32| {
        sounds.wanted.insert(name, (loud, speed));
    };
    let universe = session.universe_time(&time);
    let ship = flown.single().ok();
    let warp = ship.and_then(|s| s.warp);
    let grounded = |f: Frame| matches!(f, Frame::Ground { .. });
    let landed = ship.is_some_and(|s| s.warp.is_none() && grounded(s.frame));
    let on_world = landed || (ship.is_none() && players.iter().any(|f| grounded(f.frame)));
    let aboard = ship.is_none() && !on_world;

    let speed = helm.velocity.length();
    let cruise = (speed / mmo_protocol::rules::CRUISE_SPEED).min(1.0);
    let fast = ((speed - mmo_protocol::rules::CRUISE_SPEED)
        / (mmo_protocol::rules::MAX_SHIP_SPEED - mmo_protocol::rules::CRUISE_SPEED))
        .clamp(0.0, 1.0);
    // Down through the air, or up: the nearer the ground, the thicker it is.
    let air = warp
        .and_then(|w| cosmos.nav.altitude(&w, universe))
        .map_or(0.0, |high| {
            let depth = (1.0 - high / AIR_TOP).clamp(0.0, 1.0) as f32;
            depth * depth * (0.35 + 0.65 * ((high as f32) / 3_000.0).clamp(0.0, 1.0))
        });
    let boosted = warp.is_some_and(|w| w.way == Way::Boost);
    let on_rails = warp.is_some() && !boosted;
    match ship {
        None => {
            want(Engine, 0.0, 1.0);
            want(Fire, 0.0, 1.0);
        }
        Some(_) if landed => {
            want(Engine, 0.1, 0.8);
            want(Fire, 0.0, 1.0);
        }
        Some(_) if on_rails => {
            want(Engine, 0.34, 1.1);
            want(Fire, 0.1 + 0.3 * air, 0.9);
        }
        Some(_) => {
            want(
                Engine,
                0.16 + 0.2 * cruise,
                0.85 + 0.3 * cruise + 0.35 * fast,
            );
            want(Fire, 0.04 * cruise + 0.3 * fast, 0.9 + 0.3 * fast);
        }
    }
    let rushing = boosted || passage.in_tunnel(time.elapsed_secs_f64());
    want(Rush, if rushing { 0.5 } else { 0.0 }, 1.0);
    let wind = if on_world { 0.3 } else { 0.75 * air };
    want(Wind, wind, 1.0 + 0.5 * air);
    want(Station, if aboard { 0.14 } else { 0.0 }, 1.0);
    want(Laser, if helm.mining { 0.3 } else { 0.0 }, 1.0);
    let room = if rushing || on_rails { 0.65 } else { 1.0 };
    want(Chords, 0.3 * room, 1.0);
    // On a world, the bells are nearly alone.
    want(Bells, if on_world { 0.2 } else { 0.13 * room }, 1.0);
    want(Line, if aboard { 0.05 } else { 0.1 * room }, 1.0);
}

/// What was so at the last frame.
#[derive(Default)]
struct Before {
    panels: [bool; 2],
    done: Option<f64>,
    engaged: bool,
    flying: bool,
    warp: Option<Way>,
    tunnel: bool,
    hold: u32,
    started: bool,
}

/// What happens once.
#[allow(clippy::too_many_arguments)]
fn events(
    mut player: Speaker,
    journal: Option<Res<Journal>>,
    panel: Res<NavPanel>,
    autopilot: Res<Autopilot>,
    passage: Res<Passage>,
    helm: Res<Helm>,
    flown: Query<&Ship, With<Helmed>>,
    mut before: Local<Before>,
) {
    let now = player.time.elapsed_secs_f64();
    let ship = flown.single().ok();
    let is = Before {
        panels: [panel.open, journal.as_ref().is_some_and(|j| j.open)],
        done: journal.and_then(|j| j.done_at).map(|(at, _)| at),
        engaged: autopilot.engaged(),
        flying: helm.ship.is_some(),
        warp: ship.and_then(|s| s.warp).map(|w| w.way),
        tunnel: passage.in_tunnel(now),
        hold: ship.map_or(0, |s| s.hold),
        started: true,
    };
    let was = std::mem::replace(&mut *before, is);
    let is = &*before;
    if !was.started {
        return;
    }
    for (was, is) in was.panels.into_iter().zip(is.panels) {
        if was != is {
            player.play(if is { Open } else { Close }, 0.4);
        }
    }
    if is.done != was.done && is.done.is_some() {
        player.play(Chime, 0.6);
    }
    if is.engaged != was.engaged {
        let arrived = !is.engaged && autopilot.notice.is_some() && !is.flying;
        player.play(
            match (is.engaged, arrived) {
                (true, _) => AutopilotOn,
                (false, true) => Chime,
                (false, false) => AutopilotOff,
            },
            0.4,
        );
    }
    if is.flying != was.flying {
        player.play(if is.flying { PowerUp } else { PowerDown }, 0.5);
    }
    if is.warp != was.warp {
        match (was.warp, is.warp) {
            (_, Some(Way::Boost)) => player.play(Leap, 0.75),
            (_, Some(Way::Climb { .. })) => player.play(PowerUp, 0.7),
            (Some(Way::Boost), None) => player.play(FallBack, 0.6),
            (Some(Way::Land { .. }), None) => player.play(Touchdown, 0.8),
            _ => {}
        }
    }
    if is.tunnel && !was.tunnel {
        player.play(Portal, 0.8);
    } else if was.tunnel && !is.tunnel {
        player.play(FallBack, 0.5);
    }
    // The hold unloaded.
    if was.hold > 0 && is.hold == 0 && is.flying && was.flying {
        player.play(Chime, 0.5);
    }
}
