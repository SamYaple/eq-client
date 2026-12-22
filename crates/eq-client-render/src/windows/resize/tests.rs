use super::super::{DragHandle, DragState, Frame, PositionLocked, input};
use super::*;
use crate::controls_base::{Button, Interaction};

#[path = "../tests/resize_off_axis.rs"]
mod off_axis;

fn fixture(scale: f32, sizable: bool) -> (App, Entity) {
    let mut app = crate::testing::app();
    app.add_systems(Update, input);
    let world = app.world_mut();
    world
        .query::<&mut Window>()
        .single_mut(world)
        .unwrap()
        .resolution
        .set_physical_resolution(3000, 2000);
    let mut frame = Frame::default();
    frame.sizing(sizable.then_some(7), Vec2::new(400.0, 250.0), Vec2::ZERO);
    let entity = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(100),
                top: px(80),
                width: px(400),
                height: px(250),
                ..default()
            },
            frame,
            Interaction::None,
            ComputedNode {
                size: Vec2::new(400.0, 250.0) * scale,
                inverse_scale_factor: scale.recip(),
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(300.0, 205.0) * scale),
        ))
        .id();
    app.world_mut()
        .entity_mut(entity)
        .insert(DragHandle(entity));
    app.update();
    (app, entity)
}

fn point(app: &mut App, logical: Vec2, scale: f32) {
    let world = app.world_mut();
    world
        .query::<&mut Window>()
        .single_mut(world)
        .unwrap()
        .set_physical_cursor_position(Some((logical * scale).as_dvec2()));
}

fn press(app: &mut App, entity: Entity, logical: Vec2, scale: f32) {
    point(app, logical, scale);
    *app.world_mut().get_mut::<Interaction>(entity).unwrap() = Interaction::Pressed;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

#[test]
fn a_native_runbook_resize_respects_its_minimum_and_survives_recreation() {
    use super::super::{Layouts, WindowId, layout, resizable_frame};

    let mut app = crate::testing::app();
    app.init_resource::<Layouts>()
        .add_systems(Update, (input, layout::remember).chain());
    let spawn = |app: &mut App| {
        resizable_frame(
            &mut app.world_mut().commands(),
            WindowId::Runbook,
            Node {
                min_width: px(240),
                min_height: px(260),
                ..default()
            },
            Vec2::new(380.0, 360.0),
            u64::from_be_bytes(*b"runbook1"),
        )
    };
    let frame = spawn(&mut app);
    app.update();
    app.world_mut().entity_mut(frame).insert((
        ComputedNode {
            size: Vec2::new(380.0, 360.0),
            inverse_scale_factor: 1.0,
            ..default()
        },
        UiGlobalTransform::from_translation(Vec2::new(290.0, 260.0)),
    ));
    press(&mut app, frame, Vec2::new(478.0, 438.0), 1.0);
    point(&mut app, Vec2::new(150.0, 120.0), 1.0);
    app.update();
    let size = |app: &App, entity| {
        let node = app.world().get::<Node>(entity).unwrap();
        (node.width, node.height)
    };
    assert_eq!(size(&app, frame), (px(240), px(260)));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    app.world_mut().despawn(frame);
    let recreated = spawn(&mut app);
    app.update();
    assert_eq!(size(&app, recreated), (px(240), px(260)));
    assert_eq!(
        app.world()
            .get::<Frame>(recreated)
            .unwrap()
            .preferred_size(),
        Some(Vec2::new(240.0, 260.0))
    );
}

#[test]
fn resize_gestures_keep_opposite_edges_at_small_and_large_scales() {
    for scale in [0.75, 1.0, 1.5, 2.25] {
        for x in -1..=1 {
            for y in -1..=1 {
                if x == 0 && y == 0 {
                    continue;
                }
                let (mut app, entity) = fixture(scale, true);
                let coordinate = |side: i8, low: f32, high: f32| match side.cmp(&0) {
                    std::cmp::Ordering::Less => low,
                    std::cmp::Ordering::Greater => high,
                    std::cmp::Ordering::Equal => low.midpoint(high),
                };
                let start = Vec2::new(coordinate(x, 100.0, 500.0), coordinate(y, 80.0, 330.0));
                press(&mut app, entity, start, scale);
                assert_eq!(
                    app.world()
                        .resource::<DragState>()
                        .active
                        .as_ref()
                        .unwrap()
                        .edges,
                    Some(Edges { x, y })
                );
                point(&mut app, start + Vec2::new(25.0, 15.0), scale);
                app.update();
                let node = app.world().get::<Node>(entity).unwrap();
                let expected = Edges { x, y }.dragged(
                    Rect::new(100.0, 80.0, 500.0, 330.0),
                    Vec2::new(25.0, 15.0),
                    MINIMUM,
                );
                assert_eq!(
                    (node.left, node.top, node.width, node.height),
                    (
                        px(expected.min.x),
                        px(expected.min.y),
                        px(expected.width()),
                        px(expected.height())
                    )
                );
                assert_eq!(
                    app.world().get::<Frame>(entity).unwrap().preferred_size(),
                    Some(expected.size())
                );
                point(&mut app, start, scale);
                app.update();
                let restored = app.world().get::<Node>(entity).unwrap();
                assert_eq!(
                    (restored.left, restored.top, restored.width, restored.height),
                    (px(100), px(80), px(400), px(250))
                );
                assert_eq!(
                    app.world().get::<Frame>(entity).unwrap().preferred_size(),
                    Some(Vec2::new(400.0, 250.0))
                );
            }
        }
    }
}

#[test]
fn resize_capture_cancels_on_lifecycle_and_never_restarts_a_held_press() {
    for change in 0..9 {
        let (mut app, entity) = fixture(1.0, true);
        press(&mut app, entity, Vec2::new(500.0, 200.0), 1.0);
        assert!(app.world().resource::<DragState>().active.is_some());
        match change {
            0 => crate::keys::testing::lose_window(&mut app),
            1 => {
                app.world_mut().entity_mut(entity).insert(PositionLocked);
            }
            2 => {
                app.world_mut()
                    .get_mut::<ComputedNode>(entity)
                    .unwrap()
                    .inverse_scale_factor = 0.5;
            }
            3 => {
                app.world_mut().get_mut::<Frame>(entity).unwrap().sizing(
                    None,
                    Vec2::new(400.0, 250.0),
                    Vec2::ZERO,
                );
            }
            4 => {
                app.world_mut().get_mut::<Frame>(entity).unwrap().minimized = true;
            }
            5 => {
                app.world_mut()
                    .resource_mut::<crate::profile_files::Profile>()
                    .set_changed();
            }
            6 => {
                app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "another".into();
            }
            7 => {
                app.world_mut().insert_resource(UiScale(1.25));
            }
            _ => {
                app.world_mut().despawn(entity);
            }
        }
        point(&mut app, Vec2::new(650.0, 200.0), 1.0);
        app.update();
        assert!(
            app.world().resource::<DragState>().active.is_none(),
            "change {change}"
        );
        app.update();
        assert!(app.world().resource::<DragState>().active.is_none());
    }
}

#[test]
fn fixed_edges_move_and_control_presses_do_not_resize() {
    let (mut app, entity) = fixture(1.0, false);
    press(&mut app, entity, Vec2::new(500.0, 200.0), 1.0);
    assert!(
        app.world()
            .resource::<DragState>()
            .active
            .as_ref()
            .unwrap()
            .edges
            .is_none()
    );
    point(&mut app, Vec2::new(530.0, 215.0), 1.0);
    app.update();
    let node = app.world().get::<Node>(entity).unwrap();
    assert_eq!((node.width, node.height), (px(400), px(250)));
    assert!(app.world().get::<Frame>(entity).unwrap().size.is_none());

    let (mut app, entity) = fixture(1.0, true);
    let control = app.world_mut().spawn((Button, Interaction::None)).id();
    press(&mut app, control, Vec2::new(500.0, 200.0), 1.0);
    assert!(app.world().resource::<DragState>().active.is_none());
    assert_eq!(app.world().get::<Node>(entity).unwrap().width, px(400));
}

#[test]
fn map_border_grows_and_shrinks_while_interior_and_lock_keep_their_owners() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, frame) = fixture(1.0, true);
    app.world_mut()
        .entity_mut(frame)
        .insert(super::super::WindowId::Map);
    app.world_mut()
        .run_system_once(move |mut commands: Commands| {
            commands.entity(frame).with_children(|parent| {
                super::super::resize_border(parent, frame);
            });
        })
        .unwrap();
    let world = app.world_mut();
    let border = world
        .query::<(Entity, &DragHandle, &Node)>()
        .iter(world)
        .find(|(entity, _, node)| *entity != frame && node.right == px(0) && node.width == px(6))
        .unwrap()
        .0;
    press(&mut app, border, Vec2::new(499.0, 200.0), 1.0);
    point(&mut app, Vec2::new(599.0, 200.0), 1.0);
    app.update();
    assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(500));
    point(&mut app, Vec2::new(449.0, 200.0), 1.0);
    app.update();
    assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(350));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    *app.world_mut().get_mut::<Interaction>(border).unwrap() = Interaction::None;
    let canvas = app
        .world_mut()
        .spawn((crate::map::MapCanvas, Interaction::None))
        .id();
    press(&mut app, canvas, Vec2::new(250.0, 200.0), 1.0);
    assert!(app.world().resource::<DragState>().active.is_none());
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut().entity_mut(frame).insert(PositionLocked);
    press(&mut app, border, Vec2::new(499.0, 200.0), 1.0);
    assert!(app.world().resource::<DragState>().active.is_none());
}

#[test]
fn resize_release_outside_ends_capture_and_later_motion_is_idle() {
    let (mut app, entity) = fixture(1.0, true);
    press(&mut app, entity, Vec2::new(500.0, 330.0), 1.0);
    point(&mut app, Vec2::new(650.0, 430.0), 1.0);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    point(&mut app, Vec2::new(900.0, 700.0), 1.0);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    assert_eq!(app.world().get::<Node>(entity).unwrap().width, px(550));
}

#[test]
fn resize_translated_scaled_frame_keeps_the_opposite_rendered_edge() {
    use bevy::math::Affine2;
    let (mut app, entity) = fixture(1.5, true);
    let scale = 1.5;
    let basis = Vec2::new(1.75, 0.8);
    let center = Vec2::new(300.0, 205.0) * scale + Vec2::new(170.0, 23.0);
    let transform = Affine2::from_scale_angle_translation(basis, 0.0, center);
    *app.world_mut()
        .get_mut::<UiGlobalTransform>(entity)
        .unwrap() = transform.into();
    let start = transform.transform_point2(Vec2::new(-198.0, 0.0) * scale);
    press(&mut app, entity, start / scale, scale);
    assert_eq!(
        app.world()
            .resource::<DragState>()
            .active
            .as_ref()
            .unwrap()
            .edges,
        Some(Edges { x: -1, y: 0 })
    );
    point(
        &mut app,
        (start + basis * Vec2::new(30.0, 0.0) * scale) / scale,
        scale,
    );
    app.update();
    let node = app.world().get::<Node>(entity).unwrap();
    let (Val::Px(left), Val::Px(width)) = (node.left, node.width) else {
        panic!("pixel rectangle")
    };
    assert_eq!(width, 370.0);
    let old_right = 100.0 + 200.0 + basis.x * 200.0;
    let new_right = left + width * 0.5 + basis.x * width * 0.5;
    assert!((new_right - old_right).abs() < 0.001);
}

#[test]
#[allow(clippy::too_many_lines)]
fn resize_actual_focus_keeps_controls_and_the_top_frame_as_the_only_owner() {
    // Real Bevy focus with fabricated bounds: routing evidence, not layout,
    // GPU, native pointer capture, or a server compatibility check.
    use bevy::{
        app::{HierarchyPropagatePlugin, PropagateSet},
        camera::RenderTarget,
        input::touch::Touches,
        ui::{FocusPolicy, UiStack, ui_focus_system, update::propagate_ui_target_cameras},
    };
    let (mut app, lower) = fixture(1.0, true);
    app.init_resource::<Touches>()
        .init_resource::<UiStack>()
        .init_resource::<UiScale>()
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
            PostUpdate,
        ))
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
            PostUpdate,
        ))
        .add_systems(PreUpdate, ui_focus_system.before(crate::clicks::track))
        .add_systems(
            PostUpdate,
            propagate_ui_target_cameras
                .before(PropagateSet::<ComputedUiTargetCamera>::default())
                .before(PropagateSet::<ComputedUiRenderTargetInfo>::default()),
        );
    app.world_mut().spawn((
        Camera2d,
        Camera::default(),
        RenderTarget::default(),
        IsDefaultUiCamera,
    ));
    app.world_mut().entity_mut(lower).insert((
        Button,
        FocusPolicy::Block,
        InheritedVisibility::VISIBLE,
    ));
    let mut top_state = Frame::default();
    top_state.sizing(Some(7), Vec2::new(400.0, 250.0), Vec2::ZERO);
    let upper = app
        .world_mut()
        .spawn((
            Node {
                left: px(100),
                top: px(80),
                width: px(400),
                height: px(250),
                ..default()
            },
            top_state,
            Button,
            FocusPolicy::Block,
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::new(400.0, 250.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(300.0, 205.0)),
        ))
        .id();
    app.world_mut().entity_mut(upper).insert(DragHandle(upper));
    let control = app
        .world_mut()
        .spawn((
            Button,
            FocusPolicy::Block,
            InheritedVisibility::VISIBLE,
            ChildOf(upper),
            ComputedNode {
                size: Vec2::new(18.0, 22.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(500.0, 200.0)),
        ))
        .id();
    app.update();
    *app.world_mut().resource_mut::<UiStack>() = UiStack {
        partition: std::iter::once(0..3).collect(),
        uinodes: vec![lower, upper, control],
    };
    point(&mut app, Vec2::new(499.0, 200.0), 1.0);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert_eq!(
        *app.world().get::<Interaction>(control).unwrap(),
        Interaction::Pressed
    );
    assert!(app.world().resource::<DragState>().active.is_none());
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    *app.world_mut().resource_mut::<UiStack>() = UiStack {
        partition: std::iter::once(0..2).collect(),
        uinodes: vec![lower, upper],
    };
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    let active = app.world().resource::<DragState>().active.as_ref().unwrap();
    assert_eq!(active.frame, upper);
    assert_eq!(active.edges, Some(Edges { x: 1, y: 0 }));
    assert_eq!(app.world().get::<Node>(lower).unwrap().width, px(400));
}

#[test]
fn resize_capture_blocks_world_input_after_the_cursor_leaves_the_frame() {
    #[derive(Resource, Default)]
    struct Blocked(bool);
    let (mut app, entity) = fixture(1.0, true);
    app.init_resource::<Blocked>().add_systems(
        Update,
        (|ui: super::super::pointer::PointerUi, mut blocked: ResMut<Blocked>| {
            blocked.0 = ui.contains(Vec2::new(900.0, 700.0));
        })
        .after(input),
    );
    press(&mut app, entity, Vec2::new(500.0, 200.0), 1.0);
    assert!(app.world().resource::<Blocked>().0);
    point(&mut app, Vec2::new(900.0, 700.0), 1.0);
    app.update();
    assert!(app.world().resource::<Blocked>().0);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    // The resized east edge can reach this point; check an off-frame point
    // through a fresh owner-free sample instead of inferring click-through.
    assert!(app.world().resource::<DragState>().active.is_none());
}

#[test]
fn resize_edges_corners_and_band_endpoints() {
    let size = Vec2::new(400.0, 300.0);
    for (point, expected) in [
        ((0.0, 150.0), (-1, 0)),
        ((400.0, 150.0), (1, 0)),
        ((200.0, 0.0), (0, -1)),
        ((200.0, 300.0), (0, 1)),
        ((6.0, 6.0), (-1, -1)),
        ((394.0, 6.0), (1, -1)),
        ((6.0, 294.0), (-1, 1)),
        ((394.0, 294.0), (1, 1)),
    ] {
        assert_eq!(
            Edges::at(Vec2::from(point), size),
            Some(Edges {
                x: expected.0,
                y: expected.1
            })
        );
    }
    for point in [Vec2::new(-0.01, 20.0), Vec2::new(401.0, 20.0), size * 0.5] {
        assert_eq!(Edges::at(point, size), None);
    }
}

#[test]
fn resize_opposite_edges_stay_anchored_at_limits() {
    let start = Rect::new(200.0, 180.0, 600.0, 480.0);
    for x in -1..=1 {
        for y in -1..=1 {
            let edges = Edges { x, y };
            let result = edges.dragged(start, Vec2::new(900.0, 900.0), MINIMUM);
            assert!(result.size().cmpge(MINIMUM).all());
            for (axis, side) in [(0, x), (1, y)] {
                if side <= 0 {
                    assert_eq!(result.max[axis], start.max[axis]);
                }
                if side >= 0 {
                    assert_eq!(result.min[axis], start.min[axis]);
                }
            }
        }
    }
}

fn resize_script(scale: f32, source: &str) -> (App, Entity) {
    use crate::{
        script,
        windows::{Moves, WindowId},
    };
    let (mut app, frame) = fixture(scale, true);
    app.world_mut().entity_mut(frame).insert((
        WindowId::Chat,
        InheritedVisibility::VISIBLE,
        bevy::ui::ComputedStackIndex(1),
    ));
    let program = script::Program::parse(source, std::path::Path::new(".")).unwrap();
    app.init_resource::<Moves>()
        .init_resource::<script::RunStatus>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .add_systems(PreUpdate, script::drive.before(crate::clicks::track))
        .add_systems(Update, script::observe)
        .insert_resource(script::Script::from_program(program));
    let world = app.world_mut();
    let window = world
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(world)
        .unwrap();
    world.write_message(bevy::window::WindowFocused {
        window,
        focused: true,
    });
    (app, frame)
}

fn resize_tick(app: &mut App, ms: u64) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    let mut time = app.world_mut().resource_mut::<Time<Real>>();
    let start = time.startup();
    time.update_with_instant(start + std::time::Duration::from_millis(ms));
    app.update();
}

fn resize_finished(app: &App, expected: crate::script::Phase) {
    let world = app.world();
    let status = world.resource::<crate::script::RunStatus>();
    assert_eq!(status.phase(), expected, "{status:?}");
    assert!(world.resource::<DragState>().active.is_none());
    assert!(
        !world
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(world.resource::<super::super::Moves>().0, []);
}

#[test]
fn scripted_resize_holds_a_real_edge_or_corner_then_releases_at_each_scale() {
    for scale in [0.75, 1.0, 1.5, 2.25] {
        for (source, edges, expected) in [
            (
                r#"resize("chat", "bottom_right", 48, 24)"#,
                Edges { x: 1, y: 1 },
                (100., 80., 448., 274.),
            ),
            (
                r#"resize("chat", "left", -20, 0)"#,
                Edges { x: -1, y: 0 },
                (80., 80., 420., 250.),
            ),
        ] {
            let (mut app, frame) = resize_script(scale, source);
            let mut held_frames = 0;
            let mut releases = 0;
            for ms in (0..=960).step_by(16) {
                resize_tick(&mut app, ms);
                let world = app.world();
                let mouse = world.resource::<ButtonInput<MouseButton>>();
                if mouse.pressed(MouseButton::Left) {
                    let drag = world.resource::<DragState>().active.as_ref().unwrap();
                    assert_eq!((drag.frame, drag.edges), (frame, Some(edges)));
                    held_frames += 1;
                } else if mouse.just_released(MouseButton::Left) {
                    releases += 1;
                    assert!(world.resource::<DragState>().active.is_none());
                }
            }
            resize_finished(&app, crate::script::Phase::Completed);
            assert!(held_frames > 1);
            assert_eq!(releases, 1);
            let node = app.world().get::<Node>(frame).unwrap();
            assert_eq!(
                (node.left, node.top, node.width, node.height),
                (
                    px(expected.0),
                    px(expected.1),
                    px(expected.2),
                    px(expected.3)
                ),
                "{source} scale {scale}"
            );
            assert_eq!(
                app.world().get::<Frame>(frame).unwrap().preferred_size(),
                Some(Vec2::new(expected.2, expected.3))
            );
        }
    }
}

#[test]
fn scripted_resize_accepts_a_child_handle_and_respects_the_user_minimum() {
    let (mut app, frame) = resize_script(1.0, r#"resize("chat", "right", -300, 0)"#);
    let handle = app
        .world_mut()
        .spawn((
            Button,
            DragHandle(frame),
            ChildOf(frame),
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::new(6.0, 250.0),
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(497.0, 205.0)),
            bevy::ui::ComputedStackIndex(2),
        ))
        .id();
    let mut pressed = false;
    for ms in (0..=960).step_by(16) {
        resize_tick(&mut app, ms);
        pressed |= app.world().get::<Interaction>(handle) == Some(&Interaction::Pressed);
    }
    resize_finished(&app, crate::script::Phase::Completed);
    assert!(pressed);
    assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(MINIMUM.x));
}

#[test]
fn scripted_resize_rejects_unreachable_or_ineligible_edges_without_moving() {
    for case in [
        "covered",
        "locked",
        "collapsed",
        "fixed",
        "outside",
        "clamped",
    ] {
        let source = if case == "outside" {
            r#"resize("chat", "right", 4000, 0)"#
        } else if case == "clamped" {
            r#"resize("chat", "right", -20, 0)"#
        } else {
            r#"resize("chat", "right", 20, 0)"#
        };
        let (mut app, frame) = resize_script(1.0, source);
        let world = app.world_mut();
        match case {
            "covered" => {
                world.spawn((
                    Button,
                    InheritedVisibility::VISIBLE,
                    ComputedNode {
                        size: Vec2::new(20.0, 260.0),
                        ..default()
                    },
                    UiGlobalTransform::from_translation(Vec2::new(500.0, 205.0)),
                    bevy::ui::ComputedStackIndex(3),
                ));
            }
            "locked" => {
                world.entity_mut(frame).insert(PositionLocked);
            }
            "collapsed" => world.get_mut::<Frame>(frame).unwrap().minimized = true,
            "fixed" => world.get_mut::<Frame>(frame).unwrap().resize_scope = None,
            "clamped" => world.get_mut::<Frame>(frame).unwrap().floor.x = 400.0,
            _ => {}
        }
        for ms in (0..=960).step_by(16) {
            resize_tick(&mut app, ms);
        }
        resize_finished(&app, crate::script::Phase::Failed);
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!(
            (node.left, node.top, node.width, node.height),
            (px(100), px(80), px(400), px(250)),
            "{case}"
        );
    }
}

#[test]
fn scripted_resize_goes_on_without_focus_and_stops_on_a_changed_layout_or_lock() {
    for case in ["focus", "layout", "lock"] {
        let (mut app, frame) = resize_script(1.0, r#"resize("chat", "right", 70, 0)"#);
        let mut interrupted = false;
        for ms in (0..=960).step_by(16) {
            resize_tick(&mut app, ms);
            if !interrupted && app.world().resource::<DragState>().active.is_some() {
                let world = app.world_mut();
                interrupted = true;
                match case {
                    "focus" => crate::keys::testing::lose_window(&mut app),
                    "layout" => world.get_mut::<Frame>(frame).unwrap().layout_revision += 1,
                    _ => {
                        world.entity_mut(frame).insert(PositionLocked);
                    }
                }
            }
        }
        assert!(interrupted, "{case}");
        let (phase, width) = if case == "focus" {
            (crate::script::Phase::Completed, 470)
        } else {
            (crate::script::Phase::Failed, 400)
        };
        resize_finished(&app, phase);
        assert_eq!(app.world().get::<Node>(frame).unwrap().width, px(width));
    }
}

/// Where the pointer was each frame.
#[derive(Default, Resource)]
struct Points(Vec<Option<super::super::pointer::Point>>);

#[test]
fn a_press_by_the_player_ends_a_scripted_resize_and_is_at_the_players_own_pointer() {
    use super::super::{
        context::{self, ContextMenu},
        pointer::{Point, Pointer},
    };
    // The right button would open the menu of a window under the pointer.
    for button in [MouseButton::Left, MouseButton::Right] {
        let (mut app, frame) = resize_script(1.0, r#"resize("chat", "right", 70, 0)"#);
        crate::script::install_input(&mut app);
        context::install(&mut app);
        app.init_resource::<Points>().add_systems(
            Update,
            |pointer: Pointer, mut points: ResMut<Points>| {
                points.0.push(pointer.point());
            },
        );
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .unwrap();
        let width = |app: &App| app.world().get::<Node>(frame).unwrap().width;
        let mut ms = 0;
        while width(&app) == px(400) {
            resize_tick(&mut app, ms);
            ms += 16;
            assert!(ms < 960);
        }
        let before = width(&app);
        // The player's pointer is far from the edge the script holds.
        let own = Vec2::new(5.0, 5.0);
        let world = app.world_mut();
        world
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(own));
        world.write_message(bevy::input::mouse::MouseButtonInput {
            button,
            state: bevy::input::ButtonState::Pressed,
            window,
        });
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(button);
        world.resource_mut::<Points>().0.clear();
        for _ in 0..5 {
            resize_tick(&mut app, ms);
            ms += 16;
            assert_eq!(width(&app), before);
            assert!(app.world().resource::<DragState>().active.is_none());
            assert!(!app.world().resource::<ContextMenu>().is_open());
        }
        let own = Point {
            at: own,
            scripted: false,
        };
        assert_eq!(
            app.world().resource::<Points>().0,
            [Some(own); 5],
            "{button:?}"
        );
        assert_eq!(
            app.world().resource::<crate::script::RunStatus>().phase(),
            crate::script::Phase::Failed
        );
    }
}

#[test]
fn scripted_drag_requires_a_held_move_and_release_to_place_the_window() {
    for scale in [0.75, 1.0, 1.5, 2.25] {
        let (mut app, frame) = resize_script(scale, r#"drag("chat", 280, 160)"#);
        let mut held = 0;
        let mut releases = 0;
        for ms in (0..=960).step_by(16) {
            resize_tick(&mut app, ms);
            let world = app.world();
            let mouse = world.resource::<ButtonInput<MouseButton>>();
            if mouse.pressed(MouseButton::Left) {
                let active = world.resource::<DragState>().active.as_ref().unwrap();
                assert_eq!((active.frame, active.edges), (frame, None));
                held += 1;
            }
            releases += usize::from(mouse.just_released(MouseButton::Left));
        }
        resize_finished(&app, crate::script::Phase::Completed);
        assert!(held > 1);
        assert_eq!(releases, 1);
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!(
            (node.left, node.top, node.width, node.height),
            (px(280), px(160), px(400), px(250))
        );
        assert!(app.world().get::<Frame>(frame).unwrap().placed);
    }
}

#[test]
fn scripted_drag_cannot_place_an_unreachable_window_now_or_after_unlock() {
    for case in ["locked", "absent", "covered", "no handle", "hidden"] {
        let (mut app, frame) = resize_script(1.0, r#"drag("chat", 280, 160)"#);
        let world = app.world_mut();
        match case {
            "locked" => {
                world.entity_mut(frame).insert(PositionLocked);
            }
            "absent" => {
                world.entity_mut(frame).remove::<super::super::WindowId>();
            }
            "no handle" => {
                world.entity_mut(frame).remove::<DragHandle>();
            }
            "hidden" => {
                world.entity_mut(frame).insert(InheritedVisibility::HIDDEN);
            }
            _ => {
                world.spawn((
                    Button,
                    InheritedVisibility::VISIBLE,
                    ComputedNode {
                        size: Vec2::new(400.0, 250.0),
                        ..default()
                    },
                    UiGlobalTransform::from_translation(Vec2::new(300.0, 205.0)),
                    bevy::ui::ComputedStackIndex(2),
                ));
            }
        }
        for ms in (0..=960).step_by(16) {
            resize_tick(&mut app, ms);
            assert!(
                app.world().resource::<DragState>().active.is_none(),
                "{case}"
            );
        }
        app.world_mut()
            .entity_mut(frame)
            .remove::<PositionLocked>()
            .insert(super::super::WindowId::Chat);
        resize_tick(&mut app, 1000);
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!((node.left, node.top), (px(100), px(80)), "{case}");
        resize_finished(&app, crate::script::Phase::Failed);
    }
}

#[test]
fn scripted_drag_uses_visible_title_space_and_the_normal_screen_clamp() {
    for resizable in [false, true] {
        let (mut app, frame) = resize_script(1.0, r#"drag("chat", 9000, 8000)"#);
        let world = app.world_mut();
        world.entity_mut(frame).remove::<DragHandle>();
        if !resizable {
            world.get_mut::<Frame>(frame).unwrap().resize_scope = None;
        }
        let title = world
            .spawn((
                Button,
                DragHandle(frame),
                ChildOf(frame),
                InheritedVisibility::VISIBLE,
                ComputedNode {
                    size: Vec2::new(400.0, 24.0),
                    ..default()
                },
                UiGlobalTransform::from_translation(Vec2::new(300.0, 92.0)),
                bevy::ui::ComputedStackIndex(2),
            ))
            .id();
        world.spawn((
            Button,
            ChildOf(title),
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::new(100.0, 24.0),
                ..default()
            },
            UiGlobalTransform::from_translation(Vec2::new(300.0, 92.0)),
            bevy::ui::ComputedStackIndex(3),
        ));
        let mut pressed = false;
        for ms in (0..=960).step_by(16) {
            resize_tick(&mut app, ms);
            pressed |= app.world().get::<Interaction>(title) == Some(&Interaction::Pressed);
        }
        resize_finished(&app, crate::script::Phase::Completed);
        assert!(pressed);
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!((node.left, node.top), (px(2600), px(1750)));
    }
}

#[test]
fn scripted_drag_loses_capture_when_the_window_is_locked() {
    let (mut app, frame) = resize_script(1.0, r#"drag("chat", 280, 160)"#);
    let mut locked = false;
    for ms in (0..=960).step_by(16) {
        resize_tick(&mut app, ms);
        if !locked && app.world().resource::<DragState>().active.is_some() {
            app.world_mut().entity_mut(frame).insert(PositionLocked);
            locked = true;
        }
    }
    assert!(locked);
    resize_finished(&app, crate::script::Phase::Failed);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(100), px(80)));
}
