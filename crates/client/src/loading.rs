//! The loading screen between EMBARQUER and the deck. The heavy work is done behind it, all at
//! once, rather than in stutters once the player walks: the station is built, its meshes handed
//! to the GPU, then the view turns once around the player so everything that can be seen has its
//! shaders compiled (Bevy compiles a pipeline the first time something needing it is drawn), and
//! the screen waits until no pipeline is left compiling. It then fades out and the player moves.

use crate::lang::t;
use bevy::material::descriptor::PipelineDescriptor;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{ExtractSchedule, MainWorld, RenderApp};
use std::f32::consts::TAU;

use crate::Screen;
use crate::journal::Journal;
use crate::menu::{ACCENT, FAINT};
use crate::player::CameraRig;
use crate::voxel::{MeshBudget, MeshQueue, VoxelBody};

/// Triangles handed to the GPU each frame while loading: nobody is playing, so more than in game,
/// but far from the bursts of millions that made the driver give up the device.
const LOADING_TRIANGLES_PER_FRAME: usize = 100_000;
/// The view's turn around the player, in seconds.
const SWEEP_SECONDS: f32 = 2.4;
/// Frames in a row with nothing left to compile nor to send before the screen goes.
const CALM_FRAMES: u32 = 10;
/// Frames in a row with the same pipelines waiting and no other work, in the browser, before they
/// are left: there a pipeline is compiled within the frame that starts it, so one still waiting
/// lacks a shader Bevy does not load in a browser, and will wait for ever.
const STUCK_FRAMES: u32 = 30;
/// Past this, the screen goes whatever is left: never stuck on a driver that keeps compiling.
const GIVE_UP_SECONDS: f64 = 90.0;
const FADE_SECONDS: f64 = 0.8;
/// Shares of the bar: building, then the turn, then the last pipelines.
const BUILD_SHARE: f32 = 0.7;
const SWEEP_SHARE: f32 = 0.25;

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WaitingPipelines>()
            .add_systems(OnEnter(Screen::Loading), start)
            .add_systems(Update, board.run_if(in_state(Screen::Loading)))
            .add_systems(
                Update,
                (progress, show)
                    .chain()
                    .run_if(in_state(Screen::Playing).and_then(resource_exists::<Loading>)),
            )
            .add_systems(Update, fade_out)
            .add_systems(OnEnter(Screen::Menu), forget);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(ExtractSchedule, count_waiting_pipelines);
        }
    }
}

/// Whether the game is in the player's hands: no loading under way.
pub fn loaded(loading: Option<Res<Loading>>) -> bool {
    loading.is_none()
}

/// When (game clock) the loading screen began to fade: the session's arrival, for whatever starts
/// with it (the journal's notice, the captures).
#[derive(Resource)]
// Only the captures read it, and the browser has none.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct Arrived(pub f64);

/// Pipelines the render world is still compiling, as it last told.
#[derive(Resource, Default)]
struct WaitingPipelines(Vec<String>);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// The station's meshes being made and sent.
    Build,
    /// The view turning around the player, from this yaw and pitch, since then.
    Sweep { yaw: f32, pitch: f32, since: f64 },
    /// Waiting for the last pipelines, calm for so many frames, so many left unchanged for so
    /// many.
    Settle { calm: u32, left: usize, same: u32 },
}

#[derive(Resource)]
pub struct Loading {
    phase: Phase,
    /// The most work seen waiting at once, for the bar's share of it.
    most_work: usize,
    frames: u32,
    started: f64,
}

#[derive(Component)]
struct Screenful;
#[derive(Component)]
struct Bar;
#[derive(Component)]
struct Step;
/// The screen going, since then.
#[derive(Component)]
struct FadingOut(f64);

fn label(text: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(size).with_font_weight(FontWeight(if size > 30.0 {
            800
        } else {
            500
        })),
        TextColor(color),
        TextLayout::justify(Justify::Center),
    )
}

fn start(
    mut commands: Commands,
    time: Res<Time>,
    mut budget: ResMut<MeshBudget>,
    session: Option<Res<crate::Session>>,
) {
    let platform = session.is_some_and(|s| {
        s.welcome
            .place
            .is_some_and(|p| p.frame == mmo_protocol::nav::Frame::platform())
    });
    commands.insert_resource(Loading {
        phase: Phase::Build,
        most_work: 0,
        frames: 0,
        started: time.elapsed_secs_f64(),
    });
    budget.0 = LOADING_TRIANGLES_PER_FRAME;
    commands
        .spawn((
            Screenful,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(14.0),
                padding: UiRect::horizontal(Val::Px(16.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.075, 0.04, 0.085)),
            // Over the game and its HUD.
            GlobalZIndex(20),
        ))
        .with_children(|root| {
            root.spawn(crate::menu::poster(if platform {
                t(
                    "In orbit round TRAPPIST-1 e",
                    "En orbite autour de TRAPPIST-1 e",
                )
            } else {
                t(
                    "Docking at the Eternal Encounter",
                    "Arrimage à l'Éternelle Rencontre",
                )
            }));
            root.spawn((
                Node {
                    width: Val::Px(360.0),
                    max_width: Val::Vw(80.0),
                    height: Val::Px(12.0),
                    ..default()
                },
                BackgroundColor(crate::ui::REST),
            ))
            .with_children(|track| {
                track.spawn((
                    Bar,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::top_right(Val::Px(12.0)),
                        ..default()
                    },
                    BackgroundColor(ACCENT),
                ));
            });
            root.spawn((Step, label("", 14.0, FAINT)));
        });
}

/// On the loading screen for a frame or two, so it is drawn before the station is built.
fn board(mut loading: ResMut<Loading>, mut next: ResMut<NextState<Screen>>) {
    loading.frames += 1;
    if loading.frames >= 2 {
        loading.frames = 0;
        next.set(Screen::Playing);
    }
}

/// The bar's fill, 0 to 1, from the phase, the work left and the turn's progress.
fn fraction(phase: Phase, work: usize, most_work: usize, turned: f32) -> f32 {
    match phase {
        Phase::Build => {
            let built = if most_work == 0 {
                0.0
            } else {
                1.0 - work.min(most_work) as f32 / most_work as f32
            };
            BUILD_SHARE * built
        }
        Phase::Sweep { .. } => BUILD_SHARE + SWEEP_SHARE * turned.clamp(0.0, 1.0),
        Phase::Settle { calm, .. } => {
            BUILD_SHARE
                + SWEEP_SHARE
                + (1.0 - BUILD_SHARE - SWEEP_SHARE) * (calm as f32 / CALM_FRAMES as f32).min(1.0)
        }
    }
}

/// The view during the turn, `t` from 0 to 1: once around, looking up then down on the way, so
/// the sky, the vaults and the deck are all seen.
fn sweep_view(yaw: f32, t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (yaw + TAU * t, 0.55 * (TAU * t).sin() - 0.2)
}

#[allow(clippy::too_many_arguments)]
fn progress(
    mut commands: Commands,
    time: Res<Time>,
    mut loading: ResMut<Loading>,
    mut budget: ResMut<MeshBudget>,
    graphics: Res<crate::graphics::Graphics>,
    queue: Res<MeshQueue>,
    bodies: Query<&VoxelBody>,
    waiting: Res<WaitingPipelines>,
    rig: Option<ResMut<CameraRig>>,
    journal: Option<ResMut<Journal>>,
    screens: Query<Entity, With<Screenful>>,
) {
    let Some(mut rig) = rig else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let work = queue.len() + bodies.iter().map(VoxelBody::dirty_regions).sum::<usize>();
    loading.most_work = loading.most_work.max(work);
    loading.frames += 1;
    let given_up = now - loading.started > GIVE_UP_SECONDS;
    match loading.phase {
        // A frame for the world spawned on entering to be there.
        Phase::Build if work == 0 && loading.frames > 2 => {
            budget.0 = graphics.triangles();
            loading.phase = Phase::Sweep {
                yaw: rig.yaw,
                pitch: rig.pitch,
                since: now,
            };
        }
        Phase::Sweep { yaw, pitch, since } => {
            let t = ((now - since) as f32 / SWEEP_SECONDS).min(1.0);
            (rig.yaw, rig.pitch) = sweep_view(yaw, t);
            if t >= 1.0 {
                (rig.yaw, rig.pitch) = (yaw, pitch);
                loading.phase = Phase::Settle {
                    calm: 0,
                    left: 0,
                    same: 0,
                };
            }
        }
        Phase::Settle { calm, left, same } => {
            let now_left = waiting.0.len();
            loading.phase = Phase::Settle {
                calm: if work == 0 && now_left == 0 {
                    calm + 1
                } else {
                    0
                },
                left: now_left,
                same: if work == 0 && now_left == left {
                    same + 1
                } else {
                    0
                },
            };
        }
        Phase::Build => {}
    }
    let done = matches!(loading.phase, Phase::Settle { calm, .. } if calm >= CALM_FRAMES);
    let stuck = cfg!(target_arch = "wasm32")
        && matches!(loading.phase, Phase::Settle { same, .. } if same >= STUCK_FRAMES);
    if !done && !stuck && !given_up {
        return;
    }
    if !done {
        warn!(
            "loading gave up: {work} meshes and {} pipelines left ({})",
            waiting.0.len(),
            waiting.0.join(", ")
        );
    }
    info!("loaded in {:.1} s", now - loading.started);
    if let Phase::Sweep { yaw, pitch, .. } = loading.phase {
        (rig.yaw, rig.pitch) = (yaw, pitch);
    }
    budget.0 = graphics.triangles();
    commands.remove_resource::<Loading>();
    commands.insert_resource(Arrived(now));
    // The new quest is told once the player can see it.
    if let Some(mut journal) = journal
        && journal.added_at.is_some()
    {
        journal.added_at = Some(now);
    }
    for screen in &screens {
        commands.entity(screen).insert(FadingOut(now));
    }
}

#[allow(clippy::type_complexity)]
fn show(
    loading: Option<Res<Loading>>,
    time: Res<Time>,
    queue: Res<MeshQueue>,
    bodies: Query<&VoxelBody>,
    mut bars: Query<&mut Node, With<Bar>>,
    mut steps: Query<&mut Text, With<Step>>,
) {
    // Gone this frame: the screen is fading.
    let Some(loading) = loading else {
        return;
    };
    let work = queue.len() + bodies.iter().map(VoxelBody::dirty_regions).sum::<usize>();
    let turned = match loading.phase {
        Phase::Sweep { since, .. } => (time.elapsed_secs_f64() - since) as f32 / SWEEP_SECONDS,
        _ => 0.0,
    };
    let fill = fraction(loading.phase, work, loading.most_work, turned);
    for mut bar in &mut bars {
        bar.width = Val::Percent(100.0 * fill);
    }
    let step = match loading.phase {
        Phase::Build => t("Building the station", "Construction de la station"),
        Phase::Sweep { .. } => t("Preparing the shaders", "Préparation des shaders"),
        Phase::Settle { .. } => t("Final preparations", "Derniers préparatifs"),
    };
    for mut text in &mut steps {
        if text.0 != step {
            text.0 = step.to_string();
        }
    }
}

/// The screen fades away, the deck behind it.
fn fade_out(
    mut commands: Commands,
    time: Res<Time>,
    screens: Query<(Entity, &FadingOut, &mut BackgroundColor)>,
    mut texts: Query<&mut TextColor>,
    children: Query<&Children>,
) {
    for (screen, fading, mut background) in screens {
        let alpha = 1.0 - ((time.elapsed_secs_f64() - fading.0) / FADE_SECONDS) as f32;
        if alpha <= 0.0 {
            commands.entity(screen).despawn();
            continue;
        }
        background.0.set_alpha(alpha);
        // The words and the bar go first.
        for child in children.iter_descendants(screen) {
            if let Ok(mut color) = texts.get_mut(child) {
                color.0.set_alpha((2.0 * alpha - 1.0).max(0.0));
            }
        }
    }
}

/// Back on the menu (the connection lost): no loading left behind.
fn forget(
    mut commands: Commands,
    mut budget: ResMut<MeshBudget>,
    graphics: Res<crate::graphics::Graphics>,
    screens: Query<Entity, With<Screenful>>,
) {
    for screen in &screens {
        commands.entity(screen).despawn();
    }
    commands.remove_resource::<Loading>();
    commands.remove_resource::<Arrived>();
    budget.0 = graphics.triangles();
}

fn count_waiting_pipelines(mut main: ResMut<MainWorld>, cache: Res<PipelineCache>) {
    if let Some(mut waiting) = main.get_resource_mut::<WaitingPipelines>() {
        // (In a browser, one of Bevy's compute pipelines waits for ever for a shader that never
        // comes: nothing drawn here needs any.)
        let draws = |id: &usize| {
            !cfg!(target_arch = "wasm32")
                || cache.pipelines().nth(*id).is_none_or(|p| {
                    !matches!(
                        p.descriptor,
                        PipelineDescriptor::ComputePipelineDescriptor(_)
                    )
                })
        };
        let left: Vec<_> = cache.waiting_pipelines().filter(draws).collect();
        if left.is_empty() && waiting.0.is_empty() {
            return;
        }
        waiting.0 = left.into_iter().map(|id| name_of(&cache, id)).collect();
    }
}

/// What a waiting pipeline is for, told when the loading gives up on it.
fn name_of(cache: &PipelineCache, id: usize) -> String {
    match cache.pipelines().nth(id).map(|p| &p.descriptor) {
        Some(PipelineDescriptor::RenderPipelineDescriptor(d)) => d.label.as_deref(),
        Some(PipelineDescriptor::ComputePipelineDescriptor(d)) => d.label.as_deref(),
        None => None,
    }
    .unwrap_or("unnamed")
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_only_fills() {
        let mut last = 0.0;
        for left in (0..=100).rev() {
            let fill = fraction(Phase::Build, left, 100, 0.0);
            assert!(fill >= last);
            last = fill;
        }
        for k in 0..=10 {
            let fill = fraction(
                Phase::Sweep {
                    yaw: 0.0,
                    pitch: 0.0,
                    since: 0.0,
                },
                0,
                100,
                k as f32 / 10.0,
            );
            assert!(fill >= last);
            last = fill;
        }
        for calm in 0..=CALM_FRAMES + 3 {
            let fill = fraction(
                Phase::Settle {
                    calm,
                    left: 0,
                    same: 0,
                },
                0,
                100,
                1.0,
            );
            assert!(fill >= last);
            last = fill;
        }
        assert!((last - 1.0).abs() < 1e-6);
    }

    #[test]
    fn no_work_seen_is_an_empty_bar() {
        assert_eq!(fraction(Phase::Build, 0, 0, 0.0), 0.0);
        // More work than ever seen (it grew since) is not below empty.
        assert_eq!(fraction(Phase::Build, 50, 10, 0.0), 0.0);
    }

    #[test]
    fn the_turn_goes_once_around_and_back_to_its_start() {
        let (yaw, pitch) = sweep_view(0.3, 0.0);
        assert!((yaw - 0.3).abs() < 1e-6);
        let (end, end_pitch) = sweep_view(0.3, 1.0);
        assert!((end - 0.3 - TAU).abs() < 1e-5);
        assert!((end_pitch - pitch).abs() < 1e-5);
        // Up then down, within what the view allows.
        let (_, up) = sweep_view(0.0, 0.25);
        let (_, down) = sweep_view(0.0, 0.75);
        assert!(up > 0.3 && up <= 0.9);
        assert!((-1.3..-0.6).contains(&down));
    }
}
