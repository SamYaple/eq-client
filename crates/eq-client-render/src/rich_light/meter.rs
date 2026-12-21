//! The frame diagnostics (`EQ_FRAME_LOG`, `EQ_FPS`): an on-screen frame
//! meter, and a log of the frame times every five seconds with what Rich
//! Lighting changed around each slow frame, for measuring its cost.

use super::{Carried, Lamp, Parked, RichMaterial, RichState};
use crate::theme;
use bevy::prelude::*;

/// A frame slower than this is a hitch: below 30 a second.
const HITCH: f32 = 1.0 / 30.0;
/// A frame slower than this is logged on its own line.
const SPIKE: f32 = 0.05;

/// The saved option controls the meter; existing environment flags force it on.
/// Only `EQ_FRAME_LOG` enables logging.
pub(super) fn register(app: &mut App) {
    let log = std::env::var_os("EQ_FRAME_LOG").is_some();
    app.insert_resource(ForcedMeter(log || std::env::var_os("EQ_FPS").is_some()))
        .add_systems(Startup, spawn_meter)
        .add_systems(Last, show_meter);
    if log {
        install_log(app);
    }
}

fn install_log(app: &mut App) {
    use crate::frame_trace::{Part, Trace, begin, end};

    app.add_systems(Last, frame_log);
    if app.world().contains_resource::<Trace>() {
        app.add_systems(
            Last,
            (
                begin(Part::Log).before_ignore_deferred(frame_log),
                end(Part::Log).after_ignore_deferred(frame_log),
            ),
        );
    }
}

#[derive(Component)]
struct Meter;

#[derive(Resource)]
struct ForcedMeter(bool);

fn spawn_meter(mut commands: Commands) {
    commands.spawn((
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            top: px(4),
            right: px(8),
            padding: UiRect::axes(px(6), px(2)),
            ..default()
        },
        BackgroundColor(theme::SCRIM),
        // The HUD camera already draws over the world. Stay behind even
        // windows with the default UI order, above the viewport borders.
        GlobalZIndex(-1),
        Pickable::IGNORE,
        bevy::ui::FocusPolicy::Pass,
        theme::text("", theme::Size::Small, theme::INK_BRIGHT),
        Meter,
    ));
}

/// Frame times over a stretch of play.
#[derive(Default)]
struct Span {
    spent: f32,
    worst: f32,
    frames: u32,
    hitches: u32,
}

impl Span {
    fn add(&mut self, delta: f32) {
        self.spent += delta;
        self.worst = self.worst.max(delta);
        self.frames += 1;
        if delta > HITCH {
            self.hitches += 1;
        }
    }

    fn mean(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)] // A frame count.
        let frames = self.frames.max(1) as f32;
        self.spent / frames
    }
}

/// Shows the last second's frame rate, mean and slowest frame, and how
/// many frames took longer than a thirtieth of a second.
fn show_meter(
    time: Res<Time<Real>>,
    state: Res<RichState>,
    options: Res<crate::options::OptionsState>,
    forced: Res<ForcedMeter>,
    mut meter: Query<(&mut Text, &mut Node), With<Meter>>,
    mut span: Local<Span>,
) {
    let shown = forced.0 || options.options.qol.on(eq_client_core::qol::Fix::ShowFps);
    let display = if shown { Display::Flex } else { Display::None };
    for (_, mut node) in &mut meter {
        if node.display != display {
            node.display = display;
        }
    }
    if !shown {
        *span = Span::default();
        return;
    }
    span.add(time.delta_secs());
    if span.spent < 1.0 {
        return;
    }
    let mean = span.mean();
    let line = format!(
        "{:.0} fps  {:.1} ms  worst {:.0} ms  hitches {}{}",
        1.0 / mean,
        mean * 1000.0,
        span.worst * 1000.0,
        span.hitches,
        if state.active() { "  rich" } else { "" },
    );
    for (mut text, _) in &mut meter {
        if text.0 != line {
            text.0.clone_from(&line);
        }
    }
    *span = Span::default();
}

/// What Rich Lighting and the scene changed in one frame.
#[derive(Default, Clone, Copy, Debug)]
#[allow(dead_code)] // Read through Debug, in the log.
struct Changes {
    rich_added: usize,
    rich_modified: usize,
    rich_removed: usize,
    rich_unused: usize,
    plain_modified: usize,
    meshes: usize,
    swapped: usize,
    lamps_toggled: usize,
    carried_changed: usize,
}

#[derive(Default)]
struct Log {
    span: Span,
    spikes: u32,
    /// Mesh and plain material events over the span, which the renderer
    /// uploads again.
    meshes: usize,
    plain: usize,
    last: Changes,
}

/// Logs the frame times every five seconds: the mean, the slowest frame,
/// the hitches, and what Rich Lighting draws. A frame slower than a
/// twentieth of a second gets its own line, with what changed in it and
/// in the frame before, whose work it may be waiting on.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // Bevy system parameters.
fn frame_log(
    time: Res<Time<Real>>,
    state: Res<RichState>,
    (mut materials, mut plain, mut meshes): (
        MessageReader<AssetEvent<RichMaterial>>,
        MessageReader<AssetEvent<StandardMaterial>>,
        MessageReader<AssetEvent<Mesh>>,
    ),
    (twice, lights, entities): (
        Query<
            (),
            (
                With<MeshMaterial3d<RichMaterial>>,
                With<MeshMaterial3d<StandardMaterial>>,
            ),
        >,
        Query<&ViewVisibility, With<PointLight>>,
        Query<()>,
    ),
    swapped: Query<(), Added<Parked>>,
    toggled: Query<(), (With<Lamp>, Changed<Visibility>)>,
    lamps: Query<&Visibility, With<Lamp>>,
    carried: Query<Ref<PointLight>, With<Carried>>,
    drawn: Query<(), With<MeshMaterial3d<RichMaterial>>>,
    mut log: Local<Log>,
) {
    let mut changes = Changes::default();
    for event in materials.read() {
        match event {
            AssetEvent::Added { .. } => changes.rich_added += 1,
            AssetEvent::Modified { .. } => changes.rich_modified += 1,
            AssetEvent::Removed { .. } => changes.rich_removed += 1,
            AssetEvent::Unused { .. } => changes.rich_unused += 1,
            AssetEvent::LoadedWithDependencies { .. } => {}
        }
    }
    let changes = Changes {
        plain_modified: plain
            .read()
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count(),
        meshes: meshes.read().count(),
        swapped: swapped.iter().count(),
        lamps_toggled: toggled.iter().count(),
        carried_changed: carried.iter().filter(Ref::is_changed).count(),
        ..changes
    };
    let delta = time.delta_secs();
    if delta > SPIKE {
        log.spikes += 1;
        info!(
            "frame spike: {:.1} ms; rich {} interior {}; this frame {changes:?}; frame before {:?}",
            delta * 1000.0,
            state.active(),
            state.interior(),
            log.last,
        );
    }
    log.last = changes;
    log.meshes += changes.meshes;
    log.plain += changes.plain_modified;
    log.span.add(delta);
    if log.span.spent < 5.0 {
        return;
    }
    let shown = lamps
        .iter()
        .filter(|shown| **shown != Visibility::Hidden)
        .count();
    let shadowed = carried
        .iter()
        .filter(|light| light.shadow_maps_enabled)
        .count();
    let mean = log.span.mean();
    info!(
        "frame log: {} frames, {:.1} fps, mean {:.2} ms, worst {:.2} ms, {} over 33 ms, {} over 50 ms; mesh events {}, plain material changes {}; rich {} interior {}, lamps {shown}/{}, carried {} ({shadowed} shadowed), rich surfaces {}, rich materials {}, drawn twice {}, point lights {} ({} in view), entities {}",
        log.span.frames,
        1.0 / mean,
        mean * 1000.0,
        log.span.worst * 1000.0,
        log.span.hitches,
        log.spikes,
        log.meshes,
        log.plain,
        state.active(),
        state.interior(),
        lamps.iter().count(),
        carried.iter().count(),
        drawn.iter().count(),
        state.materials(),
        twice.iter().count(),
        lights.iter().count(),
        lights.iter().filter(|seen| seen.get()).count(),
        entities.iter().count(),
    );
    log.span = Span::default();
    log.spikes = 0;
    log.meshes = 0;
    log.plain = 0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::OptionsState;
    use eq_client_core::qol::Fix;

    fn app(forced: bool) -> App {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<RichState>()
            .init_resource::<OptionsState>()
            .insert_resource(ForcedMeter(forced))
            .add_systems(Startup, spawn_meter)
            .add_systems(Last, show_meter);
        app
    }

    fn display(app: &mut App) -> Display {
        app.world_mut()
            .query_filtered::<&Node, With<Meter>>()
            .single(app.world())
            .unwrap()
            .display
    }

    fn stacked_meter() -> App {
        use bevy::camera::{ComputedCameraValues, RenderTargetInfo};
        let mut app = crate::testing::app();
        app.add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            bevy::asset::AssetPlugin::default(),
            bevy::image::ImagePlugin::default(),
            bevy::image::TextureAtlasPlugin,
            bevy::text::TextPlugin,
            bevy::transform::TransformPlugin,
            bevy::camera::visibility::VisibilityPlugin,
            bevy::picking::PickingPlugin,
            bevy::picking::InteractionPlugin,
            bevy::ui::UiPlugin,
        ))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .init_resource::<bevy::input::touch::Touches>()
        .init_resource::<RichState>()
        .insert_resource(ForcedMeter(true))
        .add_systems(Startup, spawn_meter)
        .add_systems(Update, crate::windows::restack)
        .add_systems(Last, show_meter);
        let world = app.world_mut();
        let size = world
            .query::<&Window>()
            .single(world)
            .unwrap()
            .physical_size();
        world.spawn((
            Camera2d,
            bevy::ui::IsDefaultUiCamera,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: size,
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                ..default()
            },
        ));
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_secs(1));
        app.finish();
        app.cleanup();
        app
    }

    #[test]
    fn the_meter_stays_behind_overlapping_player_and_effects_titles() {
        use crate::windows::{self, WindowId};
        use bevy::{ecs::system::RunSystemOnce, math::Affine2, ui::UiStack};

        let mut app = stacked_meter();
        // Put the two real frame layers across the meter. Supply a title for
        // Player here because its normal title comes from installed artwork.
        let frames = app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                [WindowId::Player, WindowId::Effects].map(|id| {
                    let frame = windows::frame(&mut commands, id, Node::default());
                    commands.entity(frame).insert(Node {
                        position_type: PositionType::Absolute,
                        top: px(0),
                        right: px(0),
                        width: px(400),
                        height: px(80),
                        ..default()
                    });
                    if id == WindowId::Player {
                        commands.entity(frame).with_children(|parent| {
                            windows::title_bar_with_label(parent, frame, id, "Player");
                        });
                    }
                    frame
                })
            })
            .unwrap();
        // The meter is shown in Last. Let the UI plugin lay out its text
        // and build the actual stack on the following frame.
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let meter = world
            .query_filtered::<Entity, With<Meter>>()
            .single(world)
            .unwrap();
        assert!(world.get::<Text>(meter).unwrap().0.contains("fps"));
        assert_eq!(world.get::<Pickable>(meter), Some(&Pickable::IGNORE));
        assert_eq!(
            world.get::<bevy::ui::FocusPolicy>(meter),
            Some(&bevy::ui::FocusPolicy::Pass)
        );
        let stack = &world.resource::<UiStack>().uinodes;
        let index = |id| stack.iter().position(|entry| *entry == id).unwrap();
        let bounds = |id| {
            let transform = world.get::<UiGlobalTransform>(id).unwrap();
            let size = world.get::<ComputedNode>(id).unwrap().size();
            Rect::from_center_size(Affine2::from(*transform).translation, size)
        };
        for frame in frames {
            let title = world
                .get::<Children>(frame)
                .unwrap()
                .iter()
                .find(|id| world.get::<windows::TitleBar>(*id).is_some())
                .unwrap();
            for id in [frame, title] {
                let overlap = bounds(meter).intersect(bounds(id));
                assert!(overlap.size().cmpgt(Vec2::ZERO).all(), "{overlap:?}");
                assert!(index(meter) < index(id), "meter covers {id:?}");
            }
        }
    }

    #[test]
    fn the_saved_toggle_changes_the_existing_meter_without_enabling_rich_lighting() {
        let mut app = app(false);
        app.update();
        assert_eq!(display(&mut app), Display::None);
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(Fix::ShowFps, true);
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_secs(1));
        app.update();
        assert_eq!(display(&mut app), Display::Flex);
        let world = app.world_mut();
        let (text, layer) = world
            .query_filtered::<(&Text, &GlobalZIndex), With<Meter>>()
            .single(world)
            .unwrap();
        assert!(text.0.contains("fps"));
        // The default UI camera composites over the world. Even a panel
        // without an explicit layer must cover the meter.
        assert_ne!(layer.0, i32::MIN, "meter must clear the viewport borders");
        assert!(layer.0 < 0);
        for id in crate::windows::WindowId::ALL {
            assert!(layer.0 < id.describe().layer.base(), "{id:?}");
        }
        assert!(!world.resource::<RichState>().active());
        app.world_mut()
            .resource_mut::<OptionsState>()
            .options
            .qol
            .set(Fix::ShowFps, false);
        app.update();
        assert_eq!(display(&mut app), Display::None);
    }

    #[test]
    fn an_environment_override_forces_visibility_without_changing_saved_options() {
        let mut app = app(true);
        app.update();
        assert_eq!(display(&mut app), Display::Flex);
        assert!(
            !app.world()
                .resource::<OptionsState>()
                .options
                .qol
                .on(Fix::ShowFps)
        );
    }

    #[test]
    fn frame_trace_measures_each_stage_with_the_frame_log_off_and_on() {
        use crate::{Stage, frame_trace};

        for enabled in [false, true] {
            let mut app = app(false);
            crate::systems::configure_stages(&mut app);
            app.world_mut()
                .resource_mut::<OptionsState>()
                .options
                .set_level(eq_client_core::options::Level::MaxFps, 0);
            frame_trace::observe(&mut app, None);
            crate::frame_limit::install(&mut app);
            app.add_message::<AssetEvent<RichMaterial>>()
                .add_message::<AssetEvent<StandardMaterial>>()
                .add_message::<AssetEvent<Mesh>>();
            if enabled {
                install_log(&mut app);
            }
            for (stage, _) in frame_trace::STAGES {
                app.add_systems(Update, (|| {}).in_set(stage));
            }
            app.add_systems(Update, frame_trace::delay.in_set(Stage::Scene));
            app.update();
            app.update();
            let row = frame_trace::last(app.world().resource());
            assert_eq!(row["wall_us"], 80_000);
            assert_eq!(row["stages_us"]["scene"], 80_000);
            assert_eq!(row["stages_us"]["input"], 0);
            assert_eq!(row["outside_stages_us"], 0);
            assert_eq!(row["last_windows_us"]["frame_log"].is_number(), enabled);
            assert_eq!(row["last_windows_us"]["frame_limit"], 0);
        }
    }
}
