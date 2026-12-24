use super::*;
use crate::controls_base::Interaction;

#[test]
fn a_size_saved_under_the_former_scope_moves_to_the_present_one() {
    for known in [true, false] {
        let mut app = App::new();
        app.init_resource::<Layouts>().add_systems(Update, remember);
        let (frame, _) = window(&mut app, 240.0);
        let mut state = app.world_mut().get_mut::<Frame>(frame).unwrap();
        state.sizing(Some(9), Vec2::new(400.0, 240.0), Vec2::ZERO);
        if known {
            state.formerly_scoped(7);
        }
        let saved = super::super::resize::Size {
            scope: 7,
            dimensions: Vec2::new(610.0, 320.0),
        };
        app.world_mut().resource_mut::<Layouts>().0.insert(
            super::super::WindowId::Chat,
            Saved {
                entity: Entity::PLACEHOLDER,
                edges: [px(41), px(63), Val::Auto, Val::Auto],
                margin: UiRect::ZERO,
                position_type: PositionType::Absolute,
                minimized: false,
                placed: true,
                size: Some(saved),
            },
        );
        app.update();
        let kept = app.world().resource::<Layouts>().0[&super::super::WindowId::Chat].size;
        let scope = if known { 9 } else { 7 };
        assert_eq!(kept, Some(super::super::resize::Size { scope, ..saved }));
        let width = app.world().get::<Node>(frame).unwrap().width;
        assert_eq!(width == px(610), known);
    }
}

#[test]
fn resize_size_restores_only_for_the_eligible_layout_and_keeps_full_minimized_height() {
    for scope in [Some(7), Some(8), None] {
        let mut app = App::new();
        app.init_resource::<Layouts>().add_systems(Update, remember);
        let (frame, _) = window(&mut app, 240.0);
        app.world_mut().get_mut::<Node>(frame).unwrap().width = px(400);
        app.world_mut().get_mut::<Frame>(frame).unwrap().sizing(
            scope,
            Vec2::new(400.0, 240.0),
            Vec2::ZERO,
        );
        app.world_mut().resource_mut::<Layouts>().0.insert(
            super::super::WindowId::Chat,
            Saved {
                entity: Entity::PLACEHOLDER,
                edges: [px(41), px(63), Val::Auto, Val::Auto],
                margin: UiRect::ZERO,
                position_type: PositionType::Absolute,
                minimized: true,
                placed: true,
                size: Some(super::super::resize::Size {
                    scope: 7,
                    dimensions: Vec2::new(610.0, 320.0),
                }),
            },
        );
        app.update();
        let node = app.world().get::<Node>(frame).unwrap();
        assert_eq!(node.width, if scope == Some(7) { px(610) } else { px(400) });
        let state = app.world().get::<Frame>(frame).unwrap();
        assert_eq!(
            state.restored_height,
            Some((if scope == Some(7) { px(320) } else { px(240) }, Val::Auto))
        );
        assert_eq!(state.size.unwrap().dimensions, Vec2::new(610.0, 320.0));
    }
}

#[test]
fn resize_profile_reset_removes_the_old_size_without_saving_collapsed_height() {
    let mut frame = Frame::default();
    frame.sizing(Some(7), Vec2::new(400.0, 240.0), Vec2::ZERO);
    frame.size = Some(super::super::resize::Size {
        scope: 7,
        dimensions: Vec2::new(610.0, 320.0),
    });
    let mut node = Node {
        width: px(610),
        height: px(320),
        ..default()
    };
    frame.drawn_from_skin(&mut node, Some(18.0));
    frame.minimized = true;
    super::super::collapse_skinned(&mut node, &mut frame);
    frame.clear_size(&mut node);
    assert_eq!((node.width, node.height), (px(400), px(18)));
    assert_eq!(frame.full_height(18.0), 240.0);
    assert!(frame.preferred_size().is_none());
}

#[test]
fn a_window_keeps_its_place_while_a_full_window_screen_lays_out_in_pixels() {
    // A 1920 by 1080 screen at 150%: 1280 by 720 units at the desktop's
    // scale, 1920 by 1080 while an official screen takes one unit to a
    // pixel (device_pixels).
    let mut app = App::new();
    app.add_systems(Update, constrain);
    app.world_mut().spawn((
        Window {
            resolution: bevy::window::WindowResolution::new(1920, 1080)
                .with_scale_factor_override(1.5),
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let panel = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(1000),
                top: px(600),
                ..default()
            },
            ComputedNode {
                size: Vec2::new(300.0, 150.0),
                inverse_scale_factor: 1.0 / 1.5,
                ..default()
            },
            Frame::default(),
            InheritedVisibility::VISIBLE,
        ))
        .id();
    let laid_out = |app: &mut App, scale: f32| {
        let mut computed = app.world_mut().get_mut::<ComputedNode>(panel).unwrap();
        computed.size = Vec2::new(200.0, 100.0) * scale;
        computed.inverse_scale_factor = scale.recip();
        app.update();
        let node = app.world().get::<Node>(panel).unwrap();
        (node.left, node.top)
    };
    let place = (px(1000), px(600));
    assert_eq!(laid_out(&mut app, 1.5), place);
    assert_eq!(laid_out(&mut app, 1.0), place);
    assert_eq!(laid_out(&mut app, 1.5), place);

    // A scroll position is in logical pixels, which the toggle leaves
    // alone: 1000 units of chat in a 300 unit view scroll 700 at either
    // scale, so a part-scrolled chat keeps its place and a chat at its
    // newest line stays there.
    let scrolled = |state: crate::chat::ChatState, scales: &[f32]| {
        let mut app = App::new();
        app.insert_resource(state)
            .add_systems(Update, crate::chat::scroll);
        let list = app
            .world_mut()
            .spawn((
                ComputedNode::default(),
                ScrollPosition::default(),
                crate::chat::Viewport,
            ))
            .id();
        scales
            .iter()
            .map(|&scale| {
                let mut computed = app.world_mut().get_mut::<ComputedNode>(list).unwrap();
                computed.size = Vec2::new(200.0, 300.0) * scale;
                computed.content_size = Vec2::new(200.0, 1000.0) * scale;
                computed.inverse_scale_factor = scale.recip();
                app.update();
                app.world().get::<ScrollPosition>(list).unwrap().y
            })
            .collect::<Vec<_>>()
    };
    let toggled = [1.5, 1.0, 1.5];
    for y in scrolled(crate::chat::ChatState::scrolled_for_tests(250.0), &toggled) {
        assert!((y - 250.0).abs() < 0.001, "{y}");
    }
    for y in scrolled(crate::chat::ChatState::default(), &toggled) {
        assert!((y - 700.0).abs() < 0.001, "{y}");
    }
}

#[test]
fn resizing_keeps_moved_panels_reachable_without_changing_default_anchors() {
    let mut app = App::new();
    app.add_systems(Update, constrain);
    let window = app
        .world_mut()
        .spawn((
            Window {
                resolution: bevy::window::WindowResolution::new(800, 600),
                ..default()
            },
            bevy::window::PrimaryWindow,
        ))
        .id();
    let panel = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(290),
                top: px(240),
                margin: UiRect::ZERO,
                ..default()
            },
            ComputedNode {
                size: Vec2::new(200.0, 100.0),
                inverse_scale_factor: 0.5,
                ..default()
            },
            Frame::default(),
            InheritedVisibility::VISIBLE,
        ))
        .id();
    let anchored = app
        .world_mut()
        .spawn((
            Node {
                left: percent(50),
                top: px(16),
                ..default()
            },
            ComputedNode::default(),
            Frame::default(),
            InheritedVisibility::VISIBLE,
        ))
        .id();
    app.update();
    assert_eq!(app.world().get::<Node>(panel).unwrap().left, px(290));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(600, 400);
    app.update();
    let node = app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(200), px(150)));
    // A panel larger than the viewport keeps its title at the top left.
    app.world_mut().get_mut::<ComputedNode>(panel).unwrap().size = Vec2::splat(900.0);
    app.update();
    let node = app.world().get::<Node>(panel).unwrap();
    assert_eq!((node.left, node.top), (px(0), px(0)));
    assert_eq!(app.world().get::<Node>(anchored).unwrap().left, percent(50));
}

fn window(app: &mut App, height: f32) -> (Entity, Entity) {
    let frame = app
        .world_mut()
        .spawn((
            Node {
                height: px(height),
                ..default()
            },
            Frame::default(),
        ))
        .id();
    let title = app
        .world_mut()
        .spawn((
            Node::default(),
            TitleBar,
            LayoutKey(super::super::WindowId::Chat),
            DragHandle(frame),
        ))
        .id();
    let body = app
        .world_mut()
        .spawn(Node {
            display: Display::Grid,
            ..default()
        })
        .id();
    app.world_mut()
        .entity_mut(frame)
        .add_children(&[title, body]);
    (frame, body)
}

#[test]
fn scripts_restore_position_without_an_old_minimized_state() {
    let mut app = App::new();
    app.init_resource::<Layouts>().add_systems(Update, remember);
    let (frame, body) = window(&mut app, 240.0);
    let world = app.world_mut();
    world.query::<&mut LayoutKey>().single_mut(world).unwrap().0 = super::super::WindowId::Scripts;
    world.resource_mut::<Layouts>().0.insert(
        super::super::WindowId::Scripts,
        Saved {
            size: None,
            entity: Entity::PLACEHOLDER,
            edges: [px(41), px(63), Val::Auto, Val::Auto],
            margin: UiRect::ZERO,
            position_type: PositionType::Absolute,
            minimized: true,
            placed: true,
        },
    );
    app.update();
    let node = app.world().get::<Node>(frame).unwrap();
    assert_eq!(
        (node.left, node.top, node.height),
        (px(41), px(63), px(240))
    );
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::Grid
    );
    assert!(!app.world().get::<Frame>(frame).unwrap().minimized);
    assert!(!app.world().resource::<Layouts>().0[&super::super::WindowId::Scripts].minimized);
}

#[test]
fn replacement_uses_saved_placement_but_its_own_body_and_dimensions() {
    let mut app = App::new();
    app.init_resource::<Layouts>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<super::super::DragState>()
        .add_systems(Update, (super::super::input, remember).chain());
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let (old, _) = window(&mut app, 200.0);
    {
        let mut node = app.world_mut().get_mut::<Node>(old).unwrap();
        node.position_type = PositionType::Absolute;
        node.left = px(71);
        node.top = px(93);
        node.right = Val::Auto;
    }
    app.world_mut().get_mut::<Frame>(old).unwrap().minimized = true;
    app.update();
    app.world_mut().despawn(old);
    let (new, body) = window(&mut app, 240.0);
    app.update();
    let node = app.world().get::<Node>(new).unwrap();
    assert_eq!(
        (node.left, node.top, node.height),
        (px(71), px(93), Val::Auto)
    );
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::None
    );
    let frame = app.world().get::<Frame>(new).unwrap();
    assert_eq!(frame.restored_height, Some((px(240), Val::Auto)));
    assert_eq!(frame.restored_display, vec![(body, Display::Grid)]);
    app.update();
    assert_eq!(
        app.world().get::<Frame>(new).unwrap().restored_height,
        Some((px(240), Val::Auto))
    );
    assert_eq!(app.world().resource::<Layouts>().0.len(), 1);
    let minimize = app
        .world_mut()
        .spawn((Interaction::None, super::super::Minimize(new)))
        .id();
    crate::clicks::testing::click(&mut app, minimize);
    assert_eq!(app.world().get::<Node>(new).unwrap().height, px(240));
    assert_eq!(
        app.world().get::<Node>(body).unwrap().display,
        Display::Grid
    );
    assert!(!app.world().get::<Frame>(new).unwrap().minimized);
}

mod apart {
    use super::super::apart::{free_position, on_screen, overlaps};
    use super::super::constrain;
    use crate::windows::{ActiveDrag, DragState, Frame, WindowId, menu::Launcher, put};
    use bevy::{ecs::system::RunSystemOnce, prelude::*, window::PrimaryWindow};

    // Supply the measured physical rectangles directly. No renderer, App or
    // layout schedule is needed to exercise the real constraint system.
    fn scene(w: u32, h: u32) -> World {
        let mut world = World::new();
        world.init_resource::<crate::options::OptionsState>();
        world.spawn((
            Window {
                resolution: (w, h).into(),
                ..default()
            },
            PrimaryWindow,
        ));
        world
    }

    /// What the layout makes of these edges: it rounds each to a whole pixel.
    fn measured(edges: Rect, scale: f32) -> impl Bundle {
        let rect = Rect::from_corners(edges.min.round(), edges.max.round());
        (
            ComputedNode {
                size: rect.size(),
                unrounded_size: edges.size(),
                inverse_scale_factor: scale.recip(),
                ..default()
            },
            UiGlobalTransform::from_translation(rect.center()),
            InheritedVisibility::VISIBLE,
        )
    }

    fn frame(world: &mut World, id: WindowId, rect: Rect, scale: f32) -> Entity {
        let mut node = Node {
            position_type: PositionType::Absolute,
            top: px(rect.min.y / scale),
            ..default()
        };
        if id == WindowId::ShortEffects {
            node.right = px(0);
        } else {
            node.left = px(rect.min.x / scale);
        }
        world
            .spawn((
                node,
                measured(rect, scale),
                id,
                Frame::default(),
                crate::skinned::Drawn::default(),
            ))
            .id()
    }

    fn edges(world: &World, entity: Entity) -> [Val; 4] {
        let node = world.get::<Node>(entity).unwrap();
        [node.left, node.top, node.right, node.bottom]
    }

    fn pack_scene(
        slot: i32,
        owner: WindowId,
        visible: bool,
        bag_slot: i32,
        width: u32,
    ) -> (World, Entity) {
        let mut world = scene(width, 500);
        let inventory = frame(
            &mut world,
            WindowId::Inventory,
            Rect::new(0., 0., 300., 500.),
            1.,
        );
        let parent = if owner == WindowId::Inventory {
            inventory
        } else {
            frame(&mut world, owner, Rect::new(0., 0., 300., 500.), 1.)
        };
        world.spawn((
            crate::inventory::SlotButton(eq_client_core::inventory::InventorySlot(slot)),
            Node::default(),
            measured(Rect::new(180., 200., 220., 240.), 1.),
            if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
            ChildOf(parent),
        ));
        let bag = frame(
            &mut world,
            WindowId::Bag(bag_slot),
            Rect::new(150., 100., 250., 400.),
            1.,
        );
        world.run_system_once(constrain).unwrap();
        (world, bag)
    }

    #[test]
    fn only_visible_inventory_pack_buttons_displace_an_unplaced_carried_bag() {
        for slot in 22..=29 {
            let (world, bag) = pack_scene(slot, WindowId::Inventory, true, slot, 800);
            assert_eq!(
                edges(&world, bag),
                [px(301.), px(100.), Val::Auto, Val::Auto]
            );
            assert!(!world.get::<Frame>(bag).unwrap().placed());
        }
        for (slot, owner, visible, bag_slot, width) in [
            (22, WindowId::Player, true, 22, 800),
            (22, WindowId::Inventory, false, 22, 800),
            (21, WindowId::Inventory, true, 22, 800),
            (22, WindowId::Inventory, true, 2000, 800),
            (22, WindowId::Inventory, true, 22, 300),
        ] {
            let (world, bag) = pack_scene(slot, owner, visible, bag_slot, width);
            assert_eq!(
                edges(&world, bag),
                [px(150.), px(100.), Val::Auto, Val::Auto]
            );
        }
    }

    #[test]
    fn untouched_compass_clears_the_spell_bar_by_one_physical_pixel() {
        for (width, height, scale) in [(800, 600, 1.), (1000, 900, 1.), (1200, 900, 1.5)] {
            let mut world = scene(width, height);
            ready_launcher(&mut world);
            let panel =
                |w, h, y| Rect::from_corners(Vec2::new(0., y) * scale, Vec2::new(w, h) * scale);
            let spells = frame(&mut world, WindowId::Spells, panel(130., 240., 25.), scale);
            let compass = frame(&mut world, WindowId::Compass, panel(106., 56., 24.), scale);
            let fixed = edges(&world, spells);
            world.run_system_once(constrain).unwrap();
            assert_eq!(
                edges(&world, compass),
                [
                    px((130. * scale + 1.) * scale.recip()),
                    px(24),
                    Val::Auto,
                    Val::Auto
                ]
            );
            assert_eq!(edges(&world, spells), fixed);
            assert!(!world.get::<Frame>(compass).unwrap().placed());
        }
    }

    #[test]
    fn compass_keeps_explicit_clear_hidden_or_crowded_positions() {
        for case in [
            "placed",
            "minimized",
            "clear",
            "hidden",
            "crowded",
            "disabled",
        ] {
            let mut world = scene(800, 600);
            ready_launcher(&mut world);
            let y = if case == "clear" { 235. } else { 25. };
            let spells = frame(
                &mut world,
                WindowId::Spells,
                Rect::new(0., y, 130., y + 215.),
                1.,
            );
            let compass = frame(
                &mut world,
                WindowId::Compass,
                Rect::new(0., 24., 106., 56.),
                1.,
            );
            match case {
                "placed" => world.get_mut::<Frame>(compass).unwrap().placed = true,
                "minimized" => world.get_mut::<Frame>(compass).unwrap().minimized = true,
                "hidden" => {
                    world.entity_mut(spells).insert(Visibility::Hidden);
                }
                "crowded" => {
                    frame(
                        &mut world,
                        WindowId::Chat,
                        Rect::new(0., 0., 800., 600.),
                        1.,
                    );
                }
                "disabled" => {
                    world.remove_resource::<crate::options::OptionsState>();
                }
                _ => {}
            }
            let before = edges(&world, compass);
            world.run_system_once(constrain).unwrap();
            assert_eq!(edges(&world, compass), before, "{case}");
        }
    }

    #[test]
    fn visible_chat_and_target_each_displace_only_automatic_effects() {
        for (id, obstacle, origin, destination) in [
            (
                WindowId::Chat,
                Rect::new(175., 400., 596., 600.),
                Vec2::new(184., 225.),
                Vec2::new(184., 24.),
            ),
            (
                WindowId::Target,
                Rect::new(730., 662., 1000., 727.),
                Vec2::new(745., 525.),
                Vec2::new(529., 525.),
            ),
        ] {
            for placed in [false, true] {
                let mut world = if id == WindowId::Chat {
                    scene(800, 600)
                } else {
                    scene(1000, 900)
                };
                let other = frame(&mut world, id, obstacle, 1.);
                world.get_mut::<Frame>(other).unwrap().placed = true;
                let fixed = edges(&world, other);
                let column = Rect::from_corners(origin, origin + Vec2::new(200., 375.));
                let effects = frame(&mut world, WindowId::Effects, column, 1.);
                world.get_mut::<Frame>(effects).unwrap().placed = placed;
                let before = edges(&world, effects);
                world.entity_mut(other).insert(Visibility::Hidden);
                ready_launcher(&mut world);
                world.run_system_once(constrain).unwrap();
                assert_eq!(edges(&world, effects), before);
                world.entity_mut(other).insert(Visibility::Inherited);
                world.run_system_once(constrain).unwrap();
                let at = if placed { origin } else { destination };
                assert_eq!(
                    edges(&world, effects),
                    [px(at.x), px(at.y), Val::Auto, Val::Auto]
                );
                assert_eq!(edges(&world, other), fixed);
                assert_eq!(world.get::<Frame>(effects).unwrap().placed(), placed);
            }
        }
    }

    #[test]
    fn the_full_effects_frame_waits_for_room_between_other_windows() {
        let mut world = scene(800, 600);
        // The numbered strip occupies only the right edge of the full frame.
        let column = Rect::new(184., 225., 384., 600.);
        let effects = frame(&mut world, WindowId::Effects, column, 1.);
        let actions = frame(
            &mut world,
            WindowId::ActionsWindow,
            Rect::new(384., 224., 528., 399.),
            1.,
        );
        for (id, rect) in [
            (WindowId::Player, Rect::new(530., 0., 800., 65.)),
            (WindowId::Group, Rect::new(544., 138., 800., 353.)),
            (WindowId::Target, Rect::new(530., 362., 800., 427.)),
            (WindowId::Chat, Rect::new(175., 400., 596., 600.)),
            (WindowId::Actions, Rect::new(0., 290., 215., 505.)),
            (WindowId::Spells, Rect::new(0., 25., 130., 240.)),
        ] {
            frame(&mut world, id, rect, 1.);
        }
        let launcher = Rect::new(746., 546., 788., 588.);
        world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
        let before = edges(&world, effects);
        world.run_system_once(constrain).unwrap();
        assert_eq!(edges(&world, effects), before);
        world.entity_mut(actions).insert(Visibility::Hidden);
        world.run_system_once(constrain).unwrap();
        let [Val::Px(x), Val::Px(y), ..] = edges(&world, effects) else {
            panic!("Effects lost its top-left anchor");
        };
        let moved = Rect::from_corners(Vec2::new(x, y), Vec2::new(x, y) + column.size());
        assert!(on_screen(moved, Vec2::new(800., 600.)));
        assert!(!overlaps(moved, Rect::new(175., 400., 596., 600.)));
        assert!(!overlaps(moved, Rect::new(0., 290., 215., 505.)));
        assert!(!world.get::<Frame>(effects).unwrap().placed());
    }

    /// Velious at 800 by 600: one large gap has to hold both Actions and the
    /// full Effects frame, beside the compass. The nearest place for Actions
    /// would leave Effects lying on the chat window.
    #[test]
    fn automatic_windows_leave_each_other_room_however_often_one_reopens() {
        const ACTIONS: Rect = Rect {
            min: Vec2::new(656., 413.),
            max: Vec2::new(800., 588.),
        };
        let viewport = Vec2::new(800., 600.);
        let mut world = scene(800, 600);
        world.insert_resource(crate::windows::Covered(true));
        let constrain = world.register_system(constrain);
        let effects = frame(
            &mut world,
            WindowId::Effects,
            Rect::new(184., 225., 384., 600.),
            1.,
        );
        let compass = frame(
            &mut world,
            WindowId::Compass,
            Rect::new(0., 24., 106., 56.),
            1.,
        );
        let mut fixed = [
            (WindowId::Player, Rect::new(530., 0., 800., 65.)),
            (WindowId::Group, Rect::new(544., 138., 800., 353.)),
            (WindowId::Target, Rect::new(530., 362., 800., 427.)),
            (WindowId::Chat, Rect::new(175., 400., 596., 600.)),
            (WindowId::Actions, Rect::new(0., 290., 215., 505.)),
            (WindowId::Spells, Rect::new(0., 25., 130., 240.)),
        ]
        .map(|(id, rect)| {
            frame(&mut world, id, rect, 1.);
            rect
        })
        .to_vec();
        let launcher = Rect::new(746., 546., 788., 588.);
        world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
        fixed.push(launcher);
        let settle = |world: &mut World, entities: &[Entity]| {
            for _ in 0..5 {
                world.run_system(constrain).unwrap();
                for &entity in entities {
                    let result = projected(world, entity, viewport);
                    *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                        UiGlobalTransform::from_translation(result.center());
                }
            }
        };
        let clear = |rects: &[Rect]| {
            for (index, rect) in rects.iter().enumerate() {
                assert!(on_screen(*rect, viewport), "{rects:?}");
                for other in rects[index + 1..].iter().chain(&fixed) {
                    assert!(!overlaps(*rect, *other), "{rect:?} {other:?}");
                }
            }
        };

        let mut actions = frame(&mut world, WindowId::ActionsWindow, ACTIONS, 1.);
        settle(&mut world, &[effects, compass, actions]);
        let first = [effects, compass, actions].map(|entity| projected(&world, entity, viewport));
        clear(&first);
        world.insert_resource(crate::windows::Covered(false));
        settle(&mut world, &[effects, compass, actions]);
        for hide_effects in [false, true, false] {
            // Nothing moves while Actions is closed, it opens again in its own
            // place, and nothing is saved as the player's.
            world.despawn(actions);
            if hide_effects {
                world.entity_mut(effects).insert(Visibility::Hidden);
            }
            settle(&mut world, &[effects, compass]);
            world.entity_mut(effects).insert(Visibility::Inherited);
            clear(&[effects, compass].map(|entity| projected(&world, entity, viewport)));
            actions = frame(&mut world, WindowId::ActionsWindow, ACTIONS, 1.);
            settle(&mut world, &[effects, compass, actions]);
            assert_eq!(
                [effects, compass, actions].map(|entity| projected(&world, entity, viewport)),
                first
            );
            for entity in [effects, compass, actions] {
                assert!(!world.get::<Frame>(entity).unwrap().placed());
            }
        }

        // A place the player gave Effects is never taken back. Here it covers
        // every gap Actions could use, so Actions stays where it opens.
        world.despawn(actions);
        let chosen = Rect::new(216., 24., 416., 399.);
        world.get_mut::<Frame>(effects).unwrap().placed = true;
        {
            let mut node = world.get_mut::<Node>(effects).unwrap();
            node.left = px(chosen.min.x);
            node.top = px(chosen.min.y);
        }
        settle(&mut world, &[effects, compass]);
        let actions = frame(&mut world, WindowId::ActionsWindow, ACTIONS, 1.);
        settle(&mut world, &[effects, compass, actions]);
        assert_eq!(projected(&world, effects, viewport), chosen);
        assert_eq!(projected(&world, actions, viewport), ACTIONS);
    }

    /// Runs the arrangement until nothing moves, and tells where the windows
    /// lie.
    fn arranged<const N: usize>(world: &mut World, windows: [Entity; N]) -> [Rect; N] {
        let viewport = world
            .query::<&Window>()
            .single(world)
            .unwrap()
            .physical_size()
            .as_vec2();
        // One system, as it remembers what it placed.
        let system = if let Some(system) = world.get_resource::<Arrangement>() {
            system.0
        } else {
            let system = world.register_system(constrain);
            world.insert_resource(Arrangement(system));
            system
        };
        for _ in 0..5 {
            world.run_system(system).unwrap();
            for window in windows {
                let place = projected(world, window, viewport);
                *world.get_mut::<UiGlobalTransform>(window).unwrap() =
                    UiGlobalTransform::from_translation(place.center());
            }
        }
        windows.map(|window| projected(world, window, viewport))
    }

    #[derive(Resource)]
    struct Arrangement(bevy::ecs::system::SystemId);

    const BESIDE_INVENTORY: [WindowId; 5] = [
        WindowId::Merchant,
        WindowId::Bank,
        WindowId::Give,
        WindowId::Trade,
        WindowId::Loot,
    ];

    #[test]
    fn a_window_the_inventory_opens_with_opens_beside_it() {
        let inventory_place = Rect::new(280., 300., 708., 760.);
        let place = Rect::new(300., 200., 650., 700.);
        let chat = Rect::new(500., 700., 1000., 900.);
        for id in BESIDE_INVENTORY {
            let mut world = scene(1600, 900);
            ready_launcher(&mut world);
            let chat_window = frame(&mut world, WindowId::Chat, chat, 1.);
            // Both together, twice.
            let mut first = None;
            for _ in 0..2 {
                let windows = [
                    frame(&mut world, id, place, 1.),
                    frame(&mut world, WindowId::Inventory, inventory_place, 1.),
                    chat_window,
                ];
                let places = arranged(&mut world, windows);
                assert_eq!(places[1], inventory_place, "{id:?}");
                assert_eq!(places[2], chat, "{id:?}");
                assert_eq!(places[0], Rect::new(709., 200., 1059., 700.), "{id:?}");
                assert_eq!(*first.get_or_insert(places), places, "{id:?}");
                for window in &windows[..2] {
                    assert!(!world.get::<Frame>(*window).unwrap().placed());
                    world.despawn(*window);
                }
                arranged(&mut world, [chat_window]);
            }
            // Without the inventory the window opens where the skin puts it.
            let mut world = scene(1600, 900);
            ready_launcher(&mut world);
            let window = frame(&mut world, id, place, 1.);
            assert_eq!(arranged(&mut world, [window]), [place]);
            // The inventory then opens beside the one that is open.
            let inventory = frame(&mut world, WindowId::Inventory, inventory_place, 1.);
            let [window, inventory] = arranged(&mut world, [window, inventory]);
            assert_eq!(window, place);
            assert!(!overlaps(window, inventory), "{inventory:?}");
        }
    }

    #[test]
    fn the_inventory_makes_room_only_where_the_other_window_finds_none() {
        let place = Rect::new(200., 0., 550., 500.);
        let inventory_place = Rect::new(200., 50., 628., 510.);
        let mut world = scene(800, 600);
        ready_launcher(&mut world);
        let windows = [
            frame(&mut world, WindowId::Merchant, place, 1.),
            frame(&mut world, WindowId::Inventory, inventory_place, 1.),
        ];
        let [merchant, inventory] = arranged(&mut world, windows);
        assert!(!overlaps(merchant, inventory), "{merchant:?} {inventory:?}");
        for place in [merchant, inventory] {
            assert!(on_screen(place, Vec2::new(800., 600.)), "{place:?}");
        }
        // No screen this small holds both.
        let mut world = scene(640, 600);
        ready_launcher(&mut world);
        let windows = [
            frame(&mut world, WindowId::Merchant, place, 1.),
            frame(&mut world, WindowId::Inventory, inventory_place, 1.),
        ];
        assert_eq!(arranged(&mut world, windows), [place, inventory_place]);
    }

    /// The bank opened once, then the player dragged the inventory over its
    /// place while it was closed.
    #[test]
    fn a_window_that_opens_again_leaves_what_the_player_put_on_its_place() {
        let bank_place = Rect::new(0., 25., 208., 395.);
        let mut world = scene(1600, 900);
        ready_launcher(&mut world);
        let inventory = Rect::new(300., 50., 728., 510.);
        let windows = [
            frame(&mut world, WindowId::Bank, bank_place, 1.),
            frame(&mut world, WindowId::Inventory, inventory, 1.),
        ];
        assert_eq!(arranged(&mut world, windows), [bank_place, inventory]);
        world.despawn(windows[0]);
        arranged(&mut world, [windows[1]]);
        let entity = windows[1];
        world
            .run_system_once(move |mut frames: Query<(&mut Node, &mut Frame)>| {
                let (mut node, mut state) = frames.get_mut(entity).unwrap();
                put(
                    &mut node,
                    &mut state,
                    Vec2::new(0., 50.),
                    Vec2::new(1172., 440.),
                );
            })
            .unwrap();
        let [dragged] = arranged(&mut world, [entity]);
        assert_eq!(dragged, Rect::new(0., 50., 428., 510.));
        let bank = frame(&mut world, WindowId::Bank, bank_place, 1.);
        let [bank, inventory] = arranged(&mut world, [bank, entity]);
        assert_eq!(inventory, dragged);
        assert!(!overlaps(bank, inventory), "{bank:?}");
    }

    #[test]
    fn a_window_the_player_put_over_the_inventory_stays() {
        let inventory_place = Rect::new(280., 300., 708., 760.);
        let place = Rect::new(300., 200., 650., 700.);
        for (merchant_placed, inventory_placed) in [(true, true), (true, false), (false, true)] {
            let mut world = scene(1600, 900);
            ready_launcher(&mut world);
            let windows = [
                frame(&mut world, WindowId::Merchant, place, 1.),
                frame(&mut world, WindowId::Inventory, inventory_place, 1.),
            ];
            for (window, placed) in windows.into_iter().zip([merchant_placed, inventory_placed]) {
                world.get_mut::<Frame>(window).unwrap().placed = placed;
            }
            let [merchant, inventory] = arranged(&mut world, windows);
            if merchant_placed {
                assert_eq!(merchant, place);
            }
            if inventory_placed {
                assert_eq!(inventory, inventory_place);
            }
            assert_eq!(
                overlaps(merchant, inventory),
                merchant_placed && inventory_placed
            );
        }
    }

    /// Velious at 800 by 600, with the official first-run places. They put the
    /// chat over the hotbar and target windows, and no gap holds the chat until
    /// the target moves. The skin can also finish a window after others have
    /// settled in the gap it needs. They then make room, while the loading
    /// screen still hides them all.
    #[test]
    fn automatic_windows_take_the_same_clear_places_in_whatever_order_they_open() {
        let viewport = Vec2::new(800., 600.);
        let windows = [
            (WindowId::Target, Rect::new(530., 362., 800., 427.)),
            (WindowId::Chat, Rect::new(175., 400., 596., 600.)),
            (WindowId::Effects, Rect::new(576., 225., 776., 600.)),
            (WindowId::Compass, Rect::new(0., 24., 106., 56.)),
            (WindowId::ActionsWindow, Rect::new(656., 413., 800., 588.)),
        ];
        let fixed = [
            (WindowId::Player, Rect::new(530., 0., 800., 65.)),
            (WindowId::Group, Rect::new(544., 138., 800., 353.)),
            (WindowId::Actions, Rect::new(0., 290., 215., 505.)),
            (WindowId::Spells, Rect::new(0., 25., 130., 240.)),
        ];
        let launcher = Rect::new(746., 546., 788., 588.);
        let orders = (0..5_usize.pow(5))
            .map(|code| [0, 1, 2, 3, 4].map(|digit| code / 5_usize.pow(digit) % 5))
            .filter(|order| (0..5).all(|window| order.contains(&window)));
        let mut first = None;
        for order in orders {
            let mut world = scene(800, 600);
            world.insert_resource(crate::windows::Covered(true));
            for (id, rect) in fixed {
                frame(&mut world, id, rect, 1.);
            }
            world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
            let constrain = world.register_system(constrain);
            let mut open = std::collections::BTreeMap::new();
            for index in order {
                let (id, rect) = windows[index];
                open.insert(index, frame(&mut world, id, rect, 1.));
                for _ in 0..8 {
                    world.run_system(constrain).unwrap();
                    for &entity in open.values() {
                        let result = projected(&world, entity, viewport);
                        *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                            UiGlobalTransform::from_translation(result.center());
                    }
                }
            }
            let places: Vec<_> = open
                .values()
                .map(|&entity| projected(&world, entity, viewport))
                .collect();
            let others = fixed.map(|(_, rect)| rect).into_iter().chain([launcher]);
            let all: Vec<_> = places.iter().copied().chain(others).collect();
            for (index, rect) in places.iter().enumerate() {
                assert!(on_screen(*rect, viewport), "{order:?} {places:?}");
                for other in &all[index + 1..] {
                    assert!(!overlaps(*rect, *other), "{order:?} {places:?}");
                }
            }
            assert_eq!(
                *first.get_or_insert_with(|| places.clone()),
                places,
                "{order:?}"
            );
        }
        assert!(first.is_some());
    }

    /// A window stands in a gap another one could open in. It stays there, and
    /// the one that opens looks for room.
    #[test]
    fn a_window_that_opens_leaves_the_one_in_its_gap_alone() {
        for (effects, id, opening) in [
            (
                Rect::new(500., 100., 610., 448.),
                WindowId::ActionsWindow,
                Rect::new(100., 100., 224., 500.),
            ),
            (
                Rect::new(500., 100., 709., 476.),
                WindowId::Compass,
                Rect::new(150., 290., 255., 321.),
            ),
        ] {
            let viewport = Vec2::new(800., 600.);
            let mut world = scene(800, 600);
            let chat = Rect::new(300., 0., 800., 600.);
            let entity = frame(&mut world, WindowId::Chat, chat, 1.);
            world.get_mut::<Frame>(entity).unwrap().placed = true;
            let launcher = Rect::new(746., 546., 788., 588.);
            world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
            let first = frame(&mut world, WindowId::Effects, effects, 1.);
            let constrain = world.register_system(constrain);
            let settle = |world: &mut World, entities: &[Entity]| {
                for _ in 0..5 {
                    world.run_system(constrain).unwrap();
                    for &entity in entities {
                        let result = projected(world, entity, viewport);
                        *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                            UiGlobalTransform::from_translation(result.center());
                    }
                }
            };
            settle(&mut world, &[first]);
            let gap = projected(&world, first, viewport);
            assert!(!overlaps(gap, chat) && overlaps(gap, opening), "{gap:?}");
            for _ in 0..3 {
                let other = frame(&mut world, id, opening, 1.);
                settle(&mut world, &[first, other]);
                let [stays, opened] =
                    [first, other].map(|entity| projected(&world, entity, viewport));
                assert_eq!(stays, gap, "{id:?}");
                assert!(on_screen(opened, viewport), "{opened:?}");
                assert!(
                    !overlaps(opened, chat) && !overlaps(opened, gap),
                    "{opened:?}"
                );
                world.despawn(other);
                settle(&mut world, &[first]);
                assert_eq!(projected(&world, first, viewport), gap);
            }
        }
    }

    /// The default skin at 1280 by 720. A bag that opens over an arranged
    /// window used to send that one and others looking for new places.
    #[test]
    fn windows_on_screen_stay_where_they_are_as_others_open_and_close() {
        let viewport = Vec2::new(1280., 720.);
        let mut world = scene(1280, 720);
        world.insert_resource(crate::windows::Covered(true));
        let launcher = Rect::new(1226., 666., 1268., 708.);
        world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
        let constrain = world.register_system(constrain);
        let settle = |world: &mut World, open: &[Entity]| {
            for _ in 0..12 {
                world.run_system(constrain).unwrap();
                for &entity in open {
                    let result = projected(world, entity, viewport);
                    *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                        UiGlobalTransform::from_translation(result.center());
                }
            }
            open.iter()
                .map(|&entity| projected(world, entity, viewport))
                .collect::<Vec<_>>()
        };
        let sized =
            |x: f32, y: f32, width: f32, height: f32| Rect::new(x, y, x + width, y + height);
        let group = sized(1155., 554., 147., 204.);
        let windows = [
            (WindowId::Player, sized(1133., 479., 147., 92.)),
            (WindowId::Actions, sized(0., 430., 96., 260.)),
            (WindowId::Target, sized(1133., 429., 147., 50.)),
            (WindowId::Group, group),
            (WindowId::ActionsWindow, sized(94., 525., 124., 187.)),
            (WindowId::Spells, sized(3., 2., 48., 290.)),
            (WindowId::Chat, sized(363., 494., 421., 200.)),
            (WindowId::Compass, sized(571., 2., 98., 24.)),
            (WindowId::Effects, sized(1147., 260., 133., 395.)),
        ];
        let mut open = windows
            .map(|(id, rect)| frame(&mut world, id, rect, 1.))
            .to_vec();
        settle(&mut world, &open);
        world.insert_resource(crate::windows::Covered(false));
        let seen = settle(&mut world, &open);
        assert_ne!(seen[3], group, "the group window made room");

        // The inventory, and a backpack that opens over its bag slots.
        let inventory = frame(
            &mut world,
            WindowId::Inventory,
            sized(300., 0., 420., 480.),
            1.,
        );
        world.spawn((
            crate::inventory::SlotButton(eq_client_core::inventory::InventorySlot(22)),
            Node::default(),
            measured(Rect::new(320., 200., 360., 240.), 1.),
            ChildOf(inventory),
        ));
        for over in seen.clone() {
            let opens = Rect::from_corners(over.min, over.min + Vec2::new(140., 200.));
            let bag = frame(&mut world, WindowId::Bag(22), opens, 1.);
            open.extend([inventory, bag]);
            let places = settle(&mut world, &open);
            assert_eq!(places[..9], seen, "the bag opened over {over:?}");
            open.truncate(9);
            world.despawn(bag);
            assert_eq!(settle(&mut world, &open), seen, "the bag closed");
        }

        // One the player closes and opens again takes its own place back, and
        // so do all of them where a new zone builds them again.
        for again in [vec![3], (0..9).collect::<Vec<_>>()] {
            for &index in &again {
                world.despawn(open[index]);
            }
            let left: Vec<_> = (0..9)
                .filter(|index| !again.contains(index))
                .map(|index| open[index])
                .collect();
            settle(&mut world, &left);
            for index in again {
                let (id, rect) = windows[index];
                open[index] = frame(&mut world, id, rect, 1.);
            }
            assert_eq!(settle(&mut world, &open), seen);
        }
    }

    /// The player sets the scale in Options. The new layout is the one without
    /// Options, or any other window open for a while, so nothing is left
    /// standing aside for it.
    #[test]
    fn a_new_scale_or_screen_makes_the_layout_without_the_windows_open_for_a_while() {
        let sized =
            |x: f32, y: f32, width: f32, height: f32| Rect::new(x, y, x + width, y + height);
        let after = |meanwhile: &[(WindowId, Rect)], scale: f32, screen: (u32, u32)| {
            let mut world = scene(1280, 720);
            ready_launcher(&mut world);
            let constrain = world.register_system(constrain);
            let viewport = Vec2::new(1280., 720.);
            // The layout draws each on whole pixels.
            let drawn = |world: &World, entity, viewport| {
                let rect = projected(world, entity, viewport);
                Rect::from_corners(rect.min.round(), rect.min.round() + rect.size())
            };
            let settle = |world: &mut World, open: &[Entity], viewport: Vec2| {
                for _ in 0..12 {
                    world.run_system(constrain).unwrap();
                    for &entity in open {
                        let result = drawn(world, entity, viewport);
                        *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                            UiGlobalTransform::from_translation(result.center());
                    }
                }
            };
            let mut open = [
                (WindowId::Player, sized(0., 0., 140., 90.)),
                (WindowId::Actions, sized(0., 100., 100., 260.)),
                (WindowId::Spells, sized(150., 0., 50., 290.)),
                (WindowId::Group, sized(120., 60., 140., 200.)),
                (WindowId::ActionsWindow, sized(180., 120., 120., 180.)),
            ]
            .map(|(id, rect)| frame(&mut world, id, rect, 1.))
            .to_vec();
            settle(&mut world, &open, viewport);
            open.extend(
                meanwhile
                    .iter()
                    .map(|&(id, rect)| frame(&mut world, id, rect, 1.)),
            );
            settle(&mut world, &open, viewport);

            for &entity in &open {
                let mut measured = world.get_mut::<ComputedNode>(entity).unwrap();
                measured.size *= scale;
                measured.unrounded_size *= scale;
                measured.inverse_scale_factor = scale.recip();
                let centre = drawn(&world, entity, viewport).center();
                *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                    UiGlobalTransform::from_translation(centre);
            }
            let mut window = world.query::<&mut Window>();
            window.single_mut(&mut world).unwrap().resolution = screen.into();
            let viewport = UVec2::from(screen).as_vec2();
            settle(&mut world, &open, viewport);
            for closed in open.drain(5..) {
                world.despawn(closed);
            }
            settle(&mut world, &open, viewport);
            open.iter()
                .map(|&entity| drawn(&world, entity, viewport))
                .collect::<Vec<_>>()
        };
        let meanwhile = [
            (WindowId::Options, sized(200., 0., 400., 460.)),
            (WindowId::Bandolier, sized(100., 300., 260., 300.)),
        ];
        for (scale, screen) in [(1.5, (1280, 720)), (1., (1264, 700))] {
            let alone = after(&[], scale, screen);
            assert!(!overlaps(alone[2], alone[3]), "the group window made room");
            assert_eq!(
                after(&meanwhile, scale, screen),
                alone,
                "{scale} {screen:?}"
            );
        }
    }

    /// Dropped on another window of a first login, one stays there with the
    /// other under it. Where the layout is made anew, the other makes room.
    #[test]
    fn a_window_dropped_on_another_leaves_it_in_its_place() {
        let windows = [
            WindowId::Player,
            WindowId::Actions,
            WindowId::Group,
            WindowId::Spells,
            WindowId::Target,
            WindowId::Chat,
            WindowId::ActionsWindow,
            WindowId::Effects,
            WindowId::Compass,
        ];
        let size = Vec2::new(100., 80.);
        for under in windows {
            for dropped in windows.into_iter().filter(|id| *id != under) {
                let mut world = scene(800, 600);
                ready_launcher(&mut world);
                let constrain = world.register_system(constrain);
                let [there, here] = [Vec2::new(300., 200.), Vec2::new(600., 400.)]
                    .map(|corner| Rect::from_corners(corner, corner + size));
                let entities = [(under, there), (dropped, here)]
                    .map(|(id, rect)| frame(&mut world, id, rect, 1.));
                let settle = |world: &mut World| {
                    for _ in 0..4 {
                        world.run_system(constrain).unwrap();
                        for entity in entities {
                            let result = projected(world, entity, Vec2::new(800., 600.));
                            *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                                UiGlobalTransform::from_translation(result.center());
                        }
                    }
                    entities.map(|entity| projected(world, entity, Vec2::new(800., 600.)))
                };
                assert_eq!(settle(&mut world), [there, here]);
                world
                    .run_system_once(move |mut frames: Query<(&mut Node, &mut Frame)>| {
                        let (mut node, mut state) = frames.get_mut(entities[1]).unwrap();
                        put(&mut node, &mut state, there.min, Vec2::new(700., 520.));
                    })
                    .unwrap();
                assert_eq!(settle(&mut world), [there; 2], "{under:?} {dropped:?}");

                let mut window = world.query::<&mut Window>();
                window.single_mut(&mut world).unwrap().resolution = (820, 600).into();
                let [left, over] = settle(&mut world);
                assert_eq!(over, there, "{under:?} {dropped:?}");
                let stays = matches!(under, WindowId::Player | WindowId::Actions);
                assert_eq!(overlaps(left, over), stays, "{under:?} {dropped:?}");
            }
        }
    }

    /// The same for the group window dropped on Songs.
    #[test]
    fn a_group_window_dropped_on_songs_leaves_it_in_its_place() {
        for shows_first in [false, true] {
            let mut world = scene(800, 600);
            ready_launcher(&mut world);
            let rect = Rect::new(700., 200., 800., 280.);
            let songs = frame(&mut world, WindowId::ShortEffects, rect, 1.);
            if shows_first {
                let away = Rect::new(300., 200., 400., 280.);
                let group = frame(&mut world, WindowId::Group, away, 1.);
                assert_eq!(arranged(&mut world, [songs, group]), [rect, away]);
                world.despawn(group);
            }
            let group = frame(&mut world, WindowId::Group, rect, 1.);
            world.get_mut::<Frame>(group).unwrap().placed = true;
            let [songs, group] = arranged(&mut world, [songs, group]);
            assert_eq!(group, rect);
            assert_eq!(songs == rect, shows_first);
        }
    }

    /// Songs keeps clear of few windows, and the compass is not one of them.
    /// The compass goes back to where it opened and clears Songs itself.
    #[test]
    fn songs_landing_on_an_arranged_compass_sends_it_to_a_clear_place() {
        let viewport = Vec2::new(1000., 900.);
        let mut world = scene(1000, 900);
        ready_launcher(&mut world);
        let spells = Rect::new(700., 500., 852., 715.);
        let bar = frame(&mut world, WindowId::Spells, spells, 1.);
        let group = Rect::new(853., 288., 1000., 492.);
        frame(&mut world, WindowId::Group, group, 1.);
        let opening = Rect::new(800., 500., 906., 532.);
        let compass = frame(&mut world, WindowId::Compass, opening, 1.);
        let settle = |world: &mut World, entities: &[Entity]| {
            for _ in 0..5 {
                world.run_system_once(constrain).unwrap();
                for &entity in entities {
                    let result = projected(world, entity, viewport);
                    *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                        UiGlobalTransform::from_translation(result.center());
                }
            }
        };
        settle(&mut world, &[compass]);
        let arranged = projected(&world, compass, viewport);
        assert_eq!(arranged.min, Vec2::new(853., 500.));

        let songs = frame(
            &mut world,
            WindowId::ShortEffects,
            Rect::new(853., 394., 1000., 597.),
            1.,
        );
        settle(&mut world, &[compass, songs]);
        let landed = projected(&world, songs, viewport);
        assert!(overlaps(landed, arranged));
        let moved = projected(&world, compass, viewport);
        assert!(on_screen(moved, viewport));
        for other in [landed, spells, group] {
            assert!(!overlaps(moved, other), "{moved:?} {other:?}");
        }
        assert_eq!(projected(&world, bar, viewport), spells);
        assert!(!world.get::<Frame>(compass).unwrap().placed());
        settle(&mut world, &[compass, songs]);
        assert_eq!(projected(&world, compass, viewport), moved);
    }

    #[test]
    fn player_waits_for_a_measured_launcher_before_displacing_actions() {
        let mut world = scene(800, 500);
        let player = frame(
            &mut world,
            WindowId::Player,
            Rect::new(0., 0., 150., 100.),
            1.,
        );
        let actions = frame(
            &mut world,
            WindowId::ActionsWindow,
            Rect::new(100., 20., 200., 220.),
            1.,
        );
        let before = edges(&world, actions);
        world.run_system_once(constrain).unwrap();
        assert_eq!(
            edges(&world, actions),
            before,
            "no unmeasured-launcher move"
        );
        ready_launcher(&mut world);
        world.run_system_once(constrain).unwrap();
        assert_eq!(
            edges(&world, actions),
            [px(151.), px(20.), Val::Auto, Val::Auto]
        );
        assert_eq!(
            edges(&world, player),
            [px(0.), px(0.), Val::Auto, Val::Auto]
        );
    }

    #[test]
    fn measured_songs_keep_the_right_anchor_at_both_reported_sizes() {
        for (w, h, group, effects, right, top) in [
            (
                1000,
                900,
                Rect::new(853., 288., 1000., 492.),
                Rect::new(777., 0., 910., 394.),
                147.,
                394.,
            ),
            (
                640,
                480,
                Rect::new(493., 250., 640., 454.),
                Rect::new(507., 0., 640., 394.),
                147.,
                277.,
            ),
        ] {
            let mut world = scene(w, h);
            let x = group.min.x;
            let songs = frame(
                &mut world,
                WindowId::ShortEffects,
                Rect::new(x, 394., x + 147., 597.),
                1.,
            );
            frame(&mut world, WindowId::Group, group, 1.);
            frame(&mut world, WindowId::Effects, effects, 1.);
            if w == 1000 {
                frame(
                    &mut world,
                    WindowId::Target,
                    Rect::new(853., 665., 1000., 709.),
                    1.,
                );
            }
            world.run_system_once(constrain).unwrap();
            assert_eq!(
                edges(&world, songs),
                [Val::Auto, px(top), px(right), Val::Auto]
            );
        }
    }

    fn actions(world: &mut World, scale: f32) -> Entity {
        let scaled = |x, y| Vec2::new(x, y) * scale;
        let launcher = Rect::from_corners(scaled(746., 546.), scaled(788., 588.));
        world.spawn((Launcher, Node::default(), measured(launcher, scale)));
        frame(
            world,
            WindowId::ActionsWindow,
            Rect::from_corners(scaled(676., 412.), scaled(800., 599.)),
            scale,
        )
    }

    #[test]
    fn actions_leave_one_physical_pixel_at_both_scales() {
        for (w, h, scale, physical_top) in [(800, 600, 1., 358.), (1200, 900, 1.5, 537.)] {
            let mut world = scene(w, h);
            let id = actions(&mut world, scale);
            world.run_system_once(constrain).unwrap();
            assert_eq!(
                edges(&world, id),
                [
                    px(676.),
                    px(physical_top * scale.recip()),
                    Val::Auto,
                    Val::Auto
                ]
            );
        }
    }

    #[test]
    fn only_one_window_moves_until_the_new_position_is_measured() {
        let mut world = scene(800, 600);
        let id = actions(&mut world, 1.);
        let songs = frame(
            &mut world,
            WindowId::ShortEffects,
            Rect::new(700., 0., 800., 100.),
            1.,
        );
        frame(
            &mut world,
            WindowId::Group,
            Rect::new(700., 0., 800., 80.),
            1.,
        );
        let original = edges(&world, id);
        world.run_system_once(constrain).unwrap();
        assert_eq!(edges(&world, songs), [Val::Auto, px(80), px(0), Val::Auto]);
        assert_eq!(edges(&world, id), original);
        *world.get_mut::<UiGlobalTransform>(songs).unwrap() =
            UiGlobalTransform::from_xy(750., 130.);
        world.run_system_once(constrain).unwrap();
        assert_eq!(edges(&world, id), [px(676), px(358), Val::Auto, Val::Auto]);
    }

    #[test]
    fn placed_minimized_crowded_and_inactive_arrangements_stay_put() {
        for case in ["placed", "minimized", "crowded", "disabled", "dragging"] {
            let mut world = scene(800, 600);
            let id = actions(&mut world, 1.);
            let songs = frame(
                &mut world,
                WindowId::ShortEffects,
                Rect::new(700., 0., 800., 100.),
                1.,
            );
            let group = frame(
                &mut world,
                WindowId::Group,
                Rect::new(700., 0., 800., 80.),
                1.,
            );
            match case {
                "placed" => {
                    world.get_mut::<Frame>(songs).unwrap().placed = true;
                    world.get_mut::<Frame>(id).unwrap().placed = true;
                }
                "minimized" => {
                    world.get_mut::<Frame>(id).unwrap().minimized = true;
                    world.entity_mut(group).insert(Visibility::Hidden);
                }
                "crowded" => {
                    frame(
                        &mut world,
                        WindowId::Effects,
                        Rect::new(0., 0., 800., 600.),
                        1.,
                    );
                }
                "disabled" => {
                    // WindowsApart is always on when options exist. No options
                    // is the system's actual disabled branch.
                    world.remove_resource::<crate::options::OptionsState>();
                }
                "dragging" => {
                    world.insert_resource(DragState {
                        active: Some(ActiveDrag {
                            frame: group,
                            cursor: Vec2::ZERO,
                            origin: Vec2::ZERO,
                            inverse_scale: 1.,
                            inverse: bevy::math::Affine2::IDENTITY,
                            cursor_physical: Vec2::ZERO,
                            scripted: false,
                            basis: Mat2::IDENTITY,
                            size: Vec2::ZERO,
                            edges: None,
                            layout_revision: 0,
                            resize_scope: None,
                            minimized: false,
                        }),
                        ..default()
                    });
                }
                _ => unreachable!(),
            }
            let before = [songs, id].map(|entity| edges(&world, entity));
            world.run_system_once(constrain).unwrap();
            assert_eq!(
                [songs, id].map(|entity| edges(&world, entity)),
                before,
                "{case}"
            );
        }
    }

    #[test]
    fn off_screen_songs_still_require_a_visible_group_even_when_minimized() {
        let mut world = scene(800, 600);
        let songs = frame(
            &mut world,
            WindowId::ShortEffects,
            Rect::new(700., 580., 800., 680.),
            1.,
        );
        world.get_mut::<Frame>(songs).unwrap().minimized = true;
        let group = frame(
            &mut world,
            WindowId::Group,
            Rect::new(0., 0., 100., 100.),
            1.,
        );
        world.entity_mut(group).insert(Visibility::Hidden);
        let original = edges(&world, songs);
        world.run_system_once(constrain).unwrap();
        assert_eq!(edges(&world, songs), original);
        world.entity_mut(group).insert(Visibility::Visible);
        world.run_system_once(constrain).unwrap();
        assert_eq!(edges(&world, songs), [Val::Auto, px(500), px(0), Val::Auto]);
    }

    #[test]
    fn the_reported_overlap_fits_beside_group_and_clear_of_untouched_neighbors() {
        let songs = Rect::from_corners(Vec2::new(853.0, 394.0), Vec2::new(1000.0, 597.0));
        let obstacles = [
            Rect::from_corners(Vec2::new(853.0, 288.0), Vec2::new(1000.0, 492.0)),
            Rect::from_corners(Vec2::new(777.0, 0.0), Vec2::new(910.0, 394.0)),
            Rect::from_corners(Vec2::new(853.0, 665.0), Vec2::new(1000.0, 709.0)),
        ];
        let position = free_position(Vec2::new(1000.0, 900.0), songs, &obstacles).unwrap();
        let result = Rect::from_corners(position, position + songs.size());
        assert!(on_screen(result, Vec2::new(1000.0, 900.0)));
        assert!(obstacles.iter().all(|other| !overlaps(result, *other)));
        assert_eq!(result.size(), songs.size());
    }

    #[test]
    fn a_small_viewport_uses_free_space_without_shrinking_the_song_slots() {
        let viewport = Vec2::new(640.0, 480.0);
        let songs = Rect::from_corners(Vec2::new(493.0, 394.0), Vec2::new(640.0, 597.0));
        let obstacles = [
            Rect::from_corners(Vec2::new(493.0, 250.0), Vec2::new(640.0, 454.0)),
            Rect::from_corners(Vec2::new(507.0, 0.0), Vec2::new(640.0, 394.0)),
        ];
        let position = free_position(viewport, songs, &obstacles).unwrap();
        let result = Rect::from_corners(position, position + songs.size());
        assert!(on_screen(result, viewport));
        assert!(obstacles.iter().all(|other| !overlaps(result, *other)));
        assert_eq!(result.size(), songs.size());
    }

    #[test]
    fn a_clear_position_stays_put_and_an_impossible_fit_invents_no_space() {
        let songs = Rect::from_corners(Vec2::new(400.0, 100.0), Vec2::new(547.0, 303.0));
        assert_eq!(
            free_position(Vec2::new(1000.0, 900.0), songs, &[]),
            Some(songs.min)
        );
        assert!(free_position(Vec2::new(100.0, 100.0), songs, &[]).is_none());
    }

    fn ready_launcher(world: &mut World) -> Entity {
        world
            .spawn((
                Launcher,
                Node::default(),
                measured(Rect::new(0., 0., 16., 16.), 1.),
            ))
            .id()
    }

    fn projected(world: &World, entity: Entity, viewport: Vec2) -> Rect {
        let node = world.get::<Node>(entity).unwrap();
        let measured = world.get::<ComputedNode>(entity).unwrap();
        let scale = measured.inverse_scale_factor().recip();
        let x = match (node.left, node.right) {
            (Val::Px(x), Val::Auto) => x * scale,
            (Val::Auto, Val::Px(right)) => viewport.x - right * scale - measured.size().x,
            _ => panic!("fixture requires an absolute horizontal anchor"),
        };
        let Val::Px(top) = node.top else {
            panic!("fixture requires a top anchor")
        };
        Rect::from_corners(
            Vec2::new(x, top * scale),
            Vec2::new(x, top * scale) + measured.size(),
        )
    }

    #[test]
    fn fitted_group_displaces_actions_only_after_the_fit_is_measured() {
        for (original, fitted) in [
            (
                Rect::new(672., 432., 819., 636.),
                Rect::new(653., 396., 800., 600.),
            ),
            (
                Rect::new(672., 432., 816., 582.),
                Rect::new(656., 432., 800., 582.),
            ),
        ] {
            for (width, height, scale) in [(800, 600, 1.), (1200, 900, 1.5)] {
                let mut world = scene(width, height);
                let scaled = |rect: Rect| Rect::from_corners(rect.min * scale, rect.max * scale);
                let group = frame(&mut world, WindowId::Group, scaled(original), scale);
                let initial = scaled(Rect::new(549., 411., 673., 598.));
                let actions = frame(&mut world, WindowId::ActionsWindow, initial, scale);
                let launcher = scaled(Rect::new(0., 0., 16., 16.));
                world.spawn((Launcher, Node::default(), measured(launcher, scale)));
                let before = edges(&world, actions);
                world.run_system_once(constrain).unwrap();
                assert_eq!(
                    edges(&world, actions),
                    before,
                    "fit must wait for fresh geometry"
                );
                // A size of half a pixel takes the whole one.
                let corner = scaled(fitted).min.floor();
                let at = corner * scale.recip();
                let fixed = [px(at.x), px(at.y), Val::Auto, Val::Auto];
                assert_eq!(edges(&world, group), fixed);
                let size = world.get::<ComputedNode>(group).unwrap().size();
                *world.get_mut::<UiGlobalTransform>(group).unwrap() =
                    UiGlobalTransform::from_translation(corner + size * 0.5);
                world.run_system_once(constrain).unwrap();
                let result = projected(&world, actions, UVec2::new(width, height).as_vec2());
                assert!(
                    !overlaps(result, scaled(fitted)),
                    "Actions {result:?}, Group {fitted:?}"
                );
                assert!(!overlaps(result, launcher));
                assert!(on_screen(result, UVec2::new(width, height).as_vec2()));
                assert!((result.size() - initial.size()).abs().max_element() < 1.);
                assert_eq!(edges(&world, group), fixed);
                assert_eq!(edges(&world, actions)[2..], [Val::Auto, Val::Auto]);
                assert!(!world.get::<Frame>(actions).unwrap().placed());
            }
        }
    }

    #[test]
    fn group_trigger_preserves_protected_clear_hidden_and_crowded_actions() {
        for case in [
            "placed",
            "minimized",
            "hidden",
            "hidden_group",
            "clear",
            "crowded",
            "anchor",
            "placed_group",
        ] {
            let mut world = scene(800, 600);
            let group_rect = Rect::new(653., 396., 800., 600.);
            let group = frame(&mut world, WindowId::Group, group_rect, 1.);
            let initial = if case == "clear" {
                Rect::new(400., 400., 524., 587.)
            } else {
                Rect::new(549., 411., 673., 598.)
            };
            let actions = frame(&mut world, WindowId::ActionsWindow, initial, 1.);
            match case {
                "placed" => world.get_mut::<Frame>(actions).unwrap().placed = true,
                "minimized" => world.get_mut::<Frame>(actions).unwrap().minimized = true,
                "hidden" => {
                    world.entity_mut(actions).insert(Visibility::Hidden);
                }
                "hidden_group" => {
                    world.entity_mut(group).insert(Visibility::Hidden);
                }
                "crowded" => {
                    frame(
                        &mut world,
                        WindowId::Chat,
                        Rect::new(0., 0., 800., 600.),
                        1.,
                    );
                }
                "anchor" => world.get_mut::<Node>(actions).unwrap().margin = UiRect::all(px(1)),
                "placed_group" => world.get_mut::<Frame>(group).unwrap().placed = true,
                _ => {}
            }
            let before = edges(&world, actions);
            let fixed = edges(&world, group);
            ready_launcher(&mut world);
            world.run_system_once(constrain).unwrap();
            if case == "placed_group" {
                assert!(!overlaps(
                    projected(&world, actions, Vec2::new(800., 600.)),
                    group_rect
                ));
            } else {
                assert_eq!(edges(&world, actions), before, "{case}");
            }
            // Group leaves only a window that can't move itself.
            let left = matches!(case, "placed" | "minimized" | "anchor");
            assert_eq!(edges(&world, group) != fixed, left, "{case}");
            if left {
                let clear = projected(&world, group, Vec2::new(800., 600.));
                assert!(!overlaps(clear, initial), "{case}");
            }
            assert_eq!(
                world.get::<Frame>(actions).unwrap().placed(),
                case == "placed"
            );
        }
    }

    #[test]
    fn group_then_effects_arrange_within_five_fresh_measurements() {
        for (group_rect, effects_rect, short_rect) in [
            (
                Rect::new(653., 396., 800., 600.),
                Rect::new(663., 145., 800., 540.),
                Rect::new(653., 76., 800., 283.),
            ),
            (
                Rect::new(656., 432., 800., 582.),
                Rect::new(655., 145., 800., 540.),
                Rect::new(655., 76., 800., 236.),
            ),
        ] {
            let mut world = scene(800, 600);
            let group = frame(&mut world, WindowId::Group, group_rect, 1.);
            let effects = frame(&mut world, WindowId::Effects, effects_rect, 1.);
            let short = frame(&mut world, WindowId::ShortEffects, short_rect, 1.);
            let actions = frame(
                &mut world,
                WindowId::ActionsWindow,
                Rect::new(549., 411., 673., 598.),
                1.,
            );
            let launcher = Rect::new(746., 546., 788., 588.);
            world.spawn((Launcher, Node::default(), measured(launcher, 1.)));
            let viewport = Vec2::new(800., 600.);
            for _ in 0..5 {
                world.run_system_once(constrain).unwrap();
                for entity in [group, effects, short, actions] {
                    let result = projected(&world, entity, viewport);
                    *world.get_mut::<UiGlobalTransform>(entity).unwrap() =
                        UiGlobalTransform::from_translation(result.center());
                }
            }
            let settled =
                [group, effects, short, actions].map(|entity| projected(&world, entity, viewport));
            for (index, rect) in settled.iter().enumerate() {
                assert!(on_screen(*rect, viewport));
                assert!(!overlaps(*rect, launcher));
                for other in &settled[index + 1..] {
                    assert!(!overlaps(*rect, *other), "{settled:?}");
                }
            }
            assert_eq!(settled[0].size(), group_rect.size());
            assert_eq!(settled[1].size(), effects_rect.size());
            assert_eq!(settled[2].size(), short_rect.size());
            let before = [group, effects, short, actions].map(|entity| edges(&world, entity));
            world.run_system_once(constrain).unwrap();
            assert_eq!(
                [group, effects, short, actions].map(|entity| edges(&world, entity)),
                before
            );
        }
    }

    #[test]
    fn full_effects_column_invents_no_gap_between_two_active_obstacles() {
        let viewport = Vec2::new(800., 600.);
        let effects = Rect::new(655., 145., 800., 540.);
        let raw = [
            Rect::new(88., 363., 509., 563.),
            Rect::new(655., 76., 800., 236.),
        ];
        let padded = raw.map(|rect| Rect::from_corners(rect.min - Vec2::ONE, rect.max + Vec2::ONE));
        assert!(free_position(viewport, effects, &padded).is_none());
        for obstacle in padded {
            assert!(free_position(viewport, effects, &[obstacle]).is_some());
        }
        assert!(free_position(viewport, effects, &raw).is_some());
    }

    // Default-open owners create these roots, but only supplied measurements
    // participate in this plain geometry control; no skin/layout is installed.
    fn assert_unmeasured_owner_defaults(world: &mut World) {
        let mut unmeasured: Vec<_> = world
            .query_filtered::<(&WindowId, &ComputedNode), With<Frame>>()
            .iter(world)
            .filter(|(_, measured)| measured.size().min_element() <= 0.)
            .map(|(id, _)| *id)
            .collect();
        unmeasured.sort_unstable();
        let mut expected = [WindowId::ActionsWindow, WindowId::Group, WindowId::Compass];
        expected.sort_unstable();
        assert_eq!(unmeasured, expected);
    }

    #[test]
    fn real_frame_owner_removes_closed_songs_without_ignoring_visible_hud_obstacles() {
        let mut world = scene(800, 600);
        world.init_resource::<crate::ViewerSettings>();
        world.init_resource::<crate::windows::Shown>();
        world.init_resource::<crate::windows::Stack>();
        world.init_resource::<crate::inventory::InventoryState>();
        world.insert_resource(crate::online::OnlineState::new(false));
        // This owner requires a configured directory but reads no assets.
        world.resource_mut::<crate::ViewerSettings>().0.eq_directory = Some(std::env::temp_dir());
        world
            .resource_mut::<crate::windows::Shown>()
            .open(WindowId::ShortEffects);
        let initial = Rect::new(655., 145., 800., 540.);
        let effects = frame(&mut world, WindowId::Effects, initial, 1.);
        let chat = frame(
            &mut world,
            WindowId::Chat,
            Rect::new(88., 363., 509., 563.),
            1.,
        );
        let songs = frame(
            &mut world,
            WindowId::ShortEffects,
            Rect::new(655., 76., 800., 236.),
            1.,
        );
        let target = frame(
            &mut world,
            WindowId::Target,
            Rect::new(656., 382., 800., 432.),
            1.,
        );
        // The player's own places: neither makes room for Effects.
        for entity in [chat, target] {
            world.get_mut::<Frame>(entity).unwrap().placed = true;
        }
        let viewport = Vec2::new(800., 600.);
        world.run_system_once(crate::item_slots::frames).unwrap();
        assert_unmeasured_owner_defaults(&mut world);
        assert!(
            world.get_entity(songs).is_ok(),
            "open Songs remains an actual frame"
        );
        assert_eq!(
            WindowId::Chat.describe().toggle,
            crate::windows::Toggle::Never
        );
        assert!(
            !world
                .resource::<crate::windows::Shown>()
                .is_open(WindowId::Chat)
        );
        let obstacles = [chat, songs, target].map(|entity| projected(&world, entity, viewport));
        let padded =
            obstacles.map(|rect| Rect::from_corners(rect.min - Vec2::ONE, rect.max + Vec2::ONE));
        assert!(free_position(viewport, initial, &padded).is_none());
        let before = edges(&world, effects);
        let retained = [chat, target].map(|entity| edges(&world, entity));
        ready_launcher(&mut world);
        world.run_system_once(constrain).unwrap();
        assert_eq!(
            edges(&world, effects),
            before,
            "both visible obstacles leave no room"
        );
        world
            .resource_mut::<crate::windows::Shown>()
            .close(WindowId::ShortEffects);
        world.run_system_once(crate::item_slots::frames).unwrap();
        assert_unmeasured_owner_defaults(&mut world);
        assert!(
            world.get_entity(songs).is_err(),
            "normal close removes Songs"
        );
        assert!(
            !world
                .resource::<crate::windows::Shown>()
                .is_open(WindowId::ShortEffects)
        );
        assert!(world.get_entity(chat).is_ok() && world.get_entity(target).is_ok());
        world.run_system_once(constrain).unwrap();
        let result = projected(&world, effects, viewport);
        assert!(on_screen(result, viewport));
        assert_eq!(result.size(), initial.size());
        for entity in [chat, target] {
            let obstacle = projected(&world, entity, viewport);
            assert!(
                !overlaps(
                    result,
                    Rect::from_corners(obstacle.min - Vec2::ONE, obstacle.max + Vec2::ONE)
                ),
                "Effects {result:?} must clear visible {entity:?}: {obstacle:?}"
            );
        }
        assert_eq!([chat, target].map(|entity| edges(&world, entity)), retained);
        assert!(!world.get::<Frame>(effects).unwrap().placed());
    }

    #[test]
    fn launcher_avoiding_movers_wait_for_one_visible_measured_launcher() {
        for id in [WindowId::ActionsWindow, WindowId::Effects] {
            for case in [
                "absent",
                "unmeasured",
                "hidden",
                "inherited_hidden",
                "duplicate",
            ] {
                let mut world = scene(800, 600);
                let group = frame(
                    &mut world,
                    WindowId::Group,
                    Rect::new(100., 100., 300., 300.),
                    1.,
                );
                let mover = frame(&mut world, id, Rect::new(150., 150., 250., 350.), 1.);
                if case != "absent" {
                    let launcher = ready_launcher(&mut world);
                    match case {
                        "unmeasured" => {
                            world.get_mut::<ComputedNode>(launcher).unwrap().size = Vec2::ZERO;
                        }
                        "hidden" => {
                            world.entity_mut(launcher).insert(Visibility::Hidden);
                        }
                        "inherited_hidden" => {
                            world
                                .entity_mut(launcher)
                                .insert(InheritedVisibility::HIDDEN);
                        }
                        "duplicate" => {
                            ready_launcher(&mut world);
                        }
                        _ => unreachable!(),
                    }
                }
                let before = [mover, group].map(|entity| edges(&world, entity));
                world.run_system_once(constrain).unwrap();
                assert_eq!(
                    [mover, group].map(|entity| edges(&world, entity)),
                    before,
                    "{id:?} {case}"
                );
                assert!(!world.get::<Frame>(mover).unwrap().placed());
            }
        }
    }
}

/// When a window that opens is first drawn.
mod first_picture {
    use super::super::{Frame, keep_back};
    use crate::windows::WindowId;
    use bevy::prelude::*;

    fn app() -> App {
        let mut app = crate::testing::app();
        app.add_systems(PostUpdate, keep_back);
        app
    }

    fn window(app: &mut App, part: bool) -> Entity {
        let window = app
            .world_mut()
            .spawn((Frame::default(), WindowId::Merchant, Node::default()))
            .id();
        if part {
            let page = app.world_mut().spawn(ChildOf(window)).id();
            app.world_mut()
                .spawn((crate::skinned::page_inside(page), ChildOf(page)));
        }
        window
    }

    fn lay_out(app: &mut App, window: Entity) {
        app.world_mut()
            .get_mut::<ComputedNode>(window)
            .unwrap()
            .size = Vec2::splat(100.0);
    }

    fn drawn(app: &App, window: Entity) -> bool {
        *app.world().get::<Visibility>(window).unwrap() == Visibility::Inherited
    }

    #[test]
    fn a_window_with_pages_is_drawn_once_it_has_been_laid_out() {
        let mut app = app();
        let merchant = window(&mut app, true);
        app.update();
        assert!(!drawn(&app, merchant));
        lay_out(&mut app, merchant);
        app.update();
        assert!(drawn(&app, merchant));
    }

    #[test]
    fn a_window_without_measured_parts_is_drawn_at_once() {
        let mut app = app();
        let merchant = window(&mut app, false);
        app.update();
        assert!(drawn(&app, merchant));
    }

    /// A window drawn anew while it shows, as when what it holds changes, does
    /// not leave the screen for a frame.
    #[test]
    fn a_window_drawn_anew_does_not_blink() {
        let mut app = app();
        let first = window(&mut app, true);
        app.update();
        lay_out(&mut app, first);
        app.update();
        app.world_mut().despawn(first);
        let second = window(&mut app, true);
        app.update();
        assert!(drawn(&app, second));

        // Closed for a frame, it opens again as any other.
        app.world_mut().despawn(second);
        app.update();
        let third = window(&mut app, true);
        app.update();
        assert!(!drawn(&app, third));
    }

    /// A window something hides stays with whoever hid it.
    #[test]
    fn a_hidden_window_is_left_hidden() {
        let mut app = app();
        let merchant = window(&mut app, true);
        app.world_mut()
            .entity_mut(merchant)
            .insert(Visibility::Hidden);
        app.update();
        lay_out(&mut app, merchant);
        app.update();
        assert!(!drawn(&app, merchant));
    }
}
