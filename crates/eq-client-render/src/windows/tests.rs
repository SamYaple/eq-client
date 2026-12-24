use super::*;

#[test]
fn position_lock_rejects_new_drags_and_cancels_active_drags() {
    let mut app = crate::testing::app();
    app.add_systems(Update, input);
    let root = app
        .world_mut()
        .spawn((
            Node {
                left: px(100),
                top: px(100),
                ..default()
            },
            Frame::default(),
            ComputedNode {
                size: Vec2::splat(200.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            UiGlobalTransform::default(),
            PositionLocked,
        ))
        .id();
    app.world_mut()
        .spawn((DragHandle(root), Interaction::Pressed));
    app.world_mut()
        .query::<&mut Window>()
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::splat(150.0)));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    app.world_mut().resource_mut::<DragState>().active = Some(ActiveDrag {
        frame: root,
        cursor: Vec2::ZERO,
        origin: Vec2::ZERO,
        inverse_scale: 1.0,
        inverse: bevy::math::Affine2::IDENTITY,
        cursor_physical: Vec2::ZERO,
        scripted: false,
        basis: Mat2::IDENTITY,
        size: Vec2::splat(200.0),
        edges: None,
        layout_revision: 0,
        resize_scope: None,
        minimized: false,
    });
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    assert_eq!(app.world().get::<Node>(root).unwrap().left, px(100));
}

#[test]
fn a_skinned_window_minimizes_to_its_title_bar_and_back() {
    let mut node = Node {
        height: px(200),
        ..default()
    };
    let mut frame = Frame::default();
    frame.drawn_from_skin(&mut node, Some(18.0));
    frame.minimized = true;
    collapse_skinned(&mut node, &mut frame);
    assert_eq!((node.height, node.overflow), (px(18), Overflow::clip()));
    frame.minimized = false;
    collapse_skinned(&mut node, &mut frame);
    assert_eq!((node.height, node.overflow), (px(200), Overflow::visible()));
    // Drawn again while minimized, it stays minimized.
    frame.minimized = true;
    frame.drawn_from_skin(&mut node, Some(18.0));
    assert_eq!(node.height, px(18));
}

#[test]
fn a_fixture_placement_is_clamped_and_kept_by_the_layout() {
    let mut app = App::new();
    app.init_resource::<Moves>()
        .init_resource::<Layouts>()
        .add_systems(Update, (layout::remember, scripted_moves).chain());
    app.world_mut().spawn((
        Window {
            resolution: bevy::window::WindowResolution::new(800, 600),
            ..default()
        },
        PrimaryWindow,
    ));
    // This layout fixture seeds placement before the frame exists.
    app.world_mut()
        .resource_mut::<Moves>()
        .0
        .push((WindowId::Chat, Vec2::new(900.0, 40.0)));
    app.update();
    assert_eq!(app.world().resource::<Moves>().0.len(), 1);
    let frame = app
        .world_mut()
        .spawn((
            Node::default(),
            ComputedNode {
                size: Vec2::new(100.0, 50.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            Frame::default(),
            WindowId::Chat,
        ))
        .id();
    // A window drawn from the skin is dragged by its body, which keys
    // its placement as a title bar does.
    drag_anywhere(&mut app.world_mut().commands(), frame, WindowId::Chat);
    app.world_mut().flush();
    app.update();
    // It lands once the window opens, kept on screen, as a drag keeps it.
    assert_eq!(app.world().resource::<Moves>().0, []);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(700.0), px(40.0)));
    assert!(app.world().get::<Frame>(frame).unwrap().placed);
    // Its place is kept from the next frame on.
    app.update();
    let saved = app.world().resource::<Layouts>().0[&WindowId::Chat];
    assert!(saved.placed);
    assert_eq!(saved.edges[..2], [px(700.0), px(40.0)]);
}

/// A window without a drag surface can't be moved, and one whose surface has
/// another window's key forgets where it was put.
#[test]
fn every_window_of_the_hud_has_one_drag_surface_with_its_own_key() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = crate::testing::app();
    app.world_mut()
        .run_system_once(|mut commands: Commands| crate::hud::spawn(&mut commands))
        .unwrap();
    let world = app.world_mut();
    let surfaces: Vec<_> = world
        .query::<(&LayoutKey, &DragHandle)>()
        .iter(world)
        .map(|(key, handle)| (handle.0, key.0))
        .collect();
    let handles = world.query::<&DragHandle>().iter(world).count();
    let frames: Vec<_> = world
        .query_filtered::<(Entity, &WindowId), With<Frame>>()
        .iter(world)
        .map(|(frame, id)| (frame, *id))
        .collect();
    for id in [WindowId::Player, WindowId::Target, WindowId::Spells] {
        assert!(frames.iter().any(|(_, window)| *window == id), "{id:?}");
    }
    assert_eq!(handles, surfaces.len(), "a surface has no key");
    for (frame, id) in frames {
        let keys: Vec<_> = surfaces
            .iter()
            .filter(|(of, _)| *of == frame)
            .map(|(_, key)| *key)
            .collect();
        assert_eq!(keys, [id]);
    }
}

#[test]
fn a_fixture_placement_wins_over_a_rebuilt_windows_old_place() {
    let mut app = App::new();
    app.init_resource::<Moves>()
        .init_resource::<Layouts>()
        .add_systems(Update, (layout::remember, scripted_moves).chain());
    app.world_mut().spawn((
        Window {
            resolution: bevy::window::WindowResolution::new(800, 600),
            ..default()
        },
        PrimaryWindow,
    ));
    // The chat's frame from before zoning, which the player had placed.
    let old = app.world_mut().spawn_empty().id();
    app.world_mut().resource_mut::<Layouts>().0.insert(
        WindowId::Chat,
        layout::Saved {
            size: None,
            entity: old,
            edges: [px(10.0), px(20.0), Val::Auto, Val::Auto],
            margin: UiRect::default(),
            position_type: PositionType::Absolute,
            minimized: false,
            placed: true,
        },
    );
    // Supply the fixture placement before rebuilding the frame.
    app.world_mut()
        .resource_mut::<Moves>()
        .0
        .push((WindowId::Chat, Vec2::new(300.0, 200.0)));
    app.update();
    let frame = app
        .world_mut()
        .spawn((
            Node::default(),
            ComputedNode {
                size: Vec2::new(100.0, 50.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
            Frame::default(),
            WindowId::Chat,
        ))
        .id();
    drag_anywhere(&mut app.world_mut().commands(), frame, WindowId::Chat);
    app.world_mut().flush();
    app.update();
    // The new frame takes back the old place, then the move lands on it.
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(300.0), px(200.0)));
    app.update();
    let saved = app.world().resource::<Layouts>().0[&WindowId::Chat];
    assert_eq!(
        (saved.entity, saved.edges[..2].to_vec()),
        (frame, vec![px(300.0), px(200.0)])
    );
}

#[test]
fn scaled_drag_preserves_offset_clamps_to_viewport_and_cancels_on_focus_loss() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<DragState>()
        .add_systems(Update, input);
    let mut window = Window {
        focused: true,
        resolution: bevy::window::WindowResolution::new(800, 600).with_scale_factor_override(2.0),
        ..default()
    };
    window.set_physical_cursor_position(Some(bevy::math::DVec2::new(200.0, 150.0)));
    let window = app.world_mut().spawn((window, PrimaryWindow)).id();
    let frame = app
        .world_mut()
        .spawn((
            Node::default(),
            ComputedNode {
                size: Vec2::new(200.0, 100.0),
                inverse_scale_factor: 0.5,
                ..default()
            },
            UiGlobalTransform::from(bevy::math::Affine2::from_translation(Vec2::new(
                200.0, 150.0,
            ))),
            Frame::default(),
        ))
        .id();
    app.world_mut()
        .spawn((Interaction::Pressed, DragHandle(frame)));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(50.0), px(50.0)));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(240.0, 170.0)));
    app.update();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(70.0), px(60.0)));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(790.0, 590.0)));
    app.update();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(300.0), px(250.0)));
    crate::keys::testing::lose_window(&mut app);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
    app.update();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(300.0), px(250.0)));
}

#[test]
fn interactive_window_minimizes_and_restores_only_its_body() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<DragState>()
        .add_systems(Update, input);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((Window::default(), PrimaryWindow));
    let frame = app
        .world_mut()
        .spawn((
            Node {
                height: px(202),
                min_height: px(120),
                ..default()
            },
            ComputedNode::default(),
            UiGlobalTransform::default(),
            Frame::default(),
        ))
        .id();
    let title = app.world_mut().spawn((Node::default(), TitleBar)).id();
    let body = app
        .world_mut()
        .spawn(Node {
            display: Display::Grid,
            ..default()
        })
        .id();
    let hidden = app
        .world_mut()
        .spawn(Node {
            display: Display::None,
            ..default()
        })
        .id();
    let button = app
        .world_mut()
        .spawn((Interaction::None, Minimize(frame)))
        .id();
    app.world_mut()
        .entity_mut(frame)
        .add_children(&[title, body, hidden]);

    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::None
    );
    assert!(app.world().get::<Frame>(frame).unwrap().minimized);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.height, node.min_height), (Val::Auto, Val::Auto));

    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::Grid
    );
    assert_eq!(
        app.world().get::<Node>(hidden).unwrap().display,
        Display::None
    );
    assert_eq!(
        app.world().get::<Node>(title).unwrap().display,
        Display::Flex
    );
    assert_eq!(
        app.world().get::<Frame>(frame).unwrap().restored_display,
        []
    );
    assert!(!app.world().get::<Frame>(frame).unwrap().minimized);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.height, node.min_height), (px(202), px(120)));
    assert!(
        app.world()
            .get::<Frame>(frame)
            .unwrap()
            .restored_height
            .is_none()
    );
}

#[test]
fn scrolling_stops_at_the_end_of_the_content() {
    let node = ComputedNode {
        size: Vec2::new(100.0, 200.0),
        content_size: Vec2::new(100.0, 500.0),
        inverse_scale_factor: 1.0,
        ..default()
    };
    let mut position = ScrollPosition::default();
    scroll_by(&mut position, &node, -1000.0);
    assert!((position.y - 300.0).abs() < 0.001);
    scroll_by(&mut position, &node, 30.0);
    assert!((position.y - 270.0).abs() < 0.001);
    scroll_by(&mut position, &node, 1000.0);
    assert!(position.y.abs() < 0.001);
}

#[test]
fn frames_and_late_buttons_block_clicks_to_what_lies_beneath() {
    let mut app = App::new();
    app.add_systems(Update, block_clicks);
    let frame = app
        .world_mut()
        .spawn((Node::default(), Frame::default()))
        .id();
    let button = app.world_mut().spawn(Node::default()).id();
    app.world_mut().entity_mut(button).insert(Button);
    let text = app.world_mut().spawn(Node::default()).id();
    app.update();
    let policy = |entity| *app.world().get::<FocusPolicy>(entity).unwrap();
    assert_eq!(policy(frame), FocusPolicy::Block);
    assert_eq!(policy(button), FocusPolicy::Block);
    assert_eq!(policy(text), FocusPolicy::Pass);
}

fn progress_fixture(directory: Option<std::path::PathBuf>, skin: &str) -> (App, Entity) {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .settings_directory = directory;
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    let mut player = crate::online::testing::player(7);
    player.name = "Example".into();
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "ExampleWorld".into(),
        }],
    );
    crate::online::testing::admit(&mut online, 1, player);
    app.insert_resource(online)
        .init_resource::<Layouts>()
        .init_resource::<LayoutFiles>()
        .add_systems(
            Update,
            (
                crate::profile_files::follow,
                store::persist::<crate::chat::ChatState>,
                input,
                crate::hud::action_bar::update,
            )
                .chain(),
        )
        .add_systems(PostUpdate, layout::remember);
    layout::visibility_tests::install(&mut app);
    let frame = spawn_progress(&mut app);
    (app, frame)
}

fn spawn_progress(app: &mut App) -> Entity {
    use bevy::ecs::system::RunSystemOnce;
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::hud::action_bar::spawn(&mut commands);
        })
        .unwrap();
    app.update();
    app.world_mut()
        .query_filtered::<Entity, With<crate::hud::action_bar::ActionBar>>()
        .single(app.world())
        .unwrap()
}

fn progress_camp(app: &mut App, active: bool) {
    let status = if active {
        eq_client_core::CampStatus::Preparing
    } else {
        eq_client_core::CampStatus::Abandoned {
            by: eq_client_core::CampEnd::Moving,
        }
    };
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Camp(status)],
    );
    app.update();
}

// A measured UI rectangle is the input seam, as in the adjacent scaled-drag control.
fn progress_measure(app: &mut App, frame: Entity, scale: f32) -> Vec2 {
    let size = Vec2::new(300.0, 40.0);
    let at = Vec2::new(
        (1200.0 / scale - size.x) / 2.0,
        900.0 / scale - 232.0 - size.y,
    );
    app.world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .resolution =
        bevy::window::WindowResolution::new(1200, 900).with_scale_factor_override(scale);
    app.world_mut().entity_mut(frame).insert((
        ComputedNode {
            size: size * scale,
            inverse_scale_factor: 1.0 / scale,
            ..default()
        },
        UiGlobalTransform::from(bevy::math::Affine2::from_translation(
            (at + size / 2.0) * scale,
        )),
    ));
    app.update();
    at
}

fn progress_cursor(app: &mut App, cursor: Vec2) {
    app.world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .set_physical_cursor_position(Some(cursor.as_dvec2()));
}

fn progress_drag(app: &mut App, frame: Entity, scale: f32) -> Vec2 {
    let at = progress_measure(app, frame, scale);
    let cursor = (at + Vec2::splat(10.0)) * scale;
    progress_cursor(app, cursor);
    *app.world_mut().get_mut::<Interaction>(frame).unwrap() = Interaction::Pressed;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert_eq!(
        app.world()
            .resource::<DragState>()
            .active
            .as_ref()
            .map(|drag| drag.frame),
        Some(frame)
    );
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    progress_cursor(app, cursor + Vec2::new(40.0, 20.0) * scale);
    app.update();
    let expected = at + Vec2::new(40.0, 20.0);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!(
        (node.left, node.top, node.right, node.bottom),
        (px(expected.x), px(expected.y), Val::Auto, Val::Auto)
    );
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    assert!(app.world().get::<Frame>(frame).unwrap().placed());
    expected
}

#[test]
fn action_progress_uses_shared_drag_and_keeps_placement_through_cancel_and_reopen() {
    use bevy::ecs::system::RunSystemOnce;
    for scale in [1.0, 1.5] {
        let (mut app, frame) = progress_fixture(None, "default");
        let id = WindowId::named("action-progress").expect("distinct progress placement");
        assert_eq!(app.world().get::<WindowId>(frame), Some(&id));
        assert!(app.world().get::<ChildOf>(frame).is_none());
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!(
            (node.left, node.bottom, node.width, node.margin.left),
            (percent(50), px(232), px(300), px(-150))
        );
        assert_eq!(node.display, Display::None);
        assert!(app.world().get::<PositionLocked>(frame).is_some());
        progress_camp(&mut app, true);
        assert_eq!(
            app.world().get::<Node>(frame).unwrap().display,
            Display::Flex
        );
        let at = progress_drag(&mut app, frame, scale);
        progress_camp(&mut app, false);
        assert_eq!(
            app.world().get::<Node>(frame).unwrap().display,
            Display::None
        );
        assert!(app.world().get::<PositionLocked>(frame).is_some());
        // A withdrawn surface cannot acquire a new drag from stale interaction state.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(app.world().resource::<DragState>().active.is_none());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        progress_camp(&mut app, true);
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!((node.left, node.top), (px(at.x), px(at.y)));
        assert_eq!(
            app.world().resource::<Layouts>().0[&id].edges[..2],
            [px(at.x), px(at.y)]
        );
        app.world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(app.world_mut())
            .unwrap()
            .resolution
            .set_physical_resolution(250, 30);
        app.world_mut().run_system_once(layout::constrain).unwrap();
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!(
            (node.left, node.top),
            (px(0), px(0)),
            "shared reachable fit"
        );
    }
}

#[test]
fn action_progress_saved_restart_is_separate_from_cast_bar_and_other_profiles() {
    let scratch = crate::profile_files::Scratch::new();
    let directory = &scratch.0;
    let (mut app, frame) = progress_fixture(Some(directory.to_owned()), "default");
    let id = WindowId::named("action-progress").expect("distinct progress placement");
    progress_camp(&mut app, true);
    let at = progress_drag(&mut app, frame, 1.0);
    app.world_mut().write_message(AppExit::Success);
    app.update();
    let text = std::fs::read_to_string(directory.join("windows-ExampleWorld-Example.txt")).unwrap();
    assert!(text.lines().any(|line| line.ends_with("\taction-progress")));
    assert!(!text.lines().any(|line| line.ends_with("\tcast-bar")));
    drop(app);
    let (mut app, frame) = progress_fixture(Some(directory.to_owned()), "velious");
    progress_camp(&mut app, true);
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!((node.left, node.top), (px(at.x), px(at.y)));
    assert!(app.world().get::<Frame>(frame).unwrap().placed());
    assert!(app.world().get::<crate::skinned::Drawn>(frame).is_none());
    assert_eq!(id.official(), None);
    assert!(!WindowId::CastBar.describe().persists);
    assert!(
        !app.world()
            .resource::<Layouts>()
            .0
            .contains_key(&WindowId::CastBar)
    );
    // Zone entry removes the previous HUD roots. Keeping this frame alive
    // would make layout::remember record it again after loading Other.
    assert!(app.world().get::<crate::hud::HudRoot>(frame).is_some());
    assert!(app.world_mut().despawn(frame));
    let mut other = crate::online::testing::player(8);
    other.name = "Other".into();
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        2,
        other,
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<crate::profile_files::Profile>()
            .names(),
        Some(("Other", "ExampleWorld"))
    );
    assert!(!app.world().resource::<Layouts>().0.contains_key(&id));
    let fresh = spawn_progress(&mut app);
    assert!(!app.world().get::<Frame>(fresh).unwrap().placed());
    let node = app.world().get::<Node>(fresh).unwrap();
    assert_eq!(
        (node.left, node.bottom, node.margin.left),
        (percent(50), px(232), px(-150))
    );
    assert!(!app.world().resource::<Layouts>().0[&id].placed);
    drop(app);
}

#[test]
fn inactive_action_progress_is_hit_through_and_cancels_a_shared_drag() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, frame) = progress_fixture(None, "default");
    progress_camp(&mut app, true);
    let at = progress_measure(&mut app, frame, 1.0);
    let cursor = at + Vec2::splat(10.0);
    progress_cursor(&mut app, cursor);
    assert_eq!(
        app.world_mut()
            .run_system_once(move |ui: pointer::WorldUi| ui.top_at(cursor))
            .unwrap(),
        Some(frame)
    );
    *app.world_mut().get_mut::<Interaction>(frame).unwrap() = Interaction::Pressed;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_some());
    progress_camp(&mut app, false);
    app.update();
    assert!(app.world().resource::<DragState>().active.is_none());
    assert_eq!(
        app.world_mut()
            .run_system_once(move |ui: pointer::WorldUi| ui.top_at(cursor))
            .unwrap(),
        None
    );
    assert!(app.world().get::<PositionLocked>(frame).is_some());
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::hud::action_bar::ActionBar>>()
            .iter(app.world())
            .count(),
        1
    );
}
