//! Normal CPU UI plugin produces `CalculatedClip` and painter-order stack.
use super::*;
use bevy::camera::{ComputedCameraValues, RenderTargetInfo};

pub(super) fn app(
    directory: &Path,
    skin: &str,
    screens: Screens,
    percent: u16,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    cpu_ui(&mut app, percent);
    crate::systems::configure_stages(&mut app);
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Example".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Friend".into(),
                group: None,
                class: 2,
                level: 10,
                group_leader: false,
            })),
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Grouped".into(),
                group: Some(2),
                class: 1,
                level: 20,
                group_leader: false,
            })),
        ],
    );
    let (sender, receiver) = mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .insert_resource(crate::skin::UiSkin(skin.into()))
        .insert_resource(screens);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.to_owned());
    {
        let mut options = app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>();
        options.options.qol.set(Fix::HiddenWindows, false);
        options.options.qol.set(Fix::WindowsApart, false);
        options
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
    }
    app.world_mut().resource_mut::<Shown>().open(WindowId::Raid);
    details::install(&mut app);
    app.add_systems(
        Update,
        (
            (crate::windows::toggle, frames, apply, tabs)
                .chain()
                .before(crate::Slot::Buttons),
            crate::raid::buttons.in_set(crate::Slot::Buttons),
            crate::raid::fill.in_set(crate::Slot::Fill),
            crate::skinned::show.in_set(crate::Stage::Present),
            crate::script::observe,
        ),
    );
    app.add_systems(
        Update,
        (
            (
                crate::windows::pointer::wheel,
                crate::skinned::scrollbar::scroll,
                crate::script::pointer::turn,
            )
                .chain()
                .in_set(crate::Stage::Typing),
            crate::skinned::scroll_lists.after(crate::Stage::Typing),
        ),
    );
    app.add_systems(
        PreUpdate,
        crate::script::drive
            .after(bevy::ui::UiSystems::Focus)
            .before(crate::clicks::track),
    );
    camera(&mut app);
    app.finish();
    app.cleanup();
    for _ in 0..5 {
        tick(&mut app);
    }
    app.world_mut().resource_mut::<RaidChoice>().0 = None;
    (app, receiver)
}

fn window(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap()
}

fn tick(app: &mut App) {
    let expected = {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let before = time.elapsed();
        let previous = time.last_update();
        let frame = std::time::Duration::from_millis(16);
        let next = previous.unwrap_or_else(|| time.startup()) + frame;
        time.update_with_instant(next);
        let expected = if previous.is_some() {
            before + frame
        } else {
            before
        };
        assert_eq!(time.elapsed(), expected, "the injected clock must advance");
        expected
    };
    app.update();
    assert_eq!(app.world().resource::<Time<Real>>().elapsed(), expected);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

fn start(app: &mut App, source: &str) {
    app.insert_resource(crate::script::Script::from_program(
        crate::script::Program::parse(source, Path::new(".")).unwrap(),
    ));
}

pub(super) fn script_selection(app: &mut App, list: &str, expected: &str, require_selected: bool) {
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(None);
    app.world_mut().resource_mut::<RaidChoice>().0 = None;
    start(app, &format!("click(\"raid_row\", \"{list}\", 1)"));
    for _ in 0..240 {
        tick(app);
    }
    let selected = app.world().resource::<RaidChoice>().0.as_deref();
    let status = app.world().resource::<crate::script::RunStatus>();
    println!("spatial-selection list={list} selected={selected:?} status={status:?}");
    assert!(selected.is_none_or(|name| name == expected));
    if require_selected {
        assert_eq!(
            status.phase(),
            crate::script::Phase::Completed,
            "{status:?}"
        );
        assert_eq!(selected, Some(expected));
    }
    // Do not classify a finite sample still waiting/covered as a completed run.
    // Installed diagnostic requests each have their own app, so no pending
    // press, scroll or ownership state is carried into another observation.
}

pub(super) fn ownership(app: &mut App) {
    let wanted = super::row(app, RaidList::Grouped);
    let point = super::bounds(app.world(), wanted).center();
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(point));
    app.world_mut().resource_mut::<RaidChoice>().0 = None;
    start(app, "click(\"raid_row\", \"grouped\", 1)");
    for _ in 0..40 {
        tick(app);
    }
    assert_eq!(
        app.world().resource::<crate::script::RunStatus>().phase(),
        crate::script::Phase::WaitingForPointer
    );
    assert_eq!(app.world().resource::<RaidChoice>().0, None);
    // Resume the same attended script only after the simulated real pointer
    // leaves. No background ownership opt-in or bypass is supplied.
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(None);
    for _ in 0..240 {
        tick(app);
    }
    assert_eq!(
        app.world().resource::<crate::script::RunStatus>().phase(),
        crate::script::Phase::Completed
    );
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Grouped")
    );
}

fn cpu_ui(app: &mut App, percent: u16) {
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
    .init_resource::<crate::windows::Moves>()
    .init_resource::<crate::script::RunStatus>()
    .init_resource::<crate::windows::pointer::Wheel>()
    .add_message::<bevy::input::keyboard::KeyboardInput>()
    .add_message::<bevy::window::WindowFocused>()
    .add_message::<bevy::input::mouse::MouseWheel>()
    .add_message::<AppExit>()
    .insert_resource(UiScale(f32::from(percent) / 100.0));
}

fn camera(app: &mut App) {
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set(1000.0, 900.0);
    app.world_mut().write_message(bevy::window::WindowFocused {
        window,
        focused: true,
    });
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(1000, 900),
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
}
