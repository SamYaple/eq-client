//! CPU UI focus and the actual script driver, with computed layout and stack.
use super::*;

mod notes;
use crate::script::{Phase, Program, RunStatus, Script};
use bevy::{
    camera::{ComputedCameraValues, RenderTargetInfo},
    math::Affine2,
    window::PrimaryWindow,
};
use std::{path::Path, time::Duration};

#[derive(Clone, Copy, Default)]
enum Interference {
    #[default]
    None,
    NativeLeftDuringScriptRight,
    MissingMarker,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ReleaseTarget {
    #[default]
    Waiting,
    Seen(Option<u16>),
}

#[derive(Resource, Default)]
struct Witness {
    interference: Interference,
    changed: bool,
    captures: Vec<(bool, bool, bool, bool)>,
    last_left: Option<Entity>,
    after_release: ReleaseTarget,
}

#[allow(clippy::needless_pass_by_value)]
fn interfere(
    mut commands: Commands,
    script: Option<Res<Script>>,
    rows: Query<Entity, With<RaidRow>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut witness: ResMut<Witness>,
) {
    if witness.changed {
        return;
    }
    let Some(script) = script else {
        return;
    };
    for row in &rows {
        match witness.interference {
            Interference::NativeLeftDuringScriptRight
                if script.pressing(MouseButton::Right, row) =>
            {
                mouse.press(MouseButton::Left);
                witness.changed = true;
            }
            Interference::MissingMarker if script.pressing(MouseButton::Left, row) => {
                commands
                    .entity(row)
                    .remove::<crate::tooltip::ScriptPressed>();
                witness.changed = true;
            }
            _ => {}
        }
    }
}

type CapturedRows<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Interaction,
        Has<crate::tooltip::ScriptPressed>,
    ),
    (With<RaidRow>, Changed<Interaction>),
>;

#[allow(clippy::needless_pass_by_value)]
fn capture(
    rows: CapturedRows<'_, '_>,
    script: Option<Res<Script>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut witness: ResMut<Witness>,
) {
    for (row, interaction, marker) in &rows {
        if *interaction == Interaction::Pressed {
            witness.captures.push((
                mouse.just_pressed(MouseButton::Left),
                marker,
                script
                    .as_ref()
                    .is_some_and(|script| script.pressing(MouseButton::Left, row)),
                script
                    .as_ref()
                    .is_some_and(|script| script.pressing(MouseButton::Right, row)),
            ));
            if script
                .as_ref()
                .is_some_and(|script| script.pressing(MouseButton::Left, row))
            {
                witness.last_left = Some(row);
            }
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
fn observe_release(
    script: Option<Res<Script>>,
    online: Res<OnlineState>,
    mut witness: ResMut<Witness>,
) {
    if witness.after_release != ReleaseTarget::Waiting {
        return;
    }
    if let Some(row) = witness.last_left
        && script.as_ref().is_none_or(|script| {
            !script.pressing(MouseButton::Left, row) && !script.pressing(MouseButton::Right, row)
        })
    {
        witness.after_release = ReleaseTarget::Seen(online.world().target().selected);
    }
}

fn window(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap()
}

fn cpu_ui(app: &mut App) {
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
    .init_resource::<crate::windows::pointer::Wheel>()
    .init_resource::<RunStatus>()
    .init_resource::<Witness>()
    .add_message::<bevy::input::keyboard::KeyboardInput>()
    .add_message::<bevy::window::WindowFocused>()
    .add_message::<bevy::input::mouse::MouseWheel>()
    .add_message::<AppExit>()
    .add_systems(
        PreUpdate,
        (
            crate::script::drive
                .after(bevy::ui::UiSystems::Focus)
                .before(crate::clicks::track),
            interfere
                .after(crate::script::drive)
                .before(crate::clicks::track),
            observe_release
                .after(crate::script::drive)
                .before(crate::clicks::track),
        ),
    )
    .add_systems(
        Update,
        (
            crate::script::pointer::turn.before(capture_target),
            capture.after(capture_target).before(crate::target::input),
            crate::script::observe.after(buttons),
        ),
    );
}

fn fixture(list: RaidList) -> (App, Entity, mpsc::Receiver<ClientCommand>) {
    let (mut app, row, receiver) = super::unstarted(list);
    cpu_ui(&mut app);
    let primary = window(&mut app);
    app.world_mut()
        .get_mut::<Window>(primary)
        .unwrap()
        .resolution
        .set(800.0, 600.0);
    app.world_mut().write_message(bevy::window::WindowFocused {
        window: primary,
        focused: true,
    });
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(800, 600),
                    scale_factor: 1.0,
                }),
                ..default()
            },
            ..default()
        },
    ));
    app.world_mut().entity_mut(row).insert((
        Node {
            position_type: PositionType::Absolute,
            left: px(100),
            top: px(100),
            width: px(220),
            height: px(32),
            ..default()
        },
        // Synthetic selector for Looters/nonrow controls only; no native ID claim.
        crate::skinned::SkinId {
            window: WindowId::Raid,
            id: "TestRaidMember".into(),
        },
    ));
    if list == RaidList::Notes {
        app.world_mut()
            .entity_mut(row)
            .remove::<crate::skinned::SkinId>();
    }
    app.finish();
    app.cleanup();
    for _ in 0..5 {
        tick(&mut app);
    }
    assert!(
        app.world()
            .resource::<bevy::ui::UiStack>()
            .uinodes
            .contains(&row)
    );
    assert!(
        app.world()
            .get::<ComputedNode>(row)
            .unwrap()
            .size()
            .min_element()
            > 0.0
    );
    app.world_mut().resource_mut::<Witness>().captures.clear();
    (app, row, receiver)
}

fn tick(app: &mut App) {
    let expected = {
        let mut time = app.world_mut().resource_mut::<Time<Real>>();
        let before = time.elapsed();
        let previous = time.last_update();
        let frame = Duration::from_millis(16);
        let next = previous.unwrap_or_else(|| time.startup()) + frame;
        time.update_with_instant(next);
        if previous.is_some() {
            before + frame
        } else {
            before
        }
    };
    app.update();
    assert_eq!(app.world().resource::<Time<Real>>().elapsed(), expected);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

fn center(app: &App, row: Entity) -> Vec2 {
    Affine2::from(*app.world().get::<UiGlobalTransform>(row).unwrap()).translation
}

fn pointer(app: &mut App, point: Option<Vec2>) {
    let primary = window(app);
    app.world_mut()
        .get_mut::<Window>(primary)
        .unwrap()
        .set_cursor_position(point);
}

fn run(app: &mut App, source: &str) {
    pointer(app, None);
    app.insert_resource(Script::from_program(
        Program::parse(source, Path::new(".")).unwrap(),
    ));
    for _ in 0..160 {
        tick(app);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed,
        "{:?}",
        app.world().resource::<RunStatus>()
    );
}

fn selector(list: RaidList) -> &'static str {
    match list {
        RaidList::Grouped => r#""raid_row", "grouped", 1"#,
        RaidList::Ungrouped => r#""raid_row", "ungrouped", 1"#,
        RaidList::Notes => r#""raid_row", "notes", 1"#,
        RaidList::Looters => r#""button", "raid", "TestRaidMember""#,
    }
}

#[test]
fn raid_row_physical_left_uses_normal_ui_focus_and_targets_on_press_only() {
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Notes] {
        let (mut app, row, receiver) = fixture(list);
        let before = app
            .world()
            .resource::<OnlineState>()
            .world()
            .raid()
            .cloned();
        let point = center(&app, row);
        pointer(&mut app, Some(point));
        tick(&mut app);
        assert_eq!(
            app.world().get::<Interaction>(row),
            Some(&Interaction::Hovered)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(&mut app);
        assert_eq!(
            app.world().get::<Interaction>(row),
            Some(&Interaction::Pressed)
        );
        assert_eq!(
            app.world().resource::<Witness>().captures,
            [(true, false, false, false)]
        );
        // The ordinary target request must exist in the press frame, before
        // the next PreUpdate may release the click and advance a script.
        exactly_target(&receiver);
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            Some(8)
        );
        tick(&mut app);
        for _ in 0..8 {
            tick(&mut app);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        tick(&mut app);
        tick(&mut app);
        assert!(
            receiver.try_recv().is_err(),
            "hold/release does not emit another request"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(&mut app);
        tick(&mut app);
        assert_eq!(
            app.world().resource::<Witness>().captures.len(),
            2,
            "a second down is observed"
        );
        assert!(
            receiver.try_recv().is_err(),
            "the ordinary target owner retains current-target deduplication"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        tick(&mut app);
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend")
        );
        assert_eq!(
            app.world().resource::<OnlineState>().world().raid(),
            before.as_ref()
        );
    }
}

#[test]
fn raid_row_scripted_left_observes_exact_origin_after_preupdate_flush() {
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Notes] {
        let (mut app, row, receiver) = fixture(list);
        run(&mut app, &format!("click({})", selector(list)));
        exactly_target(&receiver);
        assert!(
            app.world()
                .resource::<Witness>()
                .captures
                .contains(&(true, true, true, false))
        );
        // A completed executor may have retired its resource entirely.
        assert!(app.world().get_resource::<Script>().is_none_or(|script| {
            !script.pressing(MouseButton::Left, row) && !script.pressing(MouseButton::Right, row)
        }));
    }
}

#[test]
fn raid_row_scripted_right_with_simultaneous_native_left_never_targets() {
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Notes] {
        let (mut app, _, receiver) = fixture(list);
        app.world_mut().resource_mut::<Witness>().interference =
            Interference::NativeLeftDuringScriptRight;
        run(&mut app, &format!("right_click({})", selector(list)));
        let witness = app.world().resource::<Witness>();
        assert!(witness.changed);
        assert!(
            witness.captures.contains(&(true, true, false, true)),
            "{:?}",
            witness.captures
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            None
        );
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend"),
            "preserve the existing row-choice route"
        );
    }
}

#[test]
fn raid_row_scripted_right_alone_preserves_choice_without_targeting() {
    let (mut app, _, receiver) = fixture(RaidList::Grouped);
    run(
        &mut app,
        &format!("right_click({})", selector(RaidList::Grouped)),
    );
    assert!(
        app.world()
            .resource::<Witness>()
            .captures
            .contains(&(false, true, false, true))
    );
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Friend")
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_row_missing_script_marker_is_not_reinterpreted_as_a_native_press() {
    let (mut app, _, receiver) = fixture(RaidList::Grouped);
    app.world_mut().resource_mut::<Witness>().interference = Interference::MissingMarker;
    run(&mut app, &format!("click({})", selector(RaidList::Grouped)));
    assert!(
        app.world()
            .resource::<Witness>()
            .captures
            .contains(&(true, false, true, false))
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_row_physical_right_and_nonrow_or_looters_controls_do_not_target() {
    for list in [RaidList::Grouped, RaidList::Looters] {
        let (mut app, row, receiver) = fixture(list);
        let point = center(&app, row);
        pointer(&mut app, Some(point));
        tick(&mut app);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        tick(&mut app);
        tick(&mut app);
        assert!(receiver.try_recv().is_err());
    }
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    app.world_mut().entity_mut(row).remove::<RaidRow>();
    run(&mut app, r#"click("button", "raid", "TestRaidMember")"#);
    assert!(
        receiver.try_recv().is_err(),
        "a tab/header/visual button without member identity is not a target producer"
    );
    let (mut app, _, receiver) = fixture(RaidList::Looters);
    run(&mut app, &format!("click({})", selector(RaidList::Looters)));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_row_script_hold_and_release_do_not_duplicate_the_press_request() {
    let (mut app, _, receiver) = fixture(RaidList::Grouped);
    run(&mut app, r#"hold_click(320, "raid_row", "grouped", 1)"#);
    exactly_target(&receiver);
    assert!(
        app.world()
            .resource::<Witness>()
            .captures
            .contains(&(true, true, true, false))
    );
}

#[test]
fn raid_row_script_waits_for_real_pointer_before_the_same_left_route() {
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    let point = center(&app, row);
    pointer(&mut app, Some(point));
    app.insert_resource(Script::from_program(
        Program::parse(r#"click("raid_row", "grouped", 1)"#, Path::new(".")).unwrap(),
    ));
    for _ in 0..40 {
        tick(&mut app);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForPointer
    );
    assert!(receiver.try_recv().is_err());
    pointer(&mut app, None);
    for _ in 0..160 {
        tick(&mut app);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    exactly_target(&receiver);
}

#[test]
fn raid_row_targeting_does_not_require_raid_leadership() {
    let (mut app, row, receiver) = fixture(RaidList::Notes);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Raid(RaidUpdate::Leader {
            name: "Friend".into(),
        })],
    );
    let identity = {
        let online = app.world().resource::<OnlineState>();
        assert!(!online.world().leads_raid());
        (online.world().session_id(), online.world().raid_revision())
    };
    app.world_mut().get_mut::<RaidRow>(row).unwrap().identity = identity;
    run(&mut app, &format!("click({})", selector(RaidList::Notes)));
    exactly_target(&receiver);
}

#[test]
fn raid_row_press_target_exists_before_script_release_and_next_statement() {
    let (mut app, _, receiver) = fixture(RaidList::Grouped);
    run(
        &mut app,
        r#"click("raid_row", "grouped", 1)
wait(0)"#,
    );
    exactly_target(&receiver);
    assert_eq!(
        app.world().resource::<Witness>().after_release,
        ReleaseTarget::Seen(Some(8)),
        "the next PreUpdate already released/advanced this click before the target owner runs"
    );
}
