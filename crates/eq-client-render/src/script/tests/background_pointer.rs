//! Real Bevy focus and production input/drive/click order, with synthetic
//! backend messages and computed bounds. No renderer, OS window or live input.
use super::*;
use crate::controls_base::Button;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet},
    camera::RenderTarget,
    input::{ButtonState, mouse::MouseButtonInput, touch::Touches},
    ui::{UiStack, UiSystems, ui_focus_system, update::propagate_ui_target_cameras},
};
use eq_client_core::CastCommand;
use eq_client_core::buffs::BuffCommand;
use eq_client_core::{SpellbookCommand, stamp::Stamped};

#[derive(Default, Resource)]
struct Recorded {
    presses: Vec<Entity>,
    left_clicks: Vec<Entity>,
    right_releases: Vec<Entity>,
}

fn record(
    controls: Query<(Entity, Ref<Interaction>)>,
    mouse: Res<ButtonInput<MouseButton>>,
    left: Res<crate::clicks::LeftButton>,
    mut seen: ResMut<Recorded>,
) {
    for (entity, interaction) in &controls {
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            seen.presses.push(entity);
        }
        if left.clicked(entity) {
            seen.left_clicks.push(entity);
        }
        if mouse.just_released(MouseButton::Right) && *interaction == Interaction::Hovered {
            seen.right_releases.push(entity);
        }
    }
}

fn fixture(steps: Vec<Step>) -> (App, Entity, Entity, Entity) {
    let (mut app, window) = background(steps);
    app.init_resource::<Touches>()
        .init_resource::<UiStack>()
        .init_resource::<UiScale>()
        .init_resource::<Recorded>()
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
            PostUpdate,
        ))
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
            PostUpdate,
        ))
        .add_systems(PreUpdate, ui_focus_system.in_set(UiSystems::Focus))
        .add_systems(Update, record)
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
    let (give, other) = give_and_attack(&mut app);
    *app.world_mut().resource_mut::<UiStack>() = UiStack {
        partition: std::iter::once(0..2).collect(),
        uinodes: vec![give, other],
    };
    (app, window, give, other)
}

#[test]
fn a_background_report_and_wait_loop_preserves_a_stationary_physical_hover() {
    let wait = Step::Wait(Duration::from_millis(2500));
    let (mut app, window, _, physical) =
        fixture(vec![wait.clone(), Step::Report("poll".to_owned()), wait]);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440., 360.)));
    for ms in [0, 10, 500, 501, 1400, 2500, 2510, 2520, 3000, 4000] {
        frame_at(&mut app, ms);
        if ms > 0 {
            assert_eq!(
                interaction(&app, physical),
                Interaction::Hovered,
                "at {ms} ms"
            );
            assert!(
                !app.world()
                    .resource::<ButtonInput<MouseButton>>()
                    .pressed(MouseButton::Left)
            );
        }
    }
    assert_eq!(
        app.world().resource::<Recorded>().presses,
        [] as [Entity; 0]
    );
}

#[test]
fn waiting_for_text_preserves_physical_hover_unless_the_script_holds_input() {
    for hold in [false, true] {
        let mut steps = Vec::new();
        if hold {
            steps.push(Step::KeyDown(vec![KeyCode::ShiftLeft]));
        }
        steps.push(Step::WaitText(
            "fixture line".into(),
            Duration::from_secs(8),
        ));
        let (mut app, window, _, physical) = fixture(steps);
        set_focus(&mut app, window, true);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::new(440., 360.)));
        for ms in [0, 10, 260, 500, 800, 1400, 2000] {
            frame_at(&mut app, ms);
        }
        let script = app.world().resource::<Script>();
        assert!(matches!(script.current, Some((Step::WaitText(..), _))));
        assert_eq!(script.holding(), hold);
        assert_eq!(
            interaction(&app, physical),
            if hold {
                Interaction::None
            } else {
                Interaction::Hovered
            }
        );
        assert_eq!(
            app.world().resource::<Recorded>().presses,
            [] as [Entity; 0]
        );
    }
}

#[test]
fn an_explicit_script_hover_stays_on_its_own_button_through_a_passive_wait() {
    let (mut app, window, authored, other) = fixture(vec![
        Step::Hover(ClickTarget::Give),
        Step::Wait(Duration::from_secs(4)),
    ]);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440., 360.)));
    for ms in [0, 10, 260, 500, 800, 2000] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, authored), Interaction::Hovered);
    assert_eq!(interaction(&app, other), Interaction::None);
    assert_eq!(
        app.world().resource::<Recorded>().presses,
        [] as [Entity; 0]
    );
}

#[test]
fn scripted_gem_clicks_and_hotkeys_send_nothing_during_post_memorize_refresh() {
    use crate::{hud, online::testing, outbox::Outbox};
    use eq_client_core::{
        ClientCommand, SpellUpdate, WorldEvent,
        world::{SpellCatalog, SpellTiming},
    };
    struct Catalog;
    impl SpellCatalog for Catalog {
        fn timing(&self, spell: u32) -> Option<SpellTiming> {
            (spell == 73).then_some(SpellTiming {
                recovery_ms: 1500,
                recast_ms: 6000,
            })
        }
        fn instant_effect(&self, _: u32) -> bool {
            false
        }
        fn feigns(&self, _: u32) -> bool {
            false
        }
    }
    for hotkey in [false, true] {
        for locked in [false, true] {
            let step = if hotkey {
                Step::Press(vec![KeyCode::AltLeft, KeyCode::Digit1])
            } else {
                Step::Click(ClickTarget::SpellGem(0))
            };
            let (mut app, _, gem, _) = fixture(vec![step]);
            app.world_mut()
                .entity_mut(gem)
                .remove::<crate::give::GiveButton>()
                .insert(hud::SpellGem(0));
            let mut player = testing::player(7);
            player.class = Some(2);
            player.memorized_spells[0] = Some(73);
            let now = std::time::Instant::now();
            {
                let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
                testing::admit(&mut online, 7, player);
                testing::news_at(
                    &mut online,
                    [WorldEvent::Spell(SpellUpdate::Slot {
                        slot: 0,
                        spell_id: 73,
                        mode: 1,
                    })],
                    if locked {
                        now
                    } else {
                        now.checked_sub(Duration::from_secs(8)).unwrap()
                    },
                );
                online.tick(now, &Catalog);
            }
            let (tx, rx) = std::sync::mpsc::sync_channel(8);
            app.insert_resource(Outbox::new(Some(tx)))
                .add_systems(Update, hud::actions);
            for ms in (0..=800).step_by(10) {
                frame_at(&mut app, ms);
            }
            if hotkey {
                assert!(
                    app.world()
                        .resource::<SeenKeys>()
                        .0
                        .iter()
                        .any(|event| event.key_code == KeyCode::Digit1 && event.state.is_pressed())
                );
            } else {
                assert!(
                    app.world()
                        .resource::<Recorded>()
                        .left_clicks
                        .contains(&gem)
                );
            }
            if locked {
                assert!(rx.try_recv().is_err(), "early input must not queue a cast");
            } else {
                assert!(matches!(
                    rx.try_recv(),
                    Ok(ClientCommand::Casting(Stamped {
                        command: CastCommand::Spell {
                            gem: 0,
                            spell_id: 73,
                            ..
                        },
                        ..
                    }))
                ));
                assert!(rx.try_recv().is_err(), "one gesture sends at most once");
            }
        }
    }
}

#[test]
fn spell_information_alt_gem_opens_the_display_without_casting_or_forgetting() {
    use crate::{
        hud,
        items::ItemState,
        online::{OnlineState, testing},
        spell_info,
    };
    let (mut app, _, gem, _) = fixture(vec![Step::ClickWith {
        keys: vec![KeyCode::AltLeft],
        target: ClickTarget::SpellGem(0),
        right: false,
    }]);
    app.world_mut()
        .entity_mut(gem)
        .remove::<crate::give::GiveButton>()
        .insert(hud::SpellGem(0));
    let mut player = testing::player(7);
    player.memorized_spells[0] = Some(73);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        testing::admit(&mut online, 7, player);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<spell_info::Gesture>()
        .init_resource::<crate::purchases::Titles>()
        .init_resource::<crate::spellbook::BookView>()
        .add_systems(Update, (spell_info::input, hud::actions).chain());
    for ms in (0..800).step_by(10) {
        frame_at(&mut app, ms);
    }
    let view = app.world().resource::<ItemState>().spell.as_ref().unwrap();
    assert_eq!((view.session, view.id, view.transient), (7, 73, false));
    assert!(rx.try_recv().is_err());
}

#[test]
fn spell_information_alt_book_and_buff_use_the_received_slot() {
    use crate::{items::ItemState, online::testing, spell_info, spellbook};
    use eq_client_core::{Buff, SpellBook, SpellUpdate, buffs::EffectWindow};
    for target in [ClickTarget::BookPlace(3), ClickTarget::Buff(true, 3)] {
        let (mut app, _, button, _) = fixture(vec![Step::ClickWith {
            keys: vec![KeyCode::AltLeft],
            target,
            right: false,
        }]);
        let mut control = app.world_mut().entity_mut(button);
        control.remove::<crate::give::GiveButton>();
        if matches!(target, ClickTarget::BookPlace(_)) {
            control.insert(spellbook::BookPlace(3));
        } else {
            control.insert(crate::skinned::Shows::Buff(EffectWindow::Long, 3));
        }
        {
            let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
            testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
            testing::admit(&mut online, 7, testing::player(7));
            let mut book = SpellBook::default();
            book.apply(&SpellUpdate::Slot {
                slot: 3,
                spell_id: 81,
                mode: 0,
            });
            testing::book(&mut online, book);
            testing::buffs(
                &mut online,
                std::collections::BTreeMap::from([(
                    3,
                    Buff {
                        spell_id: 82,
                        caster_level: 12,
                        effect_type: 2,
                        bard_modifier: 10,
                        duration_ticks: 30,
                        counters: 0,
                        caster_id: 7,
                    },
                )]),
            );
        }
        app.init_resource::<spell_info::Gesture>()
            .init_resource::<crate::purchases::Titles>()
            .init_resource::<spellbook::BookView>()
            .add_systems(Update, spell_info::input);
        for ms in (0..800).step_by(10) {
            frame_at(&mut app, ms);
        }
        let view = app.world().resource::<ItemState>().spell.as_ref().unwrap();
        assert_eq!(
            view.id,
            if matches!(target, ClickTarget::BookPlace(_)) {
                81
            } else {
                82
            }
        );
    }
}

#[test]
fn spell_information_right_hold_closes_on_release_without_forgetting() {
    use crate::{
        hud,
        items::ItemState,
        online::{OnlineState, testing},
        spell_info,
    };
    let (mut app, window, gem, _) = fixture(Vec::new());
    app.world_mut().remove_resource::<Script>();
    app.world_mut()
        .entity_mut(gem)
        .remove::<crate::give::GiveButton>()
        .insert(hud::SpellGem(0));
    let mut player = testing::player(7);
    player.memorized_spells[0] = Some(73);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        testing::admit(&mut online, 7, player);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<spell_info::Gesture>()
        .init_resource::<crate::purchases::Titles>()
        .init_resource::<crate::spellbook::BookView>()
        .add_systems(Update, (spell_info::input, hud::actions).chain());
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(240.0, 360.0)));
    frame_at(&mut app, 0);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Right,
        state: ButtonState::Pressed,
        window,
    });
    let start = std::time::Instant::now();
    let advance = |app: &mut App, ms| {
        app.insert_resource(crate::real_clock::TestNow(
            start + Duration::from_millis(ms),
        ));
        frame_at(app, ms);
    };
    advance(&mut app, 10);
    advance(&mut app, 760);
    assert!(app.world().resource::<ItemState>().spell.is_none());
    advance(&mut app, 761);
    let view = app.world().resource::<ItemState>().spell.as_ref().unwrap();
    assert_eq!((view.id, view.transient), (73, true));
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Right,
        state: ButtonState::Released,
        window,
    });
    advance(&mut app, 770);
    assert!(app.world().resource::<ItemState>().spell.is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn p99_normal_script_clicks_and_hotkeys_keep_b_usable_and_gate_repeated_a() {
    use crate::{hud, outbox::Outbox};
    use eq_client_core::ClientCommand;
    use std::time::Instant;
    for hotkey in [false, true] {
        for (index, spell, elapsed, allowed) in
            [(0, 73, 1, false), (0, 73, 7, true), (1, 74, 0, true)]
        {
            let step = if hotkey {
                Step::Press(vec![
                    KeyCode::AltLeft,
                    if index == 0 {
                        KeyCode::Digit1
                    } else {
                        KeyCode::Digit2
                    },
                ])
            } else {
                Step::Click(ClickTarget::SpellGem(index))
            };
            let (mut app, _, gem, _) = fixture(vec![step]);
            app.world_mut()
                .entity_mut(gem)
                .remove::<crate::give::GiveButton>()
                .insert(hud::SpellGem(index));
            let names = hud::p99_tests::names();
            let at = Instant::now()
                .checked_sub(Duration::from_secs(elapsed))
                .unwrap();
            let mut online =
                hud::p99_tests::admitted(at.checked_sub(Duration::from_secs(4)).unwrap(), &names);
            hud::p99_tests::completed(&mut online, at, &names);
            let (tx, rx) = std::sync::mpsc::sync_channel(8);
            app.insert_resource(online)
                .insert_resource(names)
                .insert_resource(Outbox::new(Some(tx)))
                .add_systems(Update, hud::actions);
            for ms in (0..=800).step_by(10) {
                frame_at(&mut app, ms);
            }
            if allowed {
                assert!(
                    matches!(rx.try_recv(), Ok(ClientCommand::Casting(Stamped { command: CastCommand::Spell { gem, spell_id, .. }, .. })) if gem == index && spell_id == spell)
                );
            }
            assert!(
                rx.try_recv().is_err(),
                "a single gesture sends at most once; a denied one sends nothing"
            );
            if hotkey {
                let digit = if index == 0 {
                    KeyCode::Digit1
                } else {
                    KeyCode::Digit2
                };
                assert!(
                    app.world()
                        .resource::<SeenKeys>()
                        .0
                        .iter()
                        .any(|event| event.key_code == digit && event.state.is_pressed())
                );
            } else {
                assert!(
                    app.world()
                        .resource::<Recorded>()
                        .left_clicks
                        .contains(&gem)
                );
            }
        }
    }
}

#[test]
fn background_clicks_minimize_and_restore_a_skinned_map_without_focus() {
    use crate::windows::{self, Frame, Minimize, WindowId};

    let minimize = Step::Click(ClickTarget::TitleBox("map", false));
    let (mut app, window, box_entity, _) = fixture(vec![
        minimize.clone(),
        Step::Wait(Duration::from_millis(100)),
        minimize,
    ]);
    app.add_systems(Update, windows::input);
    let mut node = Node {
        height: px(380),
        ..default()
    };
    let mut frame = Frame::default();
    frame.drawn_from_skin(&mut node, Some(20.0));
    let map = app.world_mut().spawn((WindowId::Map, node, frame)).id();
    app.world_mut()
        .entity_mut(box_entity)
        .remove::<crate::give::GiveButton>()
        .insert((
            crate::skinned::TitleBox {
                window: WindowId::Map,
                close: false,
            },
            Minimize(map),
        ));

    let mut layouts = Vec::new();
    for ms in (0..=1_200).step_by(10) {
        frame_at(&mut app, ms);
        assert!(!app.world().get::<Window>(window).unwrap().focused);
        let node = app.world().get::<Node>(map).unwrap();
        let geometry = (node.height, node.overflow);
        if layouts.last() != Some(&geometry) {
            layouts.push(geometry);
        }
    }
    assert_eq!(
        layouts,
        [
            (px(380), Overflow::visible()),
            (px(20), Overflow::clip()),
            (px(380), Overflow::visible()),
        ]
    );
    assert_eq!(
        app.world().resource::<Recorded>().left_clicks,
        [box_entity, box_entity]
    );
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
}

#[test]
fn owned_background_clicks_and_holds_isolate_the_passive_physical_pointer() {
    for kind in 0..3 {
        for physical in [Vec2::new(440.0, 360.0), Vec2::splat(20.0)] {
            let (step, button) = match kind {
                0 => (Step::Click(ClickTarget::Give), MouseButton::Left),
                1 => (Step::RightClick(ClickTarget::Give), MouseButton::Right),
                _ => (
                    Step::HoldClick(ClickTarget::Give, Duration::from_millis(500)),
                    MouseButton::Left,
                ),
            };
            let (mut app, window, give, _) = fixture(vec![step]);
            set_focus(&mut app, window, true);
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .set_cursor_position(Some(physical));
            for ms in [0, 10, 260, 300, 500, 760, 770, 780] {
                frame_at(&mut app, ms);
                assert_eq!(
                    app.world().get::<Window>(window).unwrap().cursor_position(),
                    Some(physical)
                );
            }
            let seen = app.world().resource::<Recorded>();
            if button == MouseButton::Left {
                // Stable held interaction is essential: OnPress consumers must not repeat.
                assert_eq!(seen.presses, [give]);
                assert_eq!(seen.left_clicks, [give]);
                assert_eq!(seen.right_releases, [] as [Entity; 0]);
            } else {
                assert_eq!(seen.presses, [] as [Entity; 0]);
                assert_eq!(seen.left_clicks, [] as [Entity; 0]);
                assert_eq!(seen.right_releases, [give]);
            }
            assert!(
                !app.world()
                    .resource::<ButtonInput<MouseButton>>()
                    .pressed(button)
            );
            assert_eq!(
                app.world().resource::<RunStatus>().phase(),
                Phase::Completed
            );
        }
    }
}

#[test]
fn native_takeover_cancels_without_redirecting_the_script_release() {
    let (mut app, window, give, other) = fixture(vec![Step::HoldClick(
        ClickTarget::Give,
        Duration::from_secs(1),
    )]);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    for ms in [0, 10, 260] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window,
    });
    frame_at(&mut app, 270);
    assert!(!app.world().contains_resource::<Script>());
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert_eq!(interaction(&app, give), Interaction::None);
    // The physical press shares the already-held button. Do not invent a new
    // press edge or redirect the script's eventual release to the other target.
    assert_eq!(interaction(&app, other), Interaction::Hovered);
    assert!(
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    assert_eq!(
        app.world().resource::<Recorded>().left_clicks,
        [] as [Entity; 0]
    );
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Released,
        window,
    });
    frame_at(&mut app, 280);
    assert_eq!(app.world().resource::<Recorded>().presses, [give]);
    assert_eq!(
        app.world().resource::<Recorded>().left_clicks,
        [] as [Entity; 0]
    );
    // After cancellation, a fresh native click uses ordinary focus and delivery.
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window,
    });
    frame_at(&mut app, 290);
    assert_eq!(interaction(&app, other), Interaction::Pressed);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Released,
        window,
    });
    frame_at(&mut app, 300);
    let seen = app.world().resource::<Recorded>();
    assert_eq!(seen.presses, [give, other]);
    assert_eq!(seen.left_clicks, [other]);
}

#[test]
fn a_native_right_release_cannot_complete_a_cancelled_script_gem_click() {
    use crate::{hud, online::testing, outbox::Outbox};
    use eq_client_core::ClientCommand;

    for takeover in [false, true] {
        let (mut app, window, gem, _) = fixture(vec![Step::RightClick(ClickTarget::SpellGem(0))]);
        app.world_mut()
            .entity_mut(gem)
            .remove::<crate::give::GiveButton>()
            .insert(hud::SpellGem(0));
        let mut player = testing::player(7);
        player.memorized_spells[0] = Some(73);
        testing::admit(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            7,
            player,
        );
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        app.insert_resource(Outbox::new(Some(tx)))
            .add_systems(Update, hud::actions);
        set_focus(&mut app, window, true);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::new(240.0, 360.0)));
        for ms in [0, 10, 260] {
            frame_at(&mut app, ms);
        }
        assert_eq!(interaction(&app, gem), Interaction::Hovered);
        assert!(rx.try_recv().is_err());

        let native = |app: &mut App, state, ms| {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Right,
                state,
                window,
            });
            frame_at(app, ms);
        };
        if takeover {
            native(&mut app, ButtonState::Pressed, 270);
            assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
            assert_eq!(interaction(&app, gem), Interaction::None);
            // Native input now owns the held button without a new press edge.
            native(&mut app, ButtonState::Released, 280);
            assert_eq!(interaction(&app, gem), Interaction::Hovered);
            assert!(rx.try_recv().is_err());

            native(&mut app, ButtonState::Pressed, 290);
            assert!(rx.try_recv().is_err());
            native(&mut app, ButtonState::Released, 300);
        } else {
            frame_at(&mut app, 270);
        }
        assert!(matches!(
            rx.try_recv().unwrap(),
            ClientCommand::Spellbook(Stamped {
                command: SpellbookCommand::Forget {
                    gem: 0,
                    spell_id: 73,
                    ..
                },
                ..
            })
        ));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_native_right_release_cannot_complete_a_cancelled_script_buff_click() {
    use crate::{buffs, online::testing, outbox::Outbox, skinned::Shows, spellbook::SpellNames};
    use eq_client_core::{Buff, ClientCommand, buffs::EffectWindow};
    use std::collections::BTreeMap;

    let (mut app, window, button, _) = fixture(vec![Step::RightClick(ClickTarget::Buff(true, 3))]);
    app.world_mut()
        .entity_mut(button)
        .remove::<crate::give::GiveButton>()
        .insert(Shows::Buff(EffectWindow::Long, 3));
    {
        let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
        testing::admit(&mut online, 7, testing::player(7));
        testing::buffs(
            &mut online,
            BTreeMap::from([(
                3,
                Buff {
                    spell_id: 42,
                    caster_level: 12,
                    effect_type: 2,
                    bard_modifier: 10,
                    duration_ticks: 30,
                    counters: 0,
                    caster_id: 7,
                },
            )]),
        );
    }
    let mut fields = vec!["0"; 203];
    fields[0] = "42";
    fields[1] = "Constructed buff";
    fields[83] = "1";
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(SpellNames::parse(&fields.join("^")))
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, buffs::cancel);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(240.0, 360.0)));
    for ms in [0, 10, 260] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, button), Interaction::Hovered);
    assert!(rx.try_recv().is_err());

    let native = |app: &mut App, state, ms| {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window,
        });
        frame_at(app, ms);
    };
    native(&mut app, ButtonState::Pressed, 270);
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
    assert_eq!(interaction(&app, button), Interaction::None);
    native(&mut app, ButtonState::Released, 280);
    assert_eq!(interaction(&app, button), Interaction::Hovered);
    assert!(rx.try_recv().is_err());

    native(&mut app, ButtonState::Pressed, 290);
    assert!(rx.try_recv().is_err());
    native(&mut app, ButtonState::Released, 300);
    let ClientCommand::Buff(Stamped {
        stamp,
        command: BuffCommand::Cancel(request),
    }) = rx.try_recv().unwrap()
    else {
        panic!("wrong command")
    };
    let request = stamp.on(request);
    assert_eq!(
        (
            request.stamp.session_id,
            request.command.slot,
            request.command.spell_id
        ),
        (7, 3, 42)
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_covered_control_refuses_a_click_whatever_the_real_pointer_is_over() {
    let (mut app, window, give, _) = fixture(vec![Step::Click(ClickTarget::Give)]);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    app.world_mut()
        .spawn((Button, laid_out(Vec2::new(240.0, 360.0), 100.0, 10)));
    for ms in [0, 10, 260, 270] {
        frame_at(&mut app, ms);
    }
    assert_ne!(interaction(&app, give), Interaction::Pressed);
    assert_eq!(
        app.world().resource::<Recorded>().left_clicks,
        [] as [Entity; 0]
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
}

/// A window frame with nothing drawn in it, as the effects window with no
/// effects up: it blocks the pointer and takes no input itself.
fn empty_frame_over_give(app: &mut App, give: Entity, other: Entity) -> Entity {
    let frame = app
        .world_mut()
        .spawn((
            Node::default(),
            bevy::ui::FocusPolicy::Block,
            laid_out(Vec2::new(240.0, 360.0), 100.0, 10),
        ))
        .id();
    *app.world_mut().resource_mut::<UiStack>() = UiStack {
        partition: std::iter::once(0..3).collect(),
        uinodes: vec![give, other, frame],
    };
    frame
}

/// Presses and releases the real left button at `at`, as a player clicks,
/// with no script running.
fn native_click(app: &mut App, window: Entity, at: Vec2, from_ms: u64) {
    native_click_with(app, window, at, MouseButton::Left, from_ms);
}

/// The same with either button.
fn native_click_with(app: &mut App, window: Entity, at: Vec2, button: MouseButton, from_ms: u64) {
    app.world_mut().remove_resource::<Script>();
    set_focus(app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(at));
    frame_at(app, from_ms);
    for (offset, state) in [(10, ButtonState::Pressed), (20, ButtonState::Released)] {
        app.world_mut().write_message(MouseButtonInput {
            button,
            state,
            window,
        });
        frame_at(app, from_ms + offset);
    }
}

#[test]
fn an_empty_frame_over_a_control_takes_a_real_click_as_it_takes_a_scripts() {
    // The 11-19 report (checklist 6.506): a script click meant for a slot
    // under the empty effects window went to the window. The script pointer
    // and the real one meet the same frame, so neither reaches the control
    // under it; whether the official client's empty effects window takes
    // clicks is a parity question, not a script fault.
    let (mut app, window, give, _) = fixture(Vec::new());
    native_click(&mut app, window, Vec2::new(240.0, 360.0), 0);
    assert_eq!(app.world().resource::<Recorded>().presses, [give]);

    let (mut app, window, give, other) = fixture(Vec::new());
    empty_frame_over_give(&mut app, give, other);
    native_click(&mut app, window, Vec2::new(240.0, 360.0), 0);
    assert_eq!(
        app.world().resource::<Recorded>().presses,
        [] as [Entity; 0]
    );

    let (mut app, _, give, other) = fixture(vec![Step::Click(ClickTarget::Give)]);
    empty_frame_over_give(&mut app, give, other);
    for ms in [0, 10, 260, 270] {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<Recorded>().presses,
        [] as [Entity; 0]
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
}

#[test]
fn button_trace_distinguishes_passive_wait_from_authored_and_backend_edges() {
    use crate::button_trace::{self, Row};
    let (mut app, window, _, physical) = fixture(vec![Step::WaitText(
        "fixture".into(),
        Duration::from_secs(8),
    )]);
    button_trace::test_observer(&mut app);
    set_focus(&mut app, window, true);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440., 360.)));
    for ms in [0, 10, 260, 501, 2500] {
        frame_at(&mut app, ms);
    }
    assert_eq!(interaction(&app, physical), Interaction::Hovered);
    assert_eq!(button_trace::take(&app), [Row::Owner(false)]);
    let (mut app, window, give, _) = fixture(vec![Step::Click(ClickTarget::Give)]);
    button_trace::test_observer(&mut app);
    app.init_resource::<crate::mouse::Handedness>()
        .add_message::<bevy::window::WindowEvent>()
        .add_systems(
            PreUpdate,
            crate::mouse::handedness.before(bevy::input::InputSystems),
        );
    for ms in [0, 10, 260, 270, 300] {
        frame_at(&mut app, ms);
    }
    let rows = button_trace::take(&app);
    assert!(rows.contains(&Row::Owner(true)));
    assert_eq!(
        rows.into_iter()
            .filter(|row| matches!(row, Row::Edge(..)))
            .collect::<Vec<_>>(),
        [
            Row::Edge("authored", true, Some(give)),
            Row::Edge("authored", false, Some(give)),
        ]
    );
    native_click(&mut app, window, Vec2::new(240., 360.), 400);
    assert_eq!(
        button_trace::take(&app)
            .into_iter()
            .filter(|row| matches!(row, Row::Edge(..)))
            .collect::<Vec<_>>(),
        [
            Row::Edge("backend", true, None),
            Row::Edge("backend", false, None),
        ]
    );
}

#[test]
fn named_end_find_clicks_release_only_the_requested_window_button() {
    use crate::{map::find::EndFind, skinned::SkinId, windows::WindowId};
    for (window_name, click_map) in [("map", true), ("actions", false)] {
        let line = format!(r#"click("{window_name}", "end_find")"#);
        let steps = parse::parse(&line, Path::new("synthetic")).unwrap();
        let (mut app, _, map, actions) = fixture(steps);
        app.world_mut().entity_mut(map).insert(EndFind);
        app.world_mut().entity_mut(actions).insert((
            crate::actions_window::Button::EndFind,
            SkinId {
                window: WindowId::ActionsWindow,
                id: "AMP_EndFindButton".into(),
            },
        ));
        for ms in [0, 10, 260, 270, 300] {
            frame_at(&mut app, ms);
        }
        let expected = if click_map { map } else { actions };
        let seen = app.world().resource::<Recorded>();
        assert_eq!(seen.presses, [expected]);
        assert_eq!(seen.left_clicks, [expected]);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
}

#[test]
fn named_actions_pages_click_the_authored_control_in_the_actions_window() {
    use crate::{skinned::SkinId, windows::WindowId};
    for (name, id) in [
        ("main", "ActionsMainPage"),
        ("abilities", "ActionsAbilitiesPage"),
        ("combat", "ActionsCombatPage"),
        ("socials", "ActionsSocialsPage"),
    ] {
        let line = format!(r#"click("actions", "{name}")"#);
        let steps = parse::parse(&line, Path::new("synthetic")).unwrap();
        let (mut app, _, actions, options) = fixture(steps);
        for (entity, window) in [
            (actions, WindowId::ActionsWindow),
            (options, WindowId::Options),
        ] {
            app.world_mut().entity_mut(entity).insert(SkinId {
                window,
                id: id.into(),
            });
        }
        for ms in [0, 10, 260, 270, 300] {
            frame_at(&mut app, ms);
        }
        let seen = app.world().resource::<Recorded>();
        assert_eq!(seen.presses, [actions]);
        assert_eq!(seen.left_clicks, [actions]);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
    assert!(parse::parse(r#"click("actions", "missing")"#, Path::new("synthetic")).is_err());
}

#[test]
fn named_actions_page_requires_an_exposed_tab() {
    use crate::{skinned::SkinId, windows::WindowId};
    let steps = parse::parse(r#"click("actions", "abilities")"#, Path::new("synthetic")).unwrap();
    let (mut app, _, actions, cover) = fixture(steps);
    app.world_mut().entity_mut(actions).insert(SkinId {
        window: WindowId::ActionsWindow,
        id: "ActionsAbilitiesPage".into(),
    });
    empty_frame_over_give(&mut app, actions, cover);
    for ms in [0, 10, 260, 270, 300] {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<Recorded>().presses,
        [] as [Entity; 0]
    );
    assert_eq!(app.world().resource::<RunStatus>().phase(), Phase::Failed);
}

#[test]
fn actions_window_alias_and_hotbar_click_their_own_menu_entries() {
    use crate::windows::{SelectorButton, WindowId};
    for (name, use_hotbar) in [
        ("actions", false),
        ("actions-window", false),
        ("hotbar", true),
    ] {
        let steps = parse::parse(
            &format!(r#"click("window","{name}")"#),
            Path::new("synthetic"),
        )
        .unwrap();
        let (mut app, _, actions, hotbar) = fixture(steps);
        app.add_systems(Update, crate::windows::toggle);
        app.world_mut()
            .resource_mut::<crate::windows::menu::Menu>()
            .open = true;
        app.world_mut()
            .entity_mut(actions)
            .insert(SelectorButton(WindowId::ActionsWindow));
        app.world_mut()
            .entity_mut(hotbar)
            .insert(SelectorButton(WindowId::Actions));
        for ms in [0, 10, 260, 270, 300] {
            frame_at(&mut app, ms);
        }
        let expected = if use_hotbar { hotbar } else { actions };
        let seen = app.world().resource::<Recorded>();
        assert_eq!(seen.left_clicks, [expected]);
        let shown = app.world().resource::<crate::windows::Shown>();
        assert_eq!(shown.displayed(WindowId::ActionsWindow), use_hotbar);
        assert_eq!(shown.displayed(WindowId::Actions), !use_hotbar);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
    assert!(
        parse::parse(
            r#"click("window","no-such-window")"#,
            Path::new("synthetic")
        )
        .is_err()
    );
}

#[test]
fn named_social_slots_and_page_arrows_click_only_the_matching_actions_window_piece() {
    use crate::{skinned::SkinId, windows::WindowId};
    for (name, id) in [
        ("Social_1", "ASP_SocialButton1"),
        ("Social_12", "ASP_SocialButton12"),
        ("Social_Left", "ASP_SocialPageLeftButton"),
        ("Social_Right", "ASP_SocialPageRightButton"),
    ] {
        let line = format!(r#"click("button", "actions", "{name}")"#);
        let steps = parse::parse(&line, Path::new("synthetic")).unwrap();
        let (mut app, _, wanted, other) = fixture(steps);
        for (entity, window) in [
            (wanted, WindowId::ActionsWindow),
            (other, WindowId::Actions),
        ] {
            app.world_mut().entity_mut(entity).insert(SkinId {
                window,
                id: id.to_owned(),
            });
        }
        for ms in [0, 10, 260, 270, 300, 350] {
            frame_at(&mut app, ms);
        }
        assert_eq!(app.world().resource::<Recorded>().left_clicks, [wanted]);
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
    }
    for name in ["Social_0", "Social_13", "Social_A"] {
        let line = format!(r#"click("button", "actions", "{name}")"#);
        assert!(parse::parse(&line, Path::new("synthetic")).is_err());
    }
}

#[test]
fn a_named_social_page_click_runs_a_real_definition_through_the_ordinary_outbox() {
    use crate::{
        hud::hotbar::carry,
        online::{OnlineState, testing},
        outbox::Outbox,
        skinned::SkinId,
        socials::page,
        windows::WindowId,
    };
    use eq_client_core::ClientCommand;
    let (mut app, _, button, _) = fixture(Vec::new());
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(7));
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)));
    super::semantic::install_socials(&mut app);
    app.world_mut().entity_mut(button).insert((
        page::Control::Slot(0),
        SkinId {
            window: WindowId::ActionsWindow,
            id: "ASP_SocialButton1".into(),
        },
    ));
    app.add_systems(
        Update,
        (page::pickables, carry::route, page::press)
            .chain()
            .after(crate::socials::prepare)
            .before(crate::socials::update),
    );
    frame_at(&mut app, 0);
    let program = Program::parse(
        "click(\"button\", \"actions\", \"Social_1\")\nwait(1000)",
        Path::new("."),
    )
    .unwrap();
    app.insert_resource(Script::from_program(program).local_session(true));
    for ms in (10..=800).step_by(10) {
        frame_at(&mut app, ms);
    }
    for line in ["First", "Later"] {
        assert_eq!(
            rx.try_recv().unwrap(),
            ClientCommand::SendChat(eq_client_core::OutboundChat::Say(line.into()))
        );
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_background_control_press_raises_its_window_without_using_the_desktop_pointer() {
    use crate::map::{Control, MapControl};
    use crate::windows::{self, Frame, Stack, WindowId};
    for focused in [false, true] {
        let (mut app, window, button, _) = fixture(vec![
            Step::Click(ClickTarget::MapControl(MapControl::WatchList)),
            Step::Wait(Duration::from_secs(1)),
        ]);
        if focused {
            set_focus(&mut app, window, true);
        }
        let physical = Vec2::new(440., 360.);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(physical));
        app.add_systems(Update, (windows::raise, windows::restack).chain());
        let mut frame = |id, x, side| {
            app.world_mut()
                .spawn((
                    Frame::default(),
                    id,
                    Node::default(),
                    GlobalZIndex(0),
                    laid_out(Vec2::new(x, 360.), side, 0),
                ))
                .id()
        };
        // The script presses the exposed control at x=240. The passive
        // desktop pointer is over the overlap at x=440.
        let map = frame(WindowId::Map, 340., 360.);
        let effects = frame(WindowId::Effects, 440., 120.);
        let row = app.world_mut().spawn(ChildOf(map)).id();
        app.world_mut()
            .entity_mut(button)
            .remove::<crate::give::GiveButton>()
            .insert((Control::ToggleList, ChildOf(row)));
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::Effects);
        let above = |app: &App, a, b| {
            let z = |entity| app.world().get::<GlobalZIndex>(entity).unwrap().0;
            z(a) > z(b)
        };
        frame_at(&mut app, 0);
        assert!(above(&app, effects, map));
        for ms in (10..=600).step_by(10) {
            frame_at(&mut app, ms);
        }
        let seen = app.world().resource::<Recorded>();
        assert_eq!(seen.presses, [button]);
        assert_eq!(seen.left_clicks, [button]);
        assert_eq!(
            app.world().get::<Window>(window).unwrap().cursor_position(),
            Some(physical)
        );
        assert!(
            above(&app, map, effects),
            "map stayed behind, focused={focused}"
        );
    }
}

/// What the give button's owner reads on each frame a mouse button changes:
/// the button's edge, and where the pointer is on the control.
#[derive(Default, Resource)]
struct Read(Vec<(bool, Interaction, bool, Option<Vec2>)>);

fn read(
    controls: Query<
        (&Interaction, &bevy::ui::RelativeCursorPosition),
        With<crate::give::GiveButton>,
    >,
    mouse: Res<ButtonInput<MouseButton>>,
    mut seen: ResMut<Read>,
) {
    let down = mouse.get_just_pressed().next().is_some();
    if !down && mouse.get_just_released().next().is_none() {
        return;
    }
    for (interaction, pointer) in &controls {
        seen.0
            .push((down, *interaction, pointer.cursor_over, pointer.normalized));
    }
}

#[test]
fn a_control_reads_a_scripts_click_as_it_reads_a_players() {
    let middle = Vec2::new(240.0, 360.0);
    for button in [MouseButton::Left, MouseButton::Right] {
        let clicked = |scripted: bool| {
            let step = if button == MouseButton::Left {
                Step::Click(ClickTarget::Give)
            } else {
                Step::RightClick(ClickTarget::Give)
            };
            let (mut app, window, give, _) =
                fixture(if scripted { vec![step] } else { Vec::new() });
            app.world_mut()
                .entity_mut(give)
                .insert(bevy::ui::RelativeCursorPosition::default());
            app.init_resource::<Read>().add_systems(Update, read);
            if scripted {
                for ms in [0, 10, 260, 270, 280] {
                    frame_at(&mut app, ms);
                }
            } else {
                native_click_with(&mut app, window, middle, button, 0);
            }
            app.world_mut().remove_resource::<Read>().unwrap().0
        };
        let player = clicked(false);
        let pressed = if button == MouseButton::Left {
            Interaction::Pressed
        } else {
            Interaction::Hovered
        };
        assert_eq!(
            player,
            [
                (true, pressed, true, Some(Vec2::ZERO)),
                (false, Interaction::Hovered, true, Some(Vec2::ZERO)),
            ]
        );
        assert_eq!(clicked(true), player, "{button:?}");
    }
}

/// How often the window changed: its cursor's place, its focus and the rest
/// of what the operating system would be asked for.
#[derive(Default, Resource)]
pub(super) struct WindowChanges(pub(super) usize);

type ChangedWindow = Or<(
    Changed<Window>,
    Changed<bevy::window::CursorOptions>,
    Changed<bevy::window::CursorIcon>,
)>;

pub(super) fn count_window_changes(
    windows: Query<(), ChangedWindow>,
    mut changes: ResMut<WindowChanges>,
) {
    changes.0 += windows.iter().count();
}

/// The condition scripts run in the background on: the player's own mouse,
/// keyboard and focus are left alone. Writing the window's cursor position
/// would move the real mouse, so nothing a script does may touch it.
#[test]
fn a_scripts_input_never_touches_the_players_cursor_or_focus() {
    for focused in [false, true] {
        // The real pointer rests on the other button.
        let (mut app, entity, _, other) = fixture(vec![
            Step::Click(ClickTarget::Give),
            Step::RightClick(ClickTarget::Give),
            Step::ClickWith {
                keys: vec![KeyCode::AltLeft],
                target: ClickTarget::Give,
                right: true,
            },
            Step::HoldClick(ClickTarget::Give, Duration::from_millis(300)),
            Step::Press(vec![KeyCode::ShiftLeft, KeyCode::KeyA]),
            Step::Hold(vec![KeyCode::ArrowUp], Duration::from_millis(100)),
        ]);
        let physical = Vec2::new(440.0, 360.0);
        app.world_mut()
            .get_mut::<Window>(entity)
            .unwrap()
            .set_cursor_position(Some(physical));
        if focused {
            set_focus(&mut app, entity, true);
        }
        app.init_resource::<WindowChanges>()
            .add_systems(Last, count_window_changes);
        frame_at(&mut app, 0);
        app.world_mut().resource_mut::<WindowChanges>().0 = 0;
        for ms in (10..=4_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        assert_eq!(
            app.world().resource::<RunStatus>().phase(),
            Phase::Completed
        );
        assert_eq!(app.world().resource::<WindowChanges>().0, 0);
        let seen = app.world().resource::<Recorded>();
        for acted in [&seen.presses, &seen.left_clicks, &seen.right_releases] {
            assert!(!acted.is_empty() && !acted.contains(&other), "{acted:?}");
        }
        let window = app.world().get::<Window>(entity).unwrap();
        assert_eq!(window.cursor_position(), Some(physical));
        assert_eq!(window.focused, focused);
        // The count does see a change.
        set_focus(&mut app, entity, !focused);
        frame_at(&mut app, 4_010);
        assert_eq!(app.world().resource::<WindowChanges>().0, 1);
    }
}

#[test]
fn a_scripts_right_click_takes_its_own_loot_cell_not_the_one_under_the_real_pointer() {
    use crate::{online::testing, trade::Action};
    use eq_client_core::{
        ClientCommand, Coins, WorldEvent,
        loot::{LootCommand, LootResponse, LootUpdate},
    };
    let (mut app, window, scripted, native) = fixture(vec![
        Step::Press(vec![KeyCode::KeyL]),
        Step::Wait(Duration::from_millis(100)),
        Step::RightClick(ClickTarget::Trade(TradeClick::Take(1))),
    ]);
    for (cell, place) in [(native, 0), (scripted, 1)] {
        app.world_mut()
            .entity_mut(cell)
            .remove::<(crate::give::GiveButton, crate::skinned::AttackButton)>()
            .insert(Action::Take { place, auto: false });
    }
    let rx = scripted_loot_input(&mut app, scripted_loot_world(false));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    frame_at(&mut app, 0);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Looting(Stamped {
            command: LootCommand::Open { corpse_id: 9, .. },
            ..
        }))
    ));
    let items = crate::preview::items().into_iter().take(2).zip(0..);
    testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        std::iter::once(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins::default(),
        })
        .chain(items.map(|(mut item, place)| {
            item.details.flags.clear();
            LootUpdate::Item {
                place,
                item: Box::new(item),
            }
        }))
        .chain([LootUpdate::Listed { corpse_id: 9 }])
        .map(WorldEvent::Loot),
    );
    for ms in (10..=1_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Looting(Stamped {
            command: LootCommand::Take {
                place: 1,
                auto: true,
                ..
            },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_scripts_right_click_leaves_the_window_menu_under_the_players_pointer_alone() {
    use crate::windows::{DragHandle, Frame, WindowId, context};
    let (mut app, window, _, other) = fixture(vec![
        Step::RightClick(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
        Step::RightClick(ClickTarget::Give),
        Step::Click(ClickTarget::Give),
    ]);
    context::install(&mut app);
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .context_menus = true;
    // The player's pointer rests on another window's title bar.
    let frame = app
        .world_mut()
        .spawn((WindowId::Inventory, Frame::default(), Node::default()))
        .id();
    app.world_mut().entity_mut(other).insert(DragHandle(frame));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    let open = |app: &App| app.world().resource::<context::ContextMenu>().is_open();
    let clicks = |app: &App| app.world().resource::<Recorded>().right_releases.len();
    let mut ms = 0;
    while clicks(&app) == 0 {
        frame_at(&mut app, ms);
        assert!(!open(&app), "the script opened a menu at {ms} ms");
        ms += 10;
        assert!(ms < 1_000);
    }
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window,
        });
        frame_at(&mut app, ms);
        ms += 10;
        assert!(open(&app), "the player opens it");
    }
    while app.world().resource::<RunStatus>().phase() != Phase::Completed {
        frame_at(&mut app, ms);
        assert!(open(&app), "the script closed the player's menu at {ms} ms");
        ms += 10;
        assert!(ms < 5_000);
    }
    assert!(clicks(&app) >= 2);
}

#[test]
fn a_scripts_click_neither_opens_nor_closes_the_chat_line_for_the_player() {
    use crate::chat::{self, InGroup, InputBox, Panel};
    let (mut app, window, _, other) = fixture(vec![
        Step::Click(ClickTarget::Give),
        Step::Wait(Duration::from_secs(1)),
        Step::Click(ClickTarget::Give),
    ]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    // The player's pointer rests on the chat window's line.
    let chat = crate::windows::WindowId::Chat;
    app.world_mut()
        .entity_mut(other)
        .insert((Panel, InputBox, InGroup(chat)));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    let composing = |app: &App| app.world().resource::<crate::keys::Typing>().composing;
    let clicks = |app: &App| app.world().resource::<Recorded>().left_clicks.len();
    let press = |app: &mut App, ms: &mut u64| {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
            frame_at(app, *ms);
            *ms += 10;
        }
    };
    let mut ms = 0;
    while clicks(&app) == 0 {
        frame_at(&mut app, ms);
        assert!(!composing(&app), "the script opened the line at {ms} ms");
        ms += 10;
        assert!(ms < 1_000);
    }
    press(&mut app, &mut ms);
    assert!(composing(&app), "the player opens it");
    while app.world().resource::<RunStatus>().phase() != Phase::Completed {
        frame_at(&mut app, ms);
        assert!(composing(&app), "the script closed the line at {ms} ms");
        ms += 10;
        assert!(ms < 5_000);
    }
    // Their own click on the game does close it.
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(5.0, 5.0)));
    press(&mut app, &mut ms);
    assert!(!composing(&app));
}

#[test]
fn a_scripts_key_waits_while_the_player_has_a_chat_line_open() {
    use crate::chat::{self, ChatState, InGroup, InputBox, Panel};
    let line = || {
        let group = InGroup(crate::windows::WindowId::Chat);
        (Panel, InputBox, group, InheritedVisibility::VISIBLE)
    };
    let key = || Step::Press(vec![KeyCode::KeyX]);
    let done = |app: &App| app.world().resource::<RunStatus>().phase();
    let draft = |app: &App| app.world().resource::<ChatState>().draft().to_owned();
    // The player opens the line and leaves it open.
    let (mut app, window, _, other) = fixture(vec![Step::Wait(Duration::from_millis(100)), key()]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    app.world_mut().entity_mut(other).insert(line());
    let press = |app: &mut App, ms: u64, at: Vec2| {
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(at));
        for (state, ms) in [(ButtonState::Pressed, ms), (ButtonState::Released, ms + 10)] {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
            frame_at(app, ms);
        }
    };
    press(&mut app, 0, Vec2::new(440.0, 360.0));
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    for ms in (20..2_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(done(&app), Phase::WaitingForInput);
    assert_eq!(draft(&app), "");
    // Once they close it, the key goes to the game.
    press(&mut app, 2_000, Vec2::new(5.0, 5.0));
    for ms in (2_020..2_200).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(done(&app), Phase::Completed);
    assert_eq!(draft(&app), "");
    // A line the script opened takes the script's keys.
    let (mut app, _, target, _) = fixture(vec![Step::Click(ClickTarget::Give), key()]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    app.world_mut().entity_mut(target).insert(line());
    for ms in (0..1_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(done(&app), Phase::Completed);
    assert_eq!(draft(&app), "x");
}

#[test]
fn words_the_player_adds_to_a_scripts_line_make_it_theirs() {
    use crate::chat::{self, ChatState, InGroup, InputBox, Panel};
    use bevy::input::keyboard::{Key, KeyboardInput};
    let key = |key| Step::Press(vec![key]);
    let (mut app, window, target, _) = fixture(vec![
        Step::Click(ClickTarget::Give),
        key(KeyCode::KeyX),
        Step::Wait(Duration::from_secs(1)),
        key(KeyCode::Enter),
        key(KeyCode::KeyX),
    ]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    app.world_mut().entity_mut(target).insert((
        Panel,
        InputBox,
        InGroup(crate::windows::WindowId::Chat),
        InheritedVisibility::VISIBLE,
    ));
    let draft = |app: &App| app.world().resource::<ChatState>().draft().to_owned();
    let types = |app: &mut App, ms: u64, key_code, logical_key: Key| {
        for (state, ms) in [(ButtonState::Pressed, ms), (ButtonState::Released, ms + 10)] {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                text: match &logical_key {
                    Key::Character(text) => Some(text.clone()),
                    _ => None,
                },
                logical_key: logical_key.clone(),
                state,
                repeat: false,
                window,
            });
            frame_at(app, ms);
        }
    };
    let mut ms = 0;
    while draft(&app) != "x" {
        frame_at(&mut app, ms);
        ms += 10;
        assert!(ms < 1_000);
    }
    for _ in 0..10 {
        frame_at(&mut app, ms);
        ms += 10;
    }
    types(&mut app, ms, KeyCode::KeyH, Key::Character("h".into()));
    ms += 20;
    // The script's Enter does not send the line, however long it waits.
    for _ in 0..300 {
        frame_at(&mut app, ms);
        ms += 10;
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(draft(&app), "xh");
    // Once the player closes it, the script starts a line of its own.
    types(&mut app, ms, KeyCode::Escape, Key::Escape);
    ms += 20;
    while app.world().resource::<RunStatus>().phase() != Phase::Completed {
        frame_at(&mut app, ms);
        ms += 10;
        assert!(ms < 10_000);
    }
    assert_eq!(draft(&app), "x");
    let mut chat = app.world_mut().resource_mut::<ChatState>();
    assert_eq!(chat.recalled(), "xh");
}

#[test]
fn a_scripts_key_waits_for_a_line_the_player_opened_within_one_frame() {
    use crate::chat::{self, ChatState, InGroup, InputBox, Panel};
    let (mut app, window, _, other) = fixture(vec![Step::Press(vec![KeyCode::KeyX])]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    app.world_mut().entity_mut(other).insert((
        Panel,
        InputBox,
        InGroup(crate::windows::WindowId::Chat),
        InheritedVisibility::VISIBLE,
    ));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    // Both edges of the player's click in one frame, as in a slow frame.
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
    }
    frame_at(&mut app, 0);
    assert!(app.world().resource::<crate::keys::Typing>().composing);
    for ms in (10..500).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::WaitingForInput
    );
    assert_eq!(app.world().resource::<ChatState>().draft(), "");
}

#[test]
fn a_script_opens_an_empty_line_and_never_sends_the_words_the_player_left() {
    use crate::chat::{self, ChatState, Send};
    use bevy::input::keyboard::{Key, KeyboardInput};
    let key = |key| Step::Press(vec![key]);
    let (mut app, window, target, _) = fixture(vec![
        Step::Click(ClickTarget::Give),
        key(KeyCode::Enter),
        key(KeyCode::KeyX),
        // Its own word is still there when it opens the line again.
        key(KeyCode::Escape),
        key(KeyCode::Enter),
        // And its Send sends its own word, from the closed line too.
        key(KeyCode::Escape),
        Step::Click(ClickTarget::Give),
    ]);
    app.add_systems(Update, chat::input.in_set(crate::keys::Keyboard::Line));
    app.world_mut()
        .entity_mut(target)
        .insert(Send(crate::windows::WindowId::Chat));
    let draft = |app: &App| app.world().resource::<ChatState>().draft().to_owned();
    // The player types a word and closes the line on it.
    let mut ms = 0;
    for (key_code, logical_key) in [
        (KeyCode::Enter, Key::Enter),
        (KeyCode::KeyH, Key::Character("h".into())),
        (KeyCode::Escape, Key::Escape),
    ] {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                text: match &logical_key {
                    Key::Character(text) => Some(text.clone()),
                    _ => None,
                },
                logical_key: logical_key.clone(),
                state,
                repeat: false,
                window,
            });
            frame_at(&mut app, ms);
            ms += 10;
        }
    }
    assert!(!app.world().resource::<crate::keys::Typing>().composing);
    assert_eq!(draft(&app), "h");
    // The script's Send leaves the word, and its Enter opens an empty line. Its
    // own word stays. Offline, a sent line is refused and stays too.
    let mut drafts = vec![draft(&app)];
    while app.world().resource::<RunStatus>().phase() != Phase::Completed {
        frame_at(&mut app, ms);
        ms += 10;
        if drafts.last() != Some(&draft(&app)) {
            drafts.push(draft(&app));
        }
        assert!(ms < 5_000);
    }
    assert_eq!(drafts, ["h", "", "x"]);
    // Only a line that was sent, or one set aside, is brought back.
    let mut chat = app.world_mut().resource_mut::<ChatState>();
    assert_eq!(chat.recalled(), "x");
    assert_eq!(chat.recalled(), "h");
}

#[test]
fn a_scripts_click_follows_no_help_link_under_the_players_pointer() {
    use crate::help;
    use bevy::text::{
        ComputedTextBlock, LineBreak, RunGeometry, TextBounds, TextLayoutInfo, TextPipeline,
    };
    #[derive(Default, Resource)]
    struct Followed(usize);
    let (mut app, window, _, page) = fixture(vec![Step::Click(ClickTarget::Give)]);
    app.add_message::<help::Clicked>()
        .init_resource::<Followed>()
        .add_systems(
            Update,
            (
                help::click::<help::Page, help::Clicked>,
                |mut links: MessageReader<help::Clicked>, mut followed: ResMut<Followed>| {
                    followed.0 += links.read().count();
                },
            )
                .chain(),
        );
    // One link fills the page the player's pointer rests on.
    let link = app.world_mut().spawn(help::Link("page".into())).id();
    let mut block = ComputedTextBlock::default();
    TextPipeline::default()
        .update_buffer(
            &Assets::default(),
            std::iter::once((
                link,
                1,
                bevy::text::TextElement::Text {
                    text: "",
                    font: &TextFont::default(),
                    color: Color::WHITE,
                    line_height: default(),
                    letter_spacing: default(),
                },
            )),
            LineBreak::NoWrap,
            Justify::Left,
            TextBounds::UNBOUNDED,
            1.0,
            &mut block,
            &mut default(),
            &mut default(),
            Vec2::splat(100.0),
            bevy::text::RemSize(16.0),
        )
        .unwrap();
    app.world_mut().entity_mut(page).insert((
        help::Page,
        block,
        TextLayoutInfo {
            run_geometry: vec![RunGeometry {
                section_index: 0,
                bounds: Rect::new(-100.0, -100.0, 100.0, 100.0),
                ..default()
            }],
            ..default()
        },
    ));
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_cursor_position(Some(Vec2::new(440.0, 360.0)));
    for ms in (0..1_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert_eq!(app.world().resource::<Recorded>().left_clicks.len(), 1);
    assert_eq!(app.world().resource::<Followed>().0, 0);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window,
    });
    frame_at(&mut app, 1_010);
    assert_eq!(app.world().resource::<Followed>().0, 1);
}

#[test]
fn a_script_holds_its_mouse_button_while_another_window_comes_to_the_front() {
    let (mut app, window, give, _) = fixture(vec![Step::HoldClick(
        ClickTarget::Give,
        Duration::from_millis(300),
    )]);
    set_focus(&mut app, window, true);
    let held = |app: &App| {
        app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    };
    let mut ms = 0;
    while !held(&app) {
        frame_at(&mut app, ms);
        ms += 10;
        assert!(ms < 1_000);
    }
    crate::keys::testing::lose_window(&mut app);
    assert!(!held(&app));
    frame_at(&mut app, ms);
    assert!(held(&app));
    assert_eq!(interaction(&app, give), Interaction::Pressed);
    for ms in (ms..2_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    assert!(!held(&app));
    assert_eq!(
        app.world().resource::<RunStatus>().phase(),
        Phase::Completed
    );
    let seen = app.world().resource::<Recorded>();
    assert_eq!(
        (&seen.presses, &seen.left_clicks),
        (&vec![give], &vec![give])
    );
}
