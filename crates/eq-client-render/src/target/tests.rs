use super::*;
use crate::controls_base::Interaction;
use eq_client_core::doors::DoorCommand;
use eq_client_core::inventory::InventoryCommand;
use eq_client_core::{SpawnState, WorldPosition};
use eq_client_core::{exchange::TradeCommand, stamp::Stamp, stamp::Stamped};
use eq_client_core::{stamp::Admitted, targets::TargetAnswer};

/// Submit a name as the chat line and script slash step do, then run the target
/// system so the test observes the command actually sent and the local choice.
fn type_target(app: &mut App, query: &str) {
    crate::chat::commands::testing::typed_in(app, &format!("/target {query}")).unwrap();
    app.update();
}

#[test]
fn a_typed_name_follows_the_installed_clients_rule() {
    use crate::online::testing;

    // One near with a longer name, and one past the zone's range whose name
    // is the shortest once its digits are dropped.
    for (client, expected) in [(InstalledClient::Titanium, 8), (InstalledClient::EqMac, 9)] {
        let (mut app, commands, ..) = target_app();
        let mut settings = crate::ViewerSettings::default();
        settings.0.installed_client = client;
        app.insert_resource(settings);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::enter(&mut online, 1, testing::player(7), Some(2400.));
            let mut near = testing::pet(8, 0);
            near.name = "a_bat_wing001".into();
            near.position.x = 5.;
            let mut far = testing::pet(9, 0);
            far.name = "a_bat002".into();
            far.position.x = 3000.;
            testing::spawns(&mut online, vec![near, far]);
        }
        type_target(&mut app, "a bat");
        assert!(
            matches!(
                commands.try_recv(),
                Ok(ClientCommand::Target(Stamped {
                    command: TargetCommand::Select { spawn_id, .. },
                    ..
                })) if spawn_id == Some(expected)
            ),
            "{client:?}"
        );
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn corpse_name_selection_observes_the_zone_range_before_matching_either_spelling() {
    use crate::online::testing;

    for (name, x, expected) in [
        ("Example's corpse", 400., Some(8)),
        ("Example`s corpse", 2399., Some(8)),
        ("Example's corpse", 2400., Some(8)),
        ("Example`s corpse", 2400., Some(8)),
        ("Example's corpse", 2401., None),
        ("Example`s corpse", 2401., None),
        ("a bat's corpse", 2401., Some(9)),
    ] {
        let (mut app, commands, ..) = target_app();
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::enter(&mut online, 1, testing::player(7), Some(2400.));
            let mut own = testing::pet(8, 0);
            own.kind = SpawnKind::NpcCorpse;
            own.name = "Example`s_corpse00".into();
            own.position.x = x;
            let mut other = testing::pet(9, 0);
            other.kind = SpawnKind::NpcCorpse;
            other.name = "a_bat's_corpse01".into();
            other.position.x = 5.;
            testing::spawns(&mut online, vec![own, other]);
            // A miss must actually clear an existing, different selection.
            online.select_target(Some(7));
        }
        type_target(&mut app, name);
        let ClientCommand::Target(Stamped {
            command: TargetCommand::Select { spawn_id, .. },
            ..
        }) = commands.try_recv().unwrap()
        else {
            panic!("expected a target selection for {name} at {x}");
        };
        assert_eq!(spawn_id, expected, "{name} at {x}");
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            expected
        );
        assert!(commands.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::All)
                .len(),
            0
        );
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn a_refused_spawn_keeps_the_target_by_click_or_cycle_and_a_name_matching_none_clears_it() {
    use crate::online::testing as session;
    const GUARD: u16 = 41;
    const CONTROLLER: u16 = 42;
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    crate::keys::testing::bind(
        &mut app,
        Act::TargetNext,
        crate::keys::Chord::key(KeyCode::Tab),
    );
    let mut meshes = Assets::<Mesh>::default();
    // The controller is drawn under the cursor; the guard, far to the
    // side, has nothing a click could meet.
    let body = app
        .world_mut()
        .spawn((
            Transform::default(),
            Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        ))
        .id();
    let guard = app
        .world_mut()
        .spawn(Transform::from_xyz(500.0, 0.0, 0.0))
        .id();
    app.insert_resource(meshes);
    {
        let mut nearby = app.world_mut().resource_mut::<NearbyEntities>();
        nearby.rendered.insert(CONTROLLER, body);
        nearby.rendered.insert(GUARD, guard);
    }
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut controller = session::pet(CONTROLLER, 99);
        controller.pet_owner = None;
        controller.name = "zone_controller".into();
        controller.body_type = Some(11);
        let mut npc = session::pet(GUARD, 99);
        npc.pet_owner = None;
        npc.name = "Guard_Synthetic".into();
        npc.body_type = Some(1);
        session::spawns(&mut online, vec![controller, npc]);
        online.select_target(Some(GUARD));
    }
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    windows
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::new(400.0, 300.0)));
    let selected = |app: &App| {
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected
    };
    let said = |app: &App| {
        app.world()
            .resource::<super::super::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .len()
    };
    let lines = said(&app);

    // A left or right click on the controller in front: the target stays,
    // nothing is sent, nothing is said.
    for button in [MouseButton::Left, MouseButton::Right] {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.reset_all();
        mouse.press(button);
        app.update();
        assert_eq!(selected(&app), Some(GUARD), "{button:?}");
    }
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    assert!(commands.try_recv().is_err());
    assert_eq!(
        app.world().resource::<Outbox>().take_refused(),
        Vec::<crate::outbox::Refusal>::new()
    );
    assert_eq!(said(&app), lines);

    // Target Next, bound to Tab, passes over it: from the guard it stays on the guard,
    // so nothing is sent again.
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Tab);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    assert_eq!(selected(&app), Some(GUARD));
    assert!(commands.try_recv().is_err());

    // `/target` by its name finds no target, as for a spawn not there:
    // Titanium then sends the target naming no one, with no line (read
    // R49-33 b).
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(crate::target::Named("zone controller".into()));
    app.update();
    assert_eq!(selected(&app), None);
    assert!(matches!(
        commands.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select { spawn_id: None, .. },
            ..
        }))
    ));
    assert!(commands.try_recv().is_err());
    assert_eq!(said(&app), lines);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered integration scenario and its assertions together"
)]
fn keyboard_cycles_only_rendered_entities_and_keeps_targets_until_they_are_gone() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (crate::escape_route::route, input).chain());
    // Titanium's Tab is Toggle Target, so cycling is an explicit user
    // assignment both ways.
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::TargetNext,
        crate::keys::Chord::key(KeyCode::Tab),
    );
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::TargetPrevious,
        crate::keys::Chord::shift(KeyCode::Tab),
    );
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
        for id in [2, 3, 4] {
            crate::online::testing::spawn_entry(
                &mut online,
                id,
                SpawnState {
                    body_type: None,
                    class: None,
                    spawn_id: id,
                    name: format!("Synthetic {id}"),
                    kind: SpawnKind::Player,
                    race: 1,
                    gender: 0,
                    position: WorldPosition {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        heading: 0.0,
                    },
                    velocity: [0.0; 3],
                    forward: 0.0,
                    walk_speed: 0.0,
                    run_speed: 0.0,
                    size: 0.0,
                    invisible: false,
                    appearance: eq_client_core::outfit::Appearance::default(),
                    level: 0,
                    listing: eq_client_core::listing::Listing::default(),
                    name_parts: eq_client_core::names::NameParts::default(),
                    pet_owner: None,
                    hp_percent: None,
                    posture: None,
                },
            );
        }
    }
    for id in [2, 3] {
        let entity = app.world_mut().spawn(Transform::default()).id();
        app.world_mut()
            .resource_mut::<NearbyEntities>()
            .rendered
            .insert(id, entity);
    }
    let press = |app: &mut App, key, shift| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        if shift {
            keys.press(KeyCode::ShiftLeft);
        }
        keys.press(key);
        app.update();
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected
    };
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    assert_eq!(press(&mut app, KeyCode::Escape, false), Some(2));
    {
        let mut typing = app.world_mut().resource_mut::<crate::keys::Typing>();
        typing.composing = false;
        typing.take_escape();
    }
    assert_eq!(press(&mut app, KeyCode::Escape, false), Some(2));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .release_escape();
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(3));
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    assert_eq!(press(&mut app, KeyCode::Tab, true), Some(3));
    assert_eq!(press(&mut app, KeyCode::Escape, false), None);
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let again = app
        .world()
        .resource::<OnlineState>()
        .world()
        .spawn(2)
        .unwrap()
        .state
        .clone();
    crate::online::testing::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![again],
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    // A visibility change clears a selected target and removes it from Tab cycling.
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Visibility {
            spawn_id: 2,
            state: eq_client_core::vision::Invisibility::Titanium(1),
        }],
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(3));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Visibility {
            spawn_id: 2,
            state: eq_client_core::vision::Invisibility::Titanium(0),
        }],
    );
    assert_eq!(press(&mut app, KeyCode::Tab, false), Some(2));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    // Leaving the drawing range keeps the target, as in EQ; despawning clears it.
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .remove(&2);
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        Some(2)
    );
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Despawn(2)],
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        crate::online::testing::player(1),
    );
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
}

#[test]
fn a_separately_bound_clear_target_uses_the_existing_target_owner() {
    let (mut app, receiver, _, _) = target_app();
    crate::keys::testing::bind(
        &mut app,
        Act::ClearTarget,
        crate::keys::Chord::key(KeyCode::KeyK),
    );
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(7));
    let selected = |app: &App| {
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected
    };
    let press = |app: &mut App| {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        input.press(KeyCode::KeyK);
        app.update();
    };
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    press(&mut app);
    assert_eq!(selected(&app), Some(7));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    press(&mut app);
    assert_eq!(selected(&app), None);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select { spawn_id: None, .. },
            ..
        }))
    ));
    // Titanium's key 200 says line 12375 only when it dropped a target.
    let said = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .into_iter()
            .map(|(_, line)| line.message.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(said(&app), [TARGET_CLEARED_WORDS]);
    press(&mut app);
    assert_eq!(said(&app), [TARGET_CLEARED_WORDS]);
}

#[test]
fn tab_swaps_between_the_player_and_the_target_it_last_left() {
    // The player is spawn 7.
    let (mut app, receiver, _, _) = target_app();
    // Each choice goes to the server; the queue is drained as it would be.
    let tab = |app: &mut App| {
        let selected = target_key(app, KeyCode::Tab);
        while receiver.try_recv().is_ok() {}
        selected
    };
    crate::online::testing::connect(&mut app.world_mut().resource_mut::<OnlineState>(), true);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        target_key_actor(&mut online, 2, "Second", SpawnKind::Player, 20.0, None);
        target_key_actor(&mut online, 3, "Third", SpawnKind::Player, 21.0, None);
    }
    // No target, and nothing left yet: Tab targets the player, and again
    // stays there.
    assert_eq!(tab(&mut app), Some(7));
    assert_eq!(tab(&mut app), Some(7));
    // From another target it goes to the player, and back.
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    assert_eq!(tab(&mut app), Some(7));
    assert_eq!(tab(&mut app), Some(2));
    assert_eq!(tab(&mut app), Some(7));
    // Only Tab sets what it goes back to: another target chosen from the
    // player and then dropped leaves it as it was.
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(3));
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(7));
    assert_eq!(tab(&mut app), Some(2));
    // No target: the player, and then back to the one kept.
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(None);
    assert_eq!(tab(&mut app), Some(7));
    assert_eq!(tab(&mut app), Some(2));
    assert_eq!(tab(&mut app), Some(7));
    // Once that spawn is gone, Tab from the player does nothing.
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Despawn(2)],
    );
    assert_eq!(tab(&mut app), Some(7));
}

fn target_key(app: &mut App, key: KeyCode) -> Option<u16> {
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.reset_all();
    input.press(key);
    app.update();
    app.world()
        .resource::<OnlineState>()
        .world()
        .target()
        .selected
}

fn target_key_actor(
    online: &mut OnlineState,
    id: u16,
    name: &str,
    kind: SpawnKind,
    x: f32,
    pet_owner: Option<u16>,
) {
    let mut actor = crate::online::testing::pet(id, 7);
    actor.name = name.to_owned();
    actor.kind = kind;
    actor.position.x = x;
    actor.pet_owner = pet_owner;
    crate::online::testing::spawn_entry(online, id, actor);
}

#[test]
fn titanium_party_keys_use_the_received_roster_order() {
    use eq_client_core::{WorldEvent, group::GroupUpdate};
    let (mut app, receiver, _, _) = target_app();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        target_key_actor(&mut online, 9, "First", SpawnKind::Player, 21.0, None);
        target_key_actor(&mut online, 8, "Second", SpawnKind::Player, 20.0, None);
        target_key_actor(&mut online, 12, "Group Pet", SpawnKind::Npc, 22.0, Some(9));
        target_key_actor(&mut online, 13, "Own Pet", SpawnKind::Npc, 5.0, Some(7));
        crate::online::testing::news(
            &mut online,
            ["FIRST", "Second", "Out Of Zone"].map(|member| {
                WorldEvent::Group(GroupUpdate::Joined {
                    member: member.into(),
                })
            }),
        );
    }
    assert_eq!(target_key(&mut app, KeyCode::F2), Some(9));
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(9),
                ..
            },
            ..
        }))
    ));
    assert_eq!(target_key(&mut app, KeyCode::F2), Some(12));
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(12),
                ..
            },
            ..
        }))
    ));
    assert_eq!(target_key(&mut app, KeyCode::F3), Some(8));
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(8),
                ..
            },
            ..
        }))
    ));
    assert_eq!(target_key(&mut app, KeyCode::F6), Some(8));
    assert!(receiver.try_recv().is_err());
    assert_eq!(target_key(&mut app, KeyCode::F4), None);
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select { spawn_id: None, .. },
            ..
        }))
    ));
    assert_eq!(target_key(&mut app, KeyCode::F1), Some(7));
    assert!(receiver.try_recv().is_ok());
    assert_eq!(target_key(&mut app, KeyCode::F1), Some(13));
    assert!(matches!(
        receiver.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(13),
                ..
            },
            ..
        }))
    ));
}

#[test]
fn titanium_nearest_and_category_cycle_keep_independent_distance_ranked_lists() {
    let (mut app, receiver, _, _) = target_app();
    crate::keys::testing::bind(
        &mut app,
        Act::CyclePlayers,
        crate::keys::Chord::key(KeyCode::KeyK),
    );
    crate::keys::testing::bind(
        &mut app,
        Act::CycleNpcs,
        crate::keys::Chord::key(KeyCode::KeyJ),
    );
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        for (id, kind, distance, owner) in [
            (8, SpawnKind::Player, 37.0, None),
            (9, SpawnKind::Player, 18.0, None),
            (10, SpawnKind::Npc, 40.0, None),
            (11, SpawnKind::Npc, 21.0, None),
            (12, SpawnKind::Npc, 3.0, Some(7)),
            (13, SpawnKind::Npc, 501.0, None),
        ] {
            target_key_actor(&mut online, id, "Candidate", kind, distance, owner);
        }
    }
    for (key, expected) in [
        (KeyCode::F7, 9),
        (KeyCode::F8, 11),
        (KeyCode::KeyK, 8),
        (KeyCode::KeyJ, 10),
        (KeyCode::KeyK, 9),
        (KeyCode::KeyJ, 11),
    ] {
        assert_eq!(target_key(&mut app, key), Some(expected), "{key:?}");
        assert!(
            matches!(receiver.try_recv(), Ok(ClientCommand::Target(Stamped { command: TargetCommand::Select { spawn_id: Some(id), .. }, .. })) if id == expected)
        );
    }
}

#[test]
fn the_target_keys_pass_over_a_mac_servers_unseen_triggers() {
    for key in [KeyCode::F8, KeyCode::KeyJ, KeyCode::KeyK] {
        let (mut app, receiver, _, _) = target_app();
        for (act, chord) in [
            (Act::CycleNpcs, KeyCode::KeyJ),
            (Act::TargetNext, KeyCode::KeyK),
        ] {
            crate::keys::testing::bind(&mut app, act, crate::keys::Chord::key(chord));
        }
        // The trigger, an invisible man, stands nearer than the guard.
        for (id, race, body_type, distance) in [(8, 127, 67, 5.0), (9, 1, 1, 20.0)] {
            let entity = app.world_mut().spawn(Transform::default()).id();
            app.world_mut()
                .resource_mut::<NearbyEntities>()
                .rendered
                .insert(id, entity);
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            crate::online::testing::generation(&mut online, eq_client_core::GameDialect::EqMac);
            let mut npc = crate::online::testing::pet(id, 7);
            npc.pet_owner = None;
            npc.race = race;
            npc.body_type = Some(body_type);
            npc.position.x = distance;
            crate::online::testing::spawn_entry(&mut online, id, npc);
        }
        assert_eq!(target_key(&mut app, key), Some(9), "{key:?}");
        assert!(matches!(
            receiver.try_recv(),
            Ok(ClientCommand::Target(Stamped {
                command: TargetCommand::Select {
                    spawn_id: Some(9),
                    ..
                },
                ..
            }))
        ));
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn recall_swaps_two_targets_but_rejects_recycled_ids_and_new_admissions() {
    let (mut app, receiver, _, _) = target_app();
    crate::keys::testing::bind(
        &mut app,
        Act::LastTarget,
        crate::keys::Chord::key(KeyCode::KeyK),
    );
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        target_key_actor(&mut online, 8, "Nearby", SpawnKind::Player, 10.0, None);
        online.select_target(Some(8));
    }
    assert_eq!(target_key(&mut app, KeyCode::F1), Some(7));
    assert!(receiver.try_recv().is_ok());
    assert_eq!(target_key(&mut app, KeyCode::KeyK), Some(8));
    assert!(receiver.try_recv().is_ok());
    assert_eq!(target_key(&mut app, KeyCode::KeyK), Some(7));
    assert!(receiver.try_recv().is_ok());
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        target_key_actor(&mut online, 8, "Replacement", SpawnKind::Player, 3.0, None);
    }
    assert_eq!(target_key(&mut app, KeyCode::KeyK), Some(7));
    assert!(receiver.try_recv().is_err());
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::admit(&mut online, 2, crate::online::testing::player(7));
        target_key_actor(
            &mut online,
            8,
            "New Admission",
            SpawnKind::Player,
            3.0,
            None,
        );
    }
    assert_eq!(target_key(&mut app, KeyCode::KeyK), None);
    assert!(receiver.try_recv().is_err());
}

fn target_app() -> (
    App,
    std::sync::mpsc::Receiver<ClientCommand>,
    Entity,
    Entity,
) {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(
        &mut online,
        1,
        eq_client_core::PlayerState {
            name: "Example".into(),
            titanium_environment: None,
            titanium_profile_type: None,
            titanium_profile_expansions: None,
            titanium_aa_game_master: None,
            base_attributes: None,
            spawn_id: 7,
            race: 1,
            gender: 0,
            class: Some(2),
            deity: None,
            level: 1,
            position: WorldPosition::default(),
            mana: 0,
            endurance: None,
            skills: None,
            practice_points: None,
            languages: None,
            intoxication: None,
            disciplines: None,
            spell_refresh_ms: None,
            memorized_spells: [None; 8],
            size: 6.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            hp_percent: Some(55),
            appearance: eq_client_core::outfit::Appearance::default(),
            listing: eq_client_core::listing::Listing::default(),
            name_parts: eq_client_core::names::NameParts::default(),
            posture: None,
        },
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    app.insert_resource(online)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<NearbyEntities>()
        .init_resource::<super::super::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .init_resource::<super::super::trade::TradeState>()
        .init_resource::<super::super::escape::Escape>()
        .init_resource::<super::super::escape::TargetClear>()
        .init_resource::<crate::clicks::Holds>()
        .init_resource::<super::ScenePointer>()
        .init_resource::<crate::inventory::InventoryState>()
        .init_resource::<crate::confirm::Asked>()
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .add_systems(Update, (input, update).chain());
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        PrimaryWindow,
    ));
    let label = app.world_mut().spawn((TargetName, Text::default())).id();
    let bar = app.world_mut().spawn((TargetHp, Node::default())).id();
    (app, rx, label, bar)
}

fn scene_camera(app: &mut App) {
    let mut camera = Camera::default();
    camera.computed.clip_from_view =
        bevy::math::proj::perspective_infinite_reverse(std::f32::consts::FRAC_PI_4, 4.0 / 3.0, 0.1);
    camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
        physical_size: UVec2::new(800, 600),
        scale_factor: 1.0,
    });
    app.world_mut().spawn((
        camera,
        GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 10.0)),
        crate::OrbitCamera {
            focus: Vec3::ZERO,
            radius: 10.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
    ));
}

fn loot_casting_input_app(
    enabled: bool,
    pending: bool,
    song: bool,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    let mut player = crate::online::testing::player(7);
    player.class = Some(if song { 8 } else { 2 });
    crate::online::testing::admit(&mut online, 1, player);
    crate::online::testing::casting_options(&mut online, enabled);
    crate::online::testing::spell(
        &mut online,
        eq_client_core::SpellUpdate::Began {
            caster_id: 7,
            spell_id: 42,
            duration_ms: 10000,
        },
    );
    if song {
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::CastAnswer(Admitted {
                session_id: 1,
                event: eq_client_core::CastAnswer::Singing { spell_id: Some(42) },
            })],
        );
    }
    crate::online::testing::pending_cast(&mut online, pending.then_some(43));
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, (input, crate::trade::input).chain());
    crate::keys::testing::install(&mut app);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    scene_camera(&mut app);
    body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(42));
    (app, rx)
}

#[test]
fn loot_casting_real_right_click_and_loot_key_share_the_applied_gate() {
    for right in [false, true] {
        for (enabled, pending, song) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (false, false, true),
        ] {
            let (mut app, rx) = loot_casting_input_app(enabled, pending, song);
            if right {
                let world = app.world_mut();
                let mut windows = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
                windows
                    .single_mut(world)
                    .unwrap()
                    .set_cursor_position(Some(Vec2::new(400.0, 300.0)));
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .press(MouseButton::Right);
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .clear();
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .release(MouseButton::Right);
            } else {
                crate::keys::testing::bind(
                    &mut app,
                    Act::Loot,
                    crate::keys::Chord::key(KeyCode::KeyL),
                );
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::KeyL);
            }
            app.update();
            let sent: Vec<_> = rx.try_iter().collect();
            let opens = sent
                .iter()
                .filter(|command| {
                    matches!(
                        command,
                        ClientCommand::Looting(Stamped {
                            stamp: Stamp { session_id: 1, .. },
                            command: eq_client_core::loot::LootCommand::Open { corpse_id: 42 }
                        })
                    )
                })
                .count();
            let allowed = !pending && (enabled || song);
            assert_eq!(
                opens,
                usize::from(allowed),
                "right={right} enabled={enabled} pending={pending} song={song}: {sent:?}"
            );
            assert!(
                sent.iter().all(|command| matches!(
                    command,
                    ClientCommand::Looting(Stamped {
                        command: eq_client_core::loot::LootCommand::Open { corpse_id: 42 },
                        ..
                    }) | ClientCommand::Target(Stamped {
                        command: TargetCommand::Select {
                            spawn_id: Some(42),
                            ..
                        },
                        ..
                    })
                )),
                "{sent:?}"
            );
            assert_eq!(
                app.world()
                    .resource::<crate::online::OnlineState>()
                    .world()
                    .loot()
                    .is_some(),
                allowed
            );
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.update();
            assert!(rx.try_recv().is_err(), "no held replay");
        }
    }
}

#[test]
fn a_native_spawn_click_queues_one_offer_and_keeps_the_outbox_feedback() {
    use crate::online::testing as session;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    const NPC: u16 = 42;
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    let mut meshes = Assets::<Mesh>::default();
    let body = app
        .world_mut()
        .spawn((
            Transform::default(),
            Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        ))
        .id();
    app.insert_resource(meshes);
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(NPC, body);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::spawns(&mut online, vec![session::pet(NPC, 99)]);
        online.select_target(Some(NPC));
        let mut item = crate::preview::items().into_iter().next().unwrap();
        item.slot = InventorySlot::CURSOR;
        session::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    }
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    windows
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::new(400.0, 300.0)));
    let click = |app: &mut App| {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.reset(MouseButton::Left);
        mouse.press(MouseButton::Left);
        app.update();
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        mouse.release(MouseButton::Left);
        app.update();
    };

    // The existing target is unchanged, so only the offer enters the queue.
    click(&mut app);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Trade(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: TradeCommand::Offer { with_id: NPC, .. }
        })
    ));
    // Clicking again while the offer is pending is a silent no-op.
    click(&mut app);
    assert!(commands.try_recv().is_err());
    assert_eq!(
        app.world().resource::<Outbox>().take_refused(),
        Vec::<crate::outbox::Refusal>::new()
    );

    app.world_mut().resource_mut::<OnlineState>().close_trade();
    app.world_mut().resource_mut::<Outbox>().connect(None);
    click(&mut app);
    assert_eq!(
        app.world().resource::<Outbox>().take_refused(),
        [crate::outbox::Refusal::Offline]
    );
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .exchange()
            .is_none()
    );
}

/// A door with id 0 in the middle of the view, drawn with its pick mesh.
fn door_scene(app: &mut App) {
    door_scene_of(
        app,
        vec![[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [0.0, 2.0, 0.0]],
        vec![0, 1, 2],
    );
}

/// Door 0 of model TEST, these faces, before the test camera.
fn door_scene_of(app: &mut App, positions: Vec<[f32; 3]>, indices: Vec<u32>) {
    app.init_resource::<Time>()
        .init_resource::<super::super::doors::Hinges>()
        .init_resource::<super::super::doors::LiftReach>();
    let source = eq_client_assets::ZoneModel {
        name: "TEST".into(),
        primitives: vec![eq_client_assets::ZonePrimitive {
            positions,
            indices,
            normals: Vec::new(),
            texture_coordinates: Vec::new(),
            texture: None,
            material_mode: eq_client_assets::MaterialMode::Opaque,
            light: Vec::new(),
        }],
        materials: vec![eq_client_assets::ObjectMaterial {
            double_sided: true,
            animation: None,
        }],
        collision: Vec::new(),
        no_hit_collision: Vec::new(),
        vertex_count: None,
        radius: None,
    };
    let mut models = super::super::doors::Models::default();
    models.0.insert(
        "TEST".into(),
        super::super::doors::Model {
            // Simulate render-world extraction. No CPU mesh remains.
            primitives: vec![(Handle::default(), Handle::default())],
            collision: Vec::new(),
            pick: super::super::doors::PickMesh::from_model(&source),
            radius: None,
        },
    );
    app.insert_resource(models)
        .add_systems(Update, super::super::doors::reconcile.before(input));
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 100;
    crate::online::testing::doors(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        &eq_client_core::doors::decode(0x4c24, &bytes)
            .unwrap()
            .unwrap(),
        std::time::Instant::now(),
    );
}

#[test]
fn a_door_uses_two_completed_scene_clicks_and_ignores_drags_and_ui_clicks() {
    let (mut app, commands, ..) = target_app();
    let center = Vec2::new(400.0, 300.0);
    scene_camera(&mut app);
    door_scene(&mut app);
    app.update();

    let frame = |app: &mut App, cursor, pressed| {
        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .set_cursor_position(Some(cursor));
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        if pressed {
            mouse.press(MouseButton::Left);
        } else {
            mouse.release(MouseButton::Left);
        }
        app.update();
    };
    let click = |app: &mut App| {
        frame(app, center, true);
        frame(app, center, false);
    };
    click(&mut app);
    assert!(commands.try_recv().is_err());

    // The second press drags away and comes back. Neither its release nor
    // the following single click can complete the initial pair.
    frame(&mut app, center, true);
    frame(&mut app, center + Vec2::X * 12.0, true);
    frame(&mut app, center, false);
    click(&mut app);
    assert!(commands.try_recv().is_err());

    app.world_mut()
        .resource_mut::<super::super::chat::ChatState>()
        .hovered = true;
    click(&mut app);
    assert!(commands.try_recv().is_err());
    app.world_mut()
        .resource_mut::<super::super::chat::ChatState>()
        .hovered = false;

    click(&mut app);
    frame(&mut app, center, true);
    assert!(commands.try_recv().is_err());
    frame(&mut app, center, false);
    // The click names where the pointer's ray met the door as drawn, in
    // the server's frame: the middle of the screen falls on its origin.
    let ClientCommand::Door(Stamped {
        stamp: Stamp { session_id: 1, .. },
        command:
            DoorCommand::Click {
                door_id: 0,
                point: Some(point),
                ..
            },
    }) = commands.try_recv().unwrap()
    else {
        panic!("a door click with its point");
    };
    assert!(point.x.hypot(point.y).hypot(point.z) < 1e-3, "{point:?}");
    click(&mut app);
    assert!(commands.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .doors()
            .entries()[&0]
            .action,
        None
    );

    let wall = eq_client_core::movement::CollisionWorld::new([[
        [-2.0, -2.0, 5.0],
        [2.0, -2.0, 5.0],
        [0.0, 2.0, 5.0],
    ]])
    .unwrap();
    app.insert_resource(super::super::Collision(Some(wall)));
    click(&mut app);
    click(&mut app);
    assert!(commands.try_recv().is_err());
}

/// One scene frame with a script's request standing in for the
/// pointer (checklist 6.587).
fn scripted_frame(app: &mut App, thing: Thing, at: Option<Vec2>, pressed: bool) {
    app.world_mut().resource_mut::<ScenePointer>().request = Some(SceneRequest { thing, at });
    let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    mouse.clear();
    if pressed {
        mouse.reset(MouseButton::Left);
        mouse.press(MouseButton::Left);
    } else {
        mouse.release(MouseButton::Left);
    }
    app.update();
}

fn drop_scene(
    mode: eq_client_core::options::NoSafeDrop,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    use crate::online::testing as session;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot::CURSOR;
    item.bag_slots = 0;
    item.stack_count = None;
    item.rules.item_type = 0;
    item.rules.titanium_item_class = Some(0);
    item.rules.ground_drop_serial = std::num::NonZeroU32::new(17);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        session::empty_carried_coins(&mut online);
        session::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
    }
    app.init_resource::<crate::windows::Shown>()
        .init_resource::<crate::clicks::LeftButton>()
        .insert_resource(crate::options::OptionsState::new(
            &eq_client_core::options::Options {
                no_safe_drop: mode,
                ..Default::default()
            },
        ))
        .add_systems(Update, crate::inventory::ground_drop::input.after(input));
    (app, commands)
}

#[test]
fn world_release_with_inventory_closed_uses_default_fast_and_never_modes() {
    use eq_client_core::options::NoSafeDrop;
    for mode in [NoSafeDrop::Ask, NoSafeDrop::Fast, NoSafeDrop::Never] {
        let (mut app, commands) = drop_scene(mode);
        let point = Some(Vec2::new(400.0, 300.0));
        scripted_frame(&mut app, Thing::World(400, 300), point, true);
        assert!(commands.try_recv().is_err());
        scripted_frame(&mut app, Thing::World(400, 300), point, false);
        assert!(
            !app.world()
                .resource::<crate::windows::Shown>()
                .is_open(crate::windows::WindowId::Inventory)
        );
        if mode == NoSafeDrop::Ask {
            assert!(
                app.world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_some()
            );
            assert!(commands.try_recv().is_err());
            app.world_mut()
                .resource_mut::<crate::confirm::Asked>()
                .give(true);
            app.update();
        }
        if mode == NoSafeDrop::Never {
            assert!(commands.try_recv().is_err());
            continue;
        }
        assert!(matches!(
            commands.try_recv(),
            Ok(ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Drop(_),
                ..
            }))
        ));
        assert!(
            app.world()
                .resource::<crate::inventory::InventoryState>()
                .cursor_drop_hidden(app.world().resource::<OnlineState>().world())
        );
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .inventory()
                .items()
                .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR)
        );
        scripted_frame(&mut app, Thing::World(400, 300), point, false);
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn a_world_click_on_an_unsettled_or_queued_cursor_says_why_it_drops_nothing() {
    use crate::online::testing as session;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let point = Some(Vec2::new(400.0, 300.0));
    for (destroyed, said) in [
        (
            true,
            "Wait for current received inventory before dropping an item",
        ),
        (false, "Another item waits behind the cursor item"),
    ] {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        app.add_systems(
            Update,
            crate::inventory::say_refusals.after(crate::inventory::ground_drop::input),
        );
        let update = |app: &mut App, update| {
            session::inventory(&mut app.world_mut().resource_mut::<OnlineState>(), update);
        };
        let click = |app: &mut App| {
            scripted_frame(app, Thing::World(400, 300), point, true);
            scripted_frame(app, Thing::World(400, 300), point, false);
            app.update();
        };
        let mut next = app
            .world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()[&InventorySlot::CURSOR]
            .clone();
        next.rules.ground_drop_serial = std::num::NonZeroU32::new(18);
        if destroyed {
            update(&mut app, InventoryUpdate::DestroyCursor);
        }
        update(&mut app, InventoryUpdate::Cursor(vec![next]));
        click(&mut app);
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
        assert_eq!(
            app.world().resource::<crate::chat::ChatState>().newest(),
            said
        );
        // Once the destroy settles the same click asks as usual.
        if destroyed {
            update(&mut app, InventoryUpdate::Settled);
            click(&mut app);
            assert!(
                app.world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_some()
            );
        }
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn a_spawn_takes_no_click_from_an_unsettled_cursor() {
    use crate::online::testing as session;
    use eq_client_core::inventory::InventoryUpdate;
    let point = Some(Vec2::new(400.0, 300.0));
    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    let item = app
        .world()
        .resource::<OnlineState>()
        .world()
        .inventory()
        .items()[&eq_client_core::inventory::InventorySlot::CURSOR]
        .clone();
    for update in [
        InventoryUpdate::DestroyCursor,
        InventoryUpdate::Cursor(vec![item]),
    ] {
        session::inventory(&mut app.world_mut().resource_mut::<OnlineState>(), update);
    }
    body_at_origin(&mut app, 42, SpawnKind::Npc);
    scripted_frame(&mut app, Thing::World(400, 300), point, true);
    scripted_frame(&mut app, Thing::World(400, 300), point, false);
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_pointer_resting_on_the_world_poses_no_model_until_a_click_ends() {
    use crate::online::testing as session;
    use eq_client_core::inventory::InventoryUpdate;
    for held in [false, true] {
        let (mut app, _commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        if !held {
            session::inventory(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                InventoryUpdate::Snapshot(Vec::new()),
            );
        }
        app.init_resource::<picking::Counted>();
        body_at_origin(&mut app, 42, SpawnKind::Npc);
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(bevy::math::DVec2::new(400.0, 300.0)));
        let posed = |app: &App| {
            app.world()
                .resource::<picking::Counted>()
                .0
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(posed(&app), 0, "resting, item on the cursor: {held}");
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        let pressed = posed(&app);
        app.update();
        assert_eq!(
            posed(&app),
            pressed,
            "held down, item on the cursor: {held}"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        app.update();
        assert!(posed(&app) > 0, "clicked, item on the cursor: {held}");
    }
}

#[test]
fn a_native_world_press_asks_only_after_release() {
    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(400.0, 300.0)));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_none()
    );
    {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        mouse.release(MouseButton::Left);
    }
    app.update();
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_some()
    );
    assert!(commands.try_recv().is_err());
}

fn native_drop_edges(app: &mut App, edges: &[bool]) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(400.0, 300.0)));
    for down in edges {
        app.world_mut()
            .write_message(bevy::input::mouse::MouseButtonInput {
                button: MouseButton::Left,
                state: if *down {
                    bevy::input::ButtonState::Pressed
                } else {
                    bevy::input::ButtonState::Released
                },
                window,
            });
    }
    app.update();
}

#[test]
fn native_drop_down_up_and_up_down_in_one_frame_use_their_own_press() {
    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    app.add_plugins(bevy::input::InputPlugin);
    native_drop_edges(&mut app, &[true, false]);
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_some()
    );
    assert!(commands.try_recv().is_err());

    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    app.add_plugins(bevy::input::InputPlugin);
    native_drop_edges(&mut app, &[true]);
    native_drop_edges(&mut app, &[false, true]);
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_some()
    );
    assert!(commands.try_recv().is_err());
    native_drop_edges(&mut app, &[false]);
    assert!(
        commands.try_recv().is_err(),
        "the second press cannot answer or submit the first question"
    );
}

#[test]
fn spawn_release_precedes_droppability_but_not_changed_cursor_identity() {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    let point = Some(Vec2::new(400.0, 300.0));
    for replacement in 0..3 {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        let mut item = app
            .world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()[&InventorySlot::CURSOR]
            .clone();
        item.rules.ground_drop_serial = None;
        let original = item.clone();
        testing::inventory(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            InventoryUpdate::Snapshot(vec![item.clone()]),
        );
        scripted_frame(&mut app, Thing::World(400, 300), point, true);
        assert!(commands.try_recv().is_err());
        if replacement != 0 {
            item.details.id += 1;
            testing::inventory(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                InventoryUpdate::Set(vec![item]),
            );
            if replacement == 2 {
                testing::inventory(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    InventoryUpdate::Set(vec![original]),
                );
            }
        }
        body_at_origin(&mut app, 42, SpawnKind::Npc);
        scripted_frame(&mut app, Thing::World(400, 300), point, false);
        let sent: Vec<_> = commands.try_iter().collect();
        assert_eq!(
            sent.iter()
                .filter(|command| matches!(
                    command,
                    ClientCommand::Trade(Stamped {
                        command: TradeCommand::Offer { .. },
                        ..
                    })
                ))
                .count(),
            usize::from(replacement == 0)
        );
        assert!(sent.iter().all(|command| !matches!(
            command,
            ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Drop(_),
                ..
            })
        )));
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
    }
}

#[test]
fn p99_inventory_offer_asks_before_a_world_drop_and_no_keeps_the_item() {
    use crate::online::testing;
    use eq_client_core::{
        Capability,
        inventory::{InventorySlot, InventoryUpdate},
    };

    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    let mut settings = crate::ViewerSettings::default();
    settings.0.installed_client = InstalledClient::Titanium;
    app.insert_resource(settings);
    // The SDK tests the P99 offer. Exercise just the relevant capabilities
    // here, without the local test session's full set of permissions.
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    let player = online.world().player().unwrap().clone();
    let item = online.world().inventory().items()[&InventorySlot::CURSOR].clone();
    testing::enter_with(
        &mut online,
        2,
        player,
        None,
        vec![
            Capability::Inventory,
            Capability::GroundItems,
            Capability::GroundDropping,
        ],
    );
    testing::empty_carried_coins(&mut online);
    testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item.clone()]));
    for down in [true, false] {
        scripted_frame(
            &mut app,
            Thing::World(400, 300),
            Some(Vec2::new(400.0, 300.0)),
            down,
        );
        assert_eq!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_some(),
            !down
        );
        assert!(commands.try_recv().is_err());
    }
    app.world_mut()
        .resource_mut::<crate::confirm::Asked>()
        .give(false);
    app.update();
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_none()
    );
    assert!(commands.try_recv().is_err());
    let online = app.world().resource::<OnlineState>();
    assert_eq!(
        online
            .world()
            .inventory()
            .items()
            .get(&InventorySlot::CURSOR),
        Some(&item)
    );
}

#[test]
fn unoffered_providers_keep_cursor_door_input_and_never_start_a_drop() {
    use crate::online::testing;
    use eq_client_core::{
        Capability,
        inventory::{InventorySlot, InventoryUpdate},
    };
    for (label, client) in [
        ("Titanium without the offer", InstalledClient::Titanium),
        ("remote EQEmu", InstalledClient::Titanium),
        ("TAKP", InstalledClient::EqMac),
        ("Quarm", InstalledClient::EqMac),
    ] {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        let mut settings = crate::ViewerSettings::default();
        settings.0.installed_client = client;
        app.insert_resource(settings);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            let player = online.world().player().unwrap().clone();
            let item = online.world().inventory().items()[&InventorySlot::CURSOR].clone();
            testing::enter_with(
                &mut online,
                1,
                player,
                None,
                Capability::ALL
                    .iter()
                    .copied()
                    .filter(|capability| *capability != Capability::GroundDropping)
                    .collect(),
            );
            testing::empty_carried_coins(&mut online);
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![item]));
        }
        door_scene(&mut app);
        for down in [true, false, true, false] {
            scripted_frame(
                &mut app,
                Thing::World(400, 300),
                Some(Vec2::new(400.0, 300.0)),
                down,
            );
        }
        let sent: Vec<_> = commands.try_iter().collect();
        assert!(
            sent.iter().any(|command| matches!(
                command,
                ClientCommand::Door(Stamped {
                    command: DoorCommand::Click { .. },
                    ..
                })
            )),
            "{label}: legacy door gesture lost"
        );
        assert!(
            sent.iter().all(|command| !matches!(
                command,
                ClientCommand::Inventory(Stamped {
                    command: InventoryCommand::Drop(_),
                    ..
                })
            )),
            "{label}"
        );
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
    }
}

#[test]
fn excluded_common_types_keep_plain_world_door_dispatch_without_dropping() {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    for kind in [0x0c, 0x21, 0x27] {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        let mut item = app
            .world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()[&InventorySlot::CURSOR]
            .clone();
        item.rules.item_type = kind;
        testing::inventory(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            InventoryUpdate::Snapshot(vec![item]),
        );
        door_scene(&mut app);
        for down in [true, false, true, false] {
            scripted_frame(
                &mut app,
                Thing::World(400, 300),
                Some(Vec2::new(400.0, 300.0)),
                down,
            );
        }
        let sent: Vec<_> = commands.try_iter().collect();
        assert_eq!(
            sent.iter()
                .filter(|command| matches!(
                    command,
                    ClientCommand::Door(Stamped {
                        command: DoorCommand::Click { .. },
                        ..
                    })
                ))
                .count(),
            1
        );
        assert!(sent.iter().all(|command| !matches!(
            command,
            ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Drop(_),
                ..
            })
        )));
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
    }
}

#[test]
fn excluded_cursor_door_after_received_snapshot_control() {
    excluded_cursor_door_history(false, false);
}

#[test]
fn excluded_cursor_door_after_destroy_then_new_received_cursor_reproducer() {
    excluded_cursor_door_history(true, false);
}

#[test]
fn excluded_cursor_door_after_destroy_then_new_snapshot_control() {
    excluded_cursor_door_history(true, true);
}

/// Offline regression through target/door systems: ordinary destruction,
/// local settlement, then a different received cursor instance.
fn excluded_cursor_door_history(destroy_first: bool, snapshot_after_arrival: bool) {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};

    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Fast);
    let mut next = app
        .world()
        .resource::<OnlineState>()
        .world()
        .inventory()
        .items()[&InventorySlot::CURSOR]
        .clone();
    next.details.id = 6380;
    next.rules.item_type = 0x21;
    next.rules.ground_drop_serial = std::num::NonZeroU32::new(18);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        if destroy_first {
            let selected = online.world().prepare_cursor_destruction().unwrap();
            online.world().check_cursor_destruction(&selected).unwrap();
            testing::inventory(&mut online, InventoryUpdate::DestroyCursor);
            assert!(
                online
                    .world()
                    .inventory()
                    .items()
                    .get(&InventorySlot::CURSOR)
                    .is_none()
            );
            // EQEmu's ordinary refusal window elapsed during the live
            // gap before the next summon. This is a local settlement,
            // not a received empty-cursor acknowledgment.
            testing::inventory(&mut online, InventoryUpdate::Settled);
            testing::inventory(&mut online, InventoryUpdate::Cursor(vec![next.clone()]));
        } else {
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![next.clone()]));
        }
        if snapshot_after_arrival {
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![next.clone()]));
        }
        let inventory = online.world().inventory();
        assert!(inventory.received() && !inventory.stale() && !inventory.predicted());
        assert_eq!(inventory.items()[&InventorySlot::CURSOR], next);
        assert!(inventory.queued().next().is_none());
        // A drop would go, so the door click doesn't rest on a refusal.
        online.world().prepare_cursor_drop().unwrap();
    }
    door_scene(&mut app);
    for down in [true, false, true, false] {
        scripted_frame(
            &mut app,
            Thing::Door(0),
            Some(Vec2::new(400.0, 300.0)),
            down,
        );
    }
    let sent: Vec<_> = commands.try_iter().collect();
    assert!(sent.iter().all(|command| !matches!(
        command,
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        })
    )));
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_none()
    );
    assert_eq!(
        sent.iter()
            .filter(|command| matches!(
                command,
                ClientCommand::Door(Stamped {
                    command: DoorCommand::Click { .. },
                    ..
                })
            ))
            .count(),
        1,
        "excluded cursor must keep the ordinary door gesture; destroy={destroy_first}, snapshot={snapshot_after_arrival}"
    );
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()[&InventorySlot::CURSOR],
        next
    );
}

#[test]
fn a_key_clicks_the_door_whether_it_can_be_dropped_and_other_items_do_not() {
    use crate::online::testing;
    use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
    for no_drop_key in [false, true] {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Fast);
        let mut next = app
            .world()
            .resource::<OnlineState>()
            .world()
            .inventory()
            .items()[&InventorySlot::CURSOR]
            .clone();
        next.rules.item_type = if no_drop_key { 0x21 } else { 0 };
        next.rules.no_drop = no_drop_key;
        next.rules.ground_drop_serial = None;
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![next.clone()]));
            assert!(online.world().prepare_cursor_drop().is_err());
        }
        door_scene(&mut app);
        for down in [true, false, true, false] {
            scripted_frame(
                &mut app,
                Thing::World(400, 300),
                Some(Vec2::new(400.0, 300.0)),
                down,
            );
        }
        let sent: Vec<_> = commands.try_iter().collect();
        assert_eq!(sent.len(), usize::from(no_drop_key));
        assert!(sent.iter().all(|command| matches!(
            command,
            ClientCommand::Door(Stamped {
                command: DoorCommand::Click { .. },
                ..
            })
        )));
        assert!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::System)
                .is_empty()
        );
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .inventory()
                .items()[&InventorySlot::CURSOR],
            next
        );
    }
}

#[test]
fn a_named_script_door_cannot_authorize_a_world_drop() {
    use eq_client_core::options::NoSafeDrop;
    for mode in [NoSafeDrop::Ask, NoSafeDrop::Fast] {
        let (mut app, commands) = drop_scene(mode);
        door_scene(&mut app);
        for down in [true, false] {
            scripted_frame(
                &mut app,
                Thing::Door(0),
                Some(Vec2::new(400.0, 300.0)),
                down,
            );
        }
        assert!(app.world().resource::<ScenePointer>().refused.is_some());
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn ui_ownership_before_or_during_a_world_press_cancels_the_drop() {
    use bevy::ui::ComputedStackIndex;
    for covers_press in [false, true] {
        let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
        let point = Vec2::new(400.0, 300.0);
        let panel = app
            .world_mut()
            .spawn((
                crate::windows::Frame::default(),
                ComputedNode {
                    size: if covers_press {
                        Vec2::splat(200.0)
                    } else {
                        Vec2::ZERO
                    },
                    ..default()
                },
                UiGlobalTransform::from_translation(point),
                ComputedStackIndex(1),
                InheritedVisibility::VISIBLE,
            ))
            .id();
        scripted_frame(&mut app, Thing::World(400, 300), Some(point), true);
        if covers_press {
            app.world_mut().despawn(panel);
        } else {
            app.world_mut().get_mut::<ComputedNode>(panel).unwrap().size = Vec2::splat(200.0);
        }
        scripted_frame(&mut app, Thing::World(400, 300), Some(point), false);
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn a_spawn_wins_before_the_cursor_and_a_door_cannot_duplicate_the_drop() {
    let point = Some(Vec2::new(400.0, 300.0));
    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    body_at_origin(&mut app, 42, SpawnKind::Npc);
    scripted_frame(&mut app, Thing::World(400, 300), point, true);
    assert!(
        commands.try_recv().is_err(),
        "spawn action belongs to release"
    );
    scripted_frame(&mut app, Thing::World(400, 300), point, false);
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_none()
    );
    assert!(commands.try_iter().all(|command| !matches!(
        command,
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_),
            ..
        })
    )));

    let (mut app, commands) = drop_scene(eq_client_core::options::NoSafeDrop::Ask);
    door_scene(&mut app);
    for down in [true, false, true, false] {
        scripted_frame(&mut app, Thing::World(400, 300), point, down);
    }
    assert!(
        app.world()
            .resource::<crate::confirm::Asked>()
            .question()
            .is_some()
    );
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_script_click_points_with_its_own_pointer_and_acts_only_on_what_it_names() {
    use crate::online::testing as session;

    const NPC: u16 = 42;
    let center = Vec2::new(400.0, 300.0);
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    app.add_systems(Update, aim.after(input));
    let mut meshes = Assets::<Mesh>::default();
    let body = app
        .world_mut()
        .spawn((
            Transform::default(),
            Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        ))
        .id();
    app.insert_resource(meshes);
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(NPC, body);
    session::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![session::pet(NPC, 99)],
    );
    // The real pointer rests over nothing, off in a corner.
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    windows
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::new(5.0, 5.0)));

    // Aiming: the scene's own pick names the spawn at its middle.
    scripted_frame(&mut app, Thing::Spawn(NPC), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    assert!(
        matches!(aimed, Some(Ok(at)) if at.distance(center) < 1.0),
        "{aimed:?}"
    );
    assert!(app.world().resource::<ScenePointer>().request.is_none());
    // A spawn the pick doesn't name there is refused, and nothing goes.
    scripted_frame(&mut app, Thing::Spawn(NPC + 1), None, false);
    assert_eq!(
        app.world_mut().resource_mut::<ScenePointer>().aim.take(),
        Some(Err(
            "that spawn is covered or off screen from here: it isn't drawn, or is behind \
                 the camera"
                .to_owned()
        ))
    );
    scripted_frame(&mut app, Thing::Spawn(NPC + 1), Some(center), true);
    assert_eq!(
        app.world_mut()
            .resource_mut::<ScenePointer>()
            .refused
            .take()
            .as_deref(),
        Some("that spawn is covered or off screen from here")
    );
    assert!(!app.world().resource::<ScenePointer>().acted);
    assert!(commands.try_recv().is_err());
    // Pressed where it shows, the click targets it as a person's does,
    // though the real pointer is elsewhere.
    scripted_frame(&mut app, Thing::Spawn(NPC), Some(center), true);
    assert!(app.world().resource::<ScenePointer>().acted);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(NPC),
                ..
            },
            ..
        })
    ));

    // Behind a wall the pick names nothing, so the aim refuses.
    let wall = eq_client_core::movement::CollisionWorld::new([[
        [-4.0, -4.0, 5.0],
        [4.0, -4.0, 5.0],
        [0.0, 4.0, 5.0],
    ]])
    .unwrap();
    app.insert_resource(super::super::Collision(Some(wall)));
    scripted_frame(&mut app, Thing::Spawn(NPC), None, false);
    assert!(matches!(
        app.world_mut().resource_mut::<ScenePointer>().aim.take(),
        Some(Err(_))
    ));
    // Behind the camera it has no point on the view.
    app.insert_resource(super::super::Collision(None));
    app.world_mut()
        .get_mut::<Transform>(body)
        .unwrap()
        .translation = Vec3::new(0.0, 0.0, 20.0);
    scripted_frame(&mut app, Thing::Spawn(NPC), None, false);
    assert!(matches!(
        app.world_mut().resource_mut::<ScenePointer>().aim.take(),
        Some(Err(_))
    ));
}

#[test]
fn a_script_door_click_is_two_real_clicks_on_one_point() {
    let center = Vec2::new(400.0, 300.0);
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    door_scene(&mut app);
    app.add_systems(Update, aim.after(input));
    app.update();
    scripted_frame(&mut app, Thing::Door(0), None, false);
    assert!(matches!(
        app.world_mut().resource_mut::<ScenePointer>().aim.take(),
        Some(Ok(_))
    ));
    // One completed click opens nothing; the second does, once.
    scripted_frame(&mut app, Thing::Door(0), Some(center), true);
    scripted_frame(&mut app, Thing::Door(0), Some(center), false);
    assert!(commands.try_recv().is_err());
    scripted_frame(&mut app, Thing::Door(0), Some(center), true);
    scripted_frame(&mut app, Thing::Door(0), Some(center), false);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Door(Stamped {
            command: DoorCommand::Click { door_id: 0, .. },
            ..
        })
    ));
    assert!(commands.try_recv().is_err());
    assert!(app.world().resource::<ScenePointer>().refused.is_none());
    // A door the pick doesn't name there is refused on the press.
    scripted_frame(&mut app, Thing::Door(1), Some(center), true);
    assert!(app.world().resource::<ScenePointer>().refused.is_some());
}

#[test]
fn a_script_clicks_a_door_drawn_as_bars_on_a_bar() {
    // Two bars with a gap between, as the Neriak cells' doors are
    // drawn: the middle of the door's mesh is in the gap, where a click
    // meets nothing of it.
    let bar = |left: f32| {
        [
            [left, -2.0, 0.0],
            [left + 0.5, -2.0, 0.0],
            [left + 0.5, 2.0, 0.0],
            [left, 2.0, 0.0],
        ]
    };
    let positions = [bar(-3.0), bar(2.5)].concat();
    let indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
    let center = Vec2::new(400.0, 300.0);
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    door_scene_of(&mut app, positions, indices);
    app.add_systems(Update, aim.after(input));
    app.update();
    scripted_frame(&mut app, Thing::Door(0), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    let Some(Ok(at)) = aimed else {
        panic!("a bar's point is clickable: {aimed:?}");
    };
    assert!(at.distance(center) > 10.0, "aimed at the gap: {at:?}");
    for pressed in [true, false, true, false] {
        scripted_frame(&mut app, Thing::Door(0), Some(at), pressed);
    }
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Door(Stamped {
            command: DoorCommand::Click { door_id: 0, .. },
            ..
        })
    ));
    assert!(app.world().resource::<ScenePointer>().refused.is_none());
}

/// A spawn's body at the scene's origin, which the test camera sees at
/// the middle of its view.
fn body_at_origin(app: &mut App, id: u16, kind: SpawnKind) {
    use crate::online::testing as session;
    let mut meshes = Assets::<Mesh>::default();
    let body = app
        .world_mut()
        .spawn((
            Transform::default(),
            Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        ))
        .id();
    app.insert_resource(meshes);
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(id, body);
    let mut spawn = session::pet(id, 99);
    spawn.kind = kind;
    spawn.pet_owner = None;
    session::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![spawn],
    );
}

/// One frame with the Use key freshly pressed and the real pointer off
/// in a corner, so only the view's centre can name anything.
fn press_use(app: &mut App) {
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    windows
        .single_mut(app.world_mut())
        .unwrap()
        .set_cursor_position(Some(Vec2::new(5.0, 5.0)));
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset(KeyCode::KeyU);
    keys.press(KeyCode::KeyU);
    app.update();
}

fn right_clicked(app: &App) -> Option<u16> {
    app.world()
        .resource::<super::super::trade::TradeState>()
        .right_clicked()
}

#[test]
fn the_use_key_targets_the_npc_at_the_views_centre_and_uses_it_as_a_right_click() {
    const NPC: u16 = 42;
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    body_at_origin(&mut app, NPC, SpawnKind::Npc);
    press_use(&mut app);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(NPC),
                ..
            },
            ..
        })
    ));
    assert!(commands.try_recv().is_err());
    assert_eq!(right_clicked(&app), Some(NPC));
}

#[test]
fn the_use_key_only_targets_a_player_or_corpse_at_the_views_centre() {
    // 0x462519 uses the spawn only when it is an NPC or no target
    // stands afterwards; these become the target.
    for (id, kind) in [
        (43, SpawnKind::Player),
        (44, SpawnKind::NpcCorpse),
        (45, SpawnKind::PlayerCorpse),
    ] {
        let (mut app, commands, ..) = target_app();
        scene_camera(&mut app);
        body_at_origin(&mut app, id, kind);
        press_use(&mut app);
        assert!(matches!(
            commands.try_recv().unwrap(),
            ClientCommand::Target(Stamped { command: TargetCommand::Select { spawn_id: Some(target), .. }, .. }) if target == id
        ));
        assert_eq!(right_clicked(&app), None, "{kind:?}");
    }
}

#[test]
fn the_use_key_never_reaches_an_item_on_the_ground_at_the_views_centre() {
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    app.world_mut()
        .spawn((super::super::ground::testing_item(7), Transform::default()));
    press_use(&mut app);
    // No pickup, and nothing else: only a door is reached (0x49812e).
    assert!(commands.try_recv().is_err());
    assert_eq!(right_clicked(&app), None);
}

#[test]
fn the_use_key_clicks_the_door_at_the_views_centre_at_its_hit_point() {
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    door_scene(&mut app);
    app.update();
    press_use(&mut app);
    // One press is one click, at the point the ray met the door, in the
    // server's frame: the middle of the view falls on its origin.
    let ClientCommand::Door(Stamped {
        stamp: Stamp { session_id: 1, .. },
        command:
            DoorCommand::Click {
                door_id: 0,
                point: Some(point),
                ..
            },
    }) = commands.try_recv().unwrap()
    else {
        panic!("a door click with its point");
    };
    assert!(point.x.hypot(point.y).hypot(point.z) < 1e-3, "{point:?}");
    assert!(commands.try_recv().is_err());
}

#[test]
fn the_use_key_with_nothing_at_the_views_centre_sends_and_says_nothing() {
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    let lines = app
        .world()
        .resource::<super::super::chat::ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .len();
    press_use(&mut app);
    assert!(commands.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<super::super::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .len(),
        lines
    );
    assert_eq!(
        app.world().resource::<Outbox>().take_refused(),
        Vec::<crate::outbox::Refusal>::new()
    );
}

#[test]
fn the_use_key_casts_through_the_3d_views_centre_not_the_windows() {
    const NPC: u16 = 42;
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    body_at_origin(&mut app, NPC, SpawnKind::Npc);
    // The view takes only the window's top left quarter, so the window's
    // middle is the view's bottom right corner, well off the body.
    let mut cameras = app.world_mut().query::<&mut Camera>();
    let mut camera = cameras.single_mut(app.world_mut()).unwrap();
    camera.viewport = Some(bevy::camera::Viewport {
        physical_position: UVec2::ZERO,
        physical_size: UVec2::new(400, 300),
        ..default()
    });
    press_use(&mut app);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Target(Stamped {
            command: TargetCommand::Select {
                spawn_id: Some(NPC),
                ..
            },
            ..
        })
    ));
    // A pick at the window's middle would have found nothing there.
    let mut state =
        bevy::ecs::system::SystemState::<(Scene, Res<OnlineState>)>::new(app.world_mut());
    let (scene, online) = state.get(app.world()).unwrap();
    assert_eq!(scene.centre(), Some(Vec2::new(200.0, 150.0)));
    let missed = scene.pick(&online, Vec2::new(400.0, 300.0), false).unwrap();
    assert_eq!(missed.choice, Choice::Nothing);
}

#[test]
fn use_picks_nearest_leaves_the_use_key_to_the_nearest_rule() {
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    door_scene(&mut app);
    let mut options = crate::options::OptionsState::default();
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::UsePicksNearest, true);
    app.insert_resource(options);
    app.update();
    press_use(&mut app);
    // The scene's pick sends nothing; the nearest rule's own system,
    // not in this app, answers the key.
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_door_clicked_out_of_reach_goes_to_the_session_to_judge() {
    let (mut app, commands, ..) = target_app();
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 100;
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::doors(
            &mut online,
            &eq_client_core::doors::decode(0x4c24, &bytes)
                .unwrap()
                .unwrap(),
            std::time::Instant::now(),
        );
        // Far past any reach: the session says 1462, so the click goes
        // to it rather than being dropped here without a word.
        crate::online::testing::place_axis(&mut online, |position| position.x = 100.0);
    }
    let online = app.world().resource::<OnlineState>();
    let outbox = app.world().resource::<Outbox>();
    let drawn = Vec3::new(0.5, 1.0, -0.25);
    super::super::doors::click(0, drawn, online, outbox, std::time::Instant::now());
    let ClientCommand::Door(Stamped {
        command:
            DoorCommand::Click {
                door_id: 0,
                point: Some(point),
                ..
            },
        ..
    }) = commands.try_recv().unwrap()
    else {
        panic!("a door click with its point");
    };
    assert_eq!(point, eq_client_core::world_position(drawn.to_array(), 0.0));
    // The Use key's use, and a script's of a lift, name no point.
    super::super::doors::open(0, online, outbox);
    assert!(matches!(
        commands.try_recv().unwrap(),
        ClientCommand::Door(Stamped {
            command: DoorCommand::Click { point: None, .. },
            ..
        })
    ));
}

#[test]
fn self_target_uses_profile_without_a_nearby_entity_and_survives_culling() {
    let (mut app, rx, label, bar) = target_app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::F1);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Target(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: TargetCommand::Select {
                request_id: 1,
                spawn_id: Some(7),
                expected_pet: None
            }
        })
    ));
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "You");
    assert_eq!(app.world().get::<Node>(bar).unwrap().width, percent(55));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        Some(7)
    );
    assert!(rx.try_recv().is_err());
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::HealthPercent {
            spawn_id: 7,
            percent: 31,
        }],
    );
    app.update();
    assert_eq!(app.world().get::<Node>(bar).unwrap().width, percent(31));
}

#[test]
fn unresolved_server_targets_and_clears_never_echo_or_borrow_health() {
    let (mut app, rx, label, bar) = target_app();
    // An unresolved server selection must stay explicit, with no
    // automatic clear packet from input and no borrowed entity HP.
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: eq_client_core::targets::TargetState {
                    revision: 2,
                    spawn_id: Some(99),
                    available: false,
                },
            },
        })],
    );
    app.update();
    assert_eq!(
        app.world().get::<Text>(label).unwrap().0,
        "Target unavailable"
    );
    assert_eq!(app.world().get::<Node>(bar).unwrap().width, percent(0));
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        Some(99)
    );
    assert!(rx.try_recv().is_err());
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::TargetAnswer(Admitted {
            session_id: 1,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: eq_client_core::targets::TargetState {
                    revision: 3,
                    spawn_id: None,
                    available: true,
                },
            },
        })],
    );
    app.update();
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "No target");
    assert!(rx.try_recv().is_err());
}

fn candidate(id: u16, hit: Option<f32>, posed: Option<(f32, f32)>) -> Candidate {
    Candidate {
        id,
        hit,
        posed: posed.map(|(distance, offset)| PosedHit { distance, offset }),
        shown: None,
    }
}

#[test]
fn a_drawn_triangle_beats_any_posed_box() {
    let rule = SpawnPick::TrianglesThenPosedBox;
    // The nearer triangle hit wins, whatever the boxes say.
    let spawns = [
        candidate(2, Some(30.0), Some((25.0, 40.0))),
        candidate(3, Some(20.0), Some((18.0, 9.0))),
        candidate(4, None, Some((5.0, 0.0))),
    ];
    assert_eq!(
        choose(rule, &spawns, None, None),
        Choice::Spawn(3, Found::Triangles)
    );
}

#[test]
fn with_no_triangle_hit_the_box_shown_nearest_the_cursor_wins() {
    let rule = SpawnPick::TrianglesThenPosedBox;
    // A big model's box swallowing a small one in front of it: the
    // small one's middle is nearer the cursor, though its box is farther.
    let spawns = [
        candidate(2, None, Some((10.0, 60.0))),
        candidate(3, None, Some((40.0, 4.0))),
        candidate(4, None, None),
    ];
    assert_eq!(
        choose(rule, &spawns, None, None),
        Choice::Spawn(3, Found::PosedBox)
    );
    // A tie on screen goes to the nearer.
    let tied = [
        candidate(2, None, Some((40.0, 4.0))),
        candidate(3, None, Some((10.0, 4.0))),
    ];
    assert_eq!(
        choose(rule, &tied, None, None),
        Choice::Spawn(3, Found::PosedBox)
    );
    // Nothing entered, nothing picked.
    assert_eq!(choose(rule, &spawns[2..], None, None), Choice::Nothing);
    assert_eq!(choose(rule, &[], None, None), Choice::Nothing);
}

#[test]
fn ground_items_rank_with_the_triangles_and_beat_a_box() {
    let rule = SpawnPick::TrianglesThenPosedBox;
    let hit = [candidate(2, Some(20.0), None)];
    assert_eq!(choose(rule, &hit, Some((7, 15.0)), None), Choice::Item(7));
    assert_eq!(
        choose(rule, &hit, Some((7, 25.0)), None),
        Choice::Spawn(2, Found::Triangles)
    );
    let boxed = [candidate(2, None, Some((5.0, 0.0)))];
    assert_eq!(choose(rule, &boxed, Some((7, 25.0)), None), Choice::Item(7));
}

#[test]
fn visible_door_competes_with_exact_hits_and_precedes_spawn_box_fallback() {
    let rule = SpawnPick::TrianglesThenPosedBox;
    let door = Door {
        entity: Entity::PLACEHOLDER,
        id: 7,
    };
    let exact = [candidate(1, Some(20.0), None)];
    let fallback = [candidate(1, None, Some((5.0, 0.0)))];
    assert_eq!(
        choose(rule, &exact, None, Some((door, 19.0))),
        Choice::Door(door)
    );
    assert_eq!(
        choose(rule, &exact, None, Some((door, 20.0))),
        Choice::Spawn(1, Found::Triangles)
    );
    assert_eq!(
        choose(rule, &fallback, None, Some((door, 19.0))),
        Choice::Door(door)
    );
    assert_eq!(
        choose(rule, &fallback, Some((8, 18.0)), Some((door, 19.0))),
        Choice::Item(8)
    );
}

#[test]
fn the_triangles_rule_ignores_boxes() {
    let spawns = [candidate(2, None, Some((5.0, 0.0)))];
    assert_eq!(
        choose(SpawnPick::Triangles, &spawns, None, None),
        Choice::Nothing
    );
    let hit = [candidate(2, Some(5.0), None)];
    assert_eq!(
        choose(SpawnPick::Triangles, &hit, None, None),
        Choice::Spawn(2, Found::Triangles)
    );
}

#[test]
fn both_generations_pick_by_triangles_then_the_posed_box_until_read() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        assert_eq!(client.spawn_pick(), SpawnPick::TrianglesThenPosedBox);
    }
}

#[test]
fn a_click_on_nothing_keeps_the_target_on_both_generations() {
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        assert_eq!(client.click_miss(), ClickMiss::KeepTarget);
    }
    // A click that enters no box and hits no triangle picks nothing.
    let away = [candidate(2, None, None)];
    assert_eq!(
        choose(SpawnPick::TrianglesThenPosedBox, &away, None, None),
        Choice::Nothing
    );
}

#[test]
fn a_shown_box_is_measured_in_screen_pixels() {
    let posed = PosedBox {
        frame: Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        min: Vec3::new(-1.0, 0.0, -1.0),
        max: Vec3::new(1.0, 4.0, 1.0),
    };
    // A flat projection dropping depth, ten pixels to a unit.
    let rect = shown_rect(&posed, |p| Some(Vec2::new(p.x, p.y) * 10.0)).unwrap();
    assert_eq!(rect, Rect::new(90.0, 0.0, 110.0, 40.0));
    assert!(outside(rect, Vec2::new(100.0, 20.0)).abs() < 1e-4);
    assert!((outside(rect, Vec2::new(113.0, 44.0)) - 5.0).abs() < 1e-4);
    // A corner off the view's front shows no box.
    assert!(shown_rect(&posed, |p| (p.z > 0.0).then_some(Vec2::ZERO)).is_none());
}

#[test]
fn viewport_bounds_and_inactive_world_gate_real_scene_picking() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, ..) = target_app();
    scene_camera(&mut app);
    let main = app
        .world_mut()
        .query_filtered::<Entity, With<crate::OrbitCamera>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Camera>(main).unwrap().viewport = Some(bevy::camera::Viewport {
        physical_position: UVec2::new(200, 100),
        physical_size: UVec2::new(400, 300),
        ..default()
    });
    let bounds = app
        .world_mut()
        .run_system_once(|scene: Scene| {
            (
                scene.in_view(Vec2::new(100.0, 200.0)),
                scene.in_view(Vec2::new(400.0, 250.0)),
            )
        })
        .unwrap();
    assert_eq!(bounds, (false, true));
    // An empty command state suppresses the camera and clears its GPU viewport;
    // that must not accidentally reopen the full target to a click.
    let mut camera = app.world_mut().get_mut::<Camera>(main).unwrap();
    camera.is_active = false;
    camera.viewport = None;
    assert!(
        app.world_mut()
            .run_system_once(|scene: Scene, online: Res<OnlineState>| {
                !scene.in_view(Vec2::new(400.0, 250.0))
                    && scene.pick(&online, Vec2::new(400.0, 250.0), true).is_none()
            })
            .unwrap()
    );
}

fn corpse_aim_scene(own_body: bool) -> (App, std::sync::mpsc::Receiver<ClientCommand>, Entity) {
    use crate::online::testing as session;
    let (mut app, commands, ..) = target_app();
    scene_camera(&mut app);
    app.add_systems(Update, aim.after(input));
    let mut meshes = Assets::<Mesh>::default();
    let corpse = app
        .world_mut()
        .spawn((
            Transform::IDENTITY,
            Mesh3d(meshes.add(Cuboid::new(4.0, 0.6, 2.0))),
        ))
        .id();
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(42, corpse);
    if own_body {
        let player = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 0.0, 2.0),
                Mesh3d(meshes.add(Cuboid::new(1.0, 3.0, 1.0))),
            ))
            .id();
        app.world_mut()
            .resource_mut::<NearbyEntities>()
            .rendered
            .insert(7, player);
    }
    app.insert_resource(meshes);
    let mut spawn = session::pet(42, 99);
    spawn.kind = SpawnKind::NpcCorpse;
    spawn.pet_owner = None;
    session::spawns(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        vec![spawn],
    );
    (app, commands, corpse)
}

fn corpse_cover(app: &mut App, size: Vec2) -> Entity {
    app.world_mut()
        .spawn((
            crate::windows::Frame::default(),
            ComputedNode { size, ..default() },
            UiGlobalTransform::from_translation(Vec2::new(400.0, 300.0)),
            bevy::ui::ComputedStackIndex(1),
            InheritedVisibility::VISIBLE,
        ))
        .id()
}

fn assert_visible_corpse_triangle(app: &mut App, at: Vec2) {
    let mut state = bevy::ecs::system::SystemState::<(
        Scene,
        Res<OnlineState>,
        crate::windows::pointer::PointerUi,
    )>::new(app.world_mut());
    let (scene, online, ui) = state.get(app.world()).unwrap();
    assert!(scene.in_view(at));
    assert!(!ui.covers(at));
    assert_eq!(
        scene.pick(&online, at, false).unwrap().choice,
        Choice::Spawn(42, Found::Triangles)
    );
}

fn assert_corpse_right_press(app: &mut App, at: Vec2) {
    app.world_mut().resource_mut::<ScenePointer>().request = Some(SceneRequest {
        thing: Thing::Spawn(42),
        at: Some(at),
    });
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert!(app.world().resource::<ScenePointer>().acted);
    assert_eq!(
        app.world()
            .resource::<crate::trade::TradeState>()
            .right_clicked(),
        Some(42)
    );
}

#[test]
fn a_script_finds_a_visible_corpse_face_beside_the_player() {
    let (mut app, commands, _) = corpse_aim_scene(true);
    // A known point on the corpse's front face is independently picked,
    // while the unaltered camera's middle instead meets the player.
    assert_visible_corpse_triangle(&mut app, Vec2::new(280.0, 300.0));
    let mut state =
        bevy::ecs::system::SystemState::<(Scene, Res<OnlineState>)>::new(app.world_mut());
    let (scene, online) = state.get(app.world()).unwrap();
    assert!(matches!(
        scene
            .pick(&online, Vec2::new(400.0, 300.0), false)
            .unwrap()
            .choice,
        Choice::Spawn(7, _)
    ));
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    let Some(Ok(at)) = aimed else {
        panic!("visible corpse face: {aimed:?}")
    };
    assert_visible_corpse_triangle(&mut app, at);
    assert!(commands.try_recv().is_err());
    assert_corpse_right_press(&mut app, at);
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_script_finds_a_corpse_face_outside_a_partial_window_cover() {
    let (mut app, commands, _) = corpse_aim_scene(false);
    corpse_cover(&mut app, Vec2::new(90.0, 500.0));
    assert_visible_corpse_triangle(&mut app, Vec2::new(280.0, 300.0));
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    let Some(Ok(at)) = aimed else {
        panic!("uncovered corpse face: {aimed:?}")
    };
    assert_visible_corpse_triangle(&mut app, at);
    assert_corpse_right_press(&mut app, at);
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_script_corpse_aim_refuses_full_window_cover_and_rechecks_the_press() {
    let (mut app, commands, _) = corpse_aim_scene(false);
    let cover = corpse_cover(&mut app, Vec2::splat(2000.0));
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    assert!(matches!(
        app.world_mut().resource_mut::<ScenePointer>().aim.take(),
        Some(Err(_))
    ));
    assert!(commands.try_recv().is_err());
    app.world_mut()
        .get_mut::<InheritedVisibility>(cover)
        .unwrap()
        .clone_from(&InheritedVisibility::HIDDEN);
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let at = app
        .world_mut()
        .resource_mut::<ScenePointer>()
        .aim
        .take()
        .unwrap()
        .unwrap();
    app.world_mut()
        .get_mut::<InheritedVisibility>(cover)
        .unwrap()
        .clone_from(&InheritedVisibility::VISIBLE);
    app.world_mut().resource_mut::<ScenePointer>().request = Some(SceneRequest {
        thing: Thing::Spawn(42),
        at: Some(at),
    });
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    assert!(!app.world().resource::<ScenePointer>().acted);
    assert_eq!(
        app.world()
            .resource::<crate::trade::TradeState>()
            .right_clicked(),
        None
    );
    assert!(commands.try_recv().is_err());
}

#[test]
fn corpse_face_sampling_refuses_hidden_offscreen_solid_and_other_identity() {
    for condition in 0..5 {
        let (mut app, commands, corpse) = corpse_aim_scene(false);
        match condition {
            0 => {
                app.world_mut()
                    .entity_mut(corpse)
                    .insert(Visibility::Hidden);
            }
            1 => {
                app.world_mut()
                    .get_mut::<Transform>(corpse)
                    .unwrap()
                    .translation
                    .z = 20.0;
            }
            2 => {
                app.world_mut()
                    .get_mut::<Transform>(corpse)
                    .unwrap()
                    .translation
                    .x = 100.0;
            }
            3 => {
                let wall = eq_client_core::movement::CollisionWorld::new([
                    [[-10.0, -10.0, 5.0], [10.0, -10.0, 5.0], [10.0, 10.0, 5.0]],
                    [[-10.0, -10.0, 5.0], [10.0, 10.0, 5.0], [-10.0, 10.0, 5.0]],
                ])
                .unwrap();
                app.insert_resource(crate::Collision(Some(wall)));
            }
            4 => {
                let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
                let handle = meshes.add(Cuboid::new(8.0, 4.0, 1.0));
                let foreground = app
                    .world_mut()
                    .spawn((Transform::from_xyz(0.0, 0.0, 3.0), Mesh3d(handle)))
                    .id();
                app.world_mut()
                    .resource_mut::<NearbyEntities>()
                    .rendered
                    .insert(7, foreground);
            }
            _ => unreachable!(),
        }
        scripted_frame(&mut app, Thing::Spawn(42), None, false);
        let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
        assert!(
            matches!(aimed, Some(Err(_))),
            "condition {condition}: {aimed:?}"
        );
        assert!(commands.try_recv().is_err());
        assert_eq!(right_clicked(&app), None);
    }
}

#[test]
fn corpse_face_sampling_uses_the_actual_viewport_without_moving_the_camera() {
    let (mut app, commands, corpse) = corpse_aim_scene(false);
    // At depth 10 the right edge is 10 * tan(pi/8) * 4/3, about 5.523.
    // The midpoint at 6.5 is outside, while the real front-left face at
    // x=4.5 and depth 9 still shows. The camera stays unchanged.
    app.world_mut()
        .get_mut::<Transform>(corpse)
        .unwrap()
        .translation
        .x = 6.5;
    let mut cameras = app
        .world_mut()
        .query_filtered::<&GlobalTransform, With<crate::OrbitCamera>>();
    let before = *cameras.single(app.world()).unwrap();
    let mut state = bevy::ecs::system::SystemState::<Scene>::new(app.world_mut());
    let scene = state.get(app.world()).unwrap();
    let midpoint = scene.aim(Thing::Spawn(42));
    assert_eq!(midpoint.len(), 1);
    assert!(
        !scene.in_view(midpoint[0]),
        "midpoint {midpoint:?} must be outside this camera viewport"
    );
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    let Some(Ok(at)) = aimed else {
        panic!("partly visible corpse: {aimed:?}")
    };
    assert_visible_corpse_triangle(&mut app, at);
    assert_eq!(*cameras.single(app.world()).unwrap(), before);
    assert!(commands.try_recv().is_err());
}

#[test]
fn corpse_face_click_rechecks_changed_identity_and_existing_input_ownership() {
    for covered in [false, true] {
        let (mut app, commands, corpse) = corpse_aim_scene(false);
        scripted_frame(&mut app, Thing::Spawn(42), None, false);
        let at = app
            .world_mut()
            .resource_mut::<ScenePointer>()
            .aim
            .take()
            .unwrap()
            .unwrap();
        if covered {
            corpse_cover(&mut app, Vec2::splat(2000.0));
        } else {
            // The desired corpse leaves between aim and press; another
            // identity occupies the same real geometry. It must not act.
            let mut nearby = app.world_mut().resource_mut::<NearbyEntities>();
            nearby.rendered.remove(&42);
            nearby.rendered.insert(7, corpse);
        }
        app.world_mut().resource_mut::<ScenePointer>().request = Some(SceneRequest {
            thing: Thing::Spawn(42),
            at: Some(at),
        });
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(!app.world().resource::<ScenePointer>().acted);
        assert_eq!(right_clicked(&app), None);
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn corpse_face_sampling_requires_triangles_even_when_the_posed_box_is_visible() {
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{Indices, PrimitiveTopology},
    };
    let (mut app, commands, corpse) = corpse_aim_scene(false);
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD,
    );
    // Only the rear triangle is drawn. Unindexed positions extend the
    // ordinary pick's posed box ahead of a solid wall, not its triangles.
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-2.0, -0.3, 0.0],
            [2.0, -0.3, 0.0],
            [0.0, 0.3, 0.0],
            [-2.0, -0.3, 8.0],
            [2.0, 0.3, 8.0],
        ],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2]));
    let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    app.world_mut().entity_mut(corpse).insert(Mesh3d(handle));
    corpse_cover(&mut app, Vec2::new(90.0, 500.0));
    let wall = eq_client_core::movement::CollisionWorld::new([
        [[-10.0, -10.0, 5.0], [10.0, -10.0, 5.0], [10.0, 10.0, 5.0]],
        [[-10.0, -10.0, 5.0], [10.0, 10.0, 5.0], [-10.0, 10.0, 5.0]],
    ])
    .unwrap();
    app.insert_resource(crate::Collision(Some(wall)));
    let mut state =
        bevy::ecs::system::SystemState::<(Scene, Res<OnlineState>)>::new(app.world_mut());
    let (scene, online) = state.get(app.world()).unwrap();
    assert_eq!(
        scene
            .pick(&online, Vec2::new(280.0, 300.0), false)
            .unwrap()
            .choice,
        Choice::Spawn(42, Found::PosedBox)
    );
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    assert!(matches!(aimed, Some(Err(_))), "{aimed:?}");
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_small_corpse_aim_uses_free_faces_within_one_old_viewport_cell() {
    let (mut app, commands, corpse) = corpse_aim_scene(false);
    *app.world_mut().get_mut::<Transform>(corpse).unwrap() =
        Transform::from_xyz(-0.7, 0.7, 0.0).with_scale(Vec3::splat(0.15));
    let mut state = bevy::ecs::system::SystemState::<Scene>::new(app.world_mut());
    let (middle, extent) = state.get(app.world()).unwrap().spawn_aim(42);
    let extent = extent.unwrap();
    let cell = Rect::new(300.0, 200.0, 400.0, 300.0);
    assert!(cell.contains(extent.min) && cell.contains(extent.max));
    let panel = corpse_cover(&mut app, Vec2::new(12.0, 30.0));
    *app.world_mut().get_mut::<UiGlobalTransform>(panel).unwrap() =
        UiGlobalTransform::from_translation(middle[0]);
    scripted_frame(&mut app, Thing::Spawn(42), None, false);
    let aimed = app.world_mut().resource_mut::<ScenePointer>().aim.take();
    let Some(Ok(at)) = aimed else {
        panic!("small partially covered corpse: {aimed:?}")
    };
    assert_visible_corpse_triangle(&mut app, at);
    assert_corpse_right_press(&mut app, at);
    assert!(commands.try_recv().is_err());
}

// Common-window Escape witnesses use the real router and window owners.
fn common_escape_app(
    open: Option<crate::windows::WindowId>,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    use crate::windows::{Shown, WindowId};
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    crate::online::testing::spawn_entry(&mut online, 2, crate::online::testing::pet(2, 0));
    crate::online::testing::inventory(
        &mut online,
        eq_client_core::inventory::InventoryUpdate::Snapshot(crate::preview::items()),
    );
    online.select_target(Some(2));
    let (sender, received) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .add_systems(Startup, |mut commands: Commands| {
            crate::inventory::spawn(&mut commands);
        })
        .add_systems(
            Update,
            (
                crate::escape_route::route,
                crate::windows::toggle,
                crate::inventory::input,
                input,
                crate::skinned::close,
                crate::inventory::update,
                crate::item_slots::frames,
            )
                .chain(),
        );
    // The bag factory needs an installation choice, not a real asset read.
    // This is its existing portable frame-lifecycle setup, without skin art.
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some("installation".into());
    {
        let mut shown = app.world_mut().resource_mut::<Shown>();
        for id in shown.ids().collect::<Vec<_>>() {
            shown.close(id);
        }
        if let Some(id) = open {
            shown.open(id);
        }
    }
    if open == Some(WindowId::Target) {
        app.add_systems(Startup, |mut commands: Commands| spawn(&mut commands));
    }
    let entity = app.world_mut().spawn(Transform::default()).id();
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(2, entity);
    app.update();
    assert_eq!(common_escape_target(&app), Some(2));
    if let Some(id) = open {
        assert!(common_escape_visible(&mut app, id), "initial {id:?}");
    }
    assert!(received.try_recv().is_err(), "setup must not send");
    (app, received)
}

fn common_escape_target(app: &App) -> Option<u16> {
    app.world()
        .resource::<OnlineState>()
        .world()
        .target()
        .selected
}

fn common_escape_visible(app: &mut App, id: crate::windows::WindowId) -> bool {
    let world = app.world_mut();
    let mut frames = world.query::<(&crate::windows::WindowId, &Node)>();
    frames
        .iter(world)
        .any(|(window, node)| *window == id && node.display != Display::None)
}

fn common_escape_key(app: &mut App, key: KeyCode, down: bool) {
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        if down {
            keys.press(key);
        } else {
            keys.release(key);
        }
    }
    app.update();
}

fn common_escape_cleared(received: &std::sync::mpsc::Receiver<ClientCommand>) {
    assert!(matches!(
        received.try_recv(),
        Ok(ClientCommand::Target(Stamped {
            stamp: Stamp { session_id: 1, .. },
            command: TargetCommand::Select { spawn_id: None, .. },
        }))
    ));
    assert!(
        received.try_recv().is_err(),
        "only one target clear may be sent"
    );
}

#[test]
fn common_escape_closes_inventory_and_clears_the_target_on_the_same_press() {
    use crate::windows::{Shown, WindowId};
    let (mut app, received) = common_escape_app(Some(WindowId::Inventory));
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Inventory));
    assert!(!common_escape_visible(&mut app, WindowId::Inventory));
    assert_eq!(
        common_escape_target(&app),
        None,
        "ordinary close must not consume target clear"
    );
    common_escape_cleared(&received);
}

#[test]
fn common_escape_closes_a_bag_and_clears_the_target_on_the_same_press() {
    use crate::windows::{Shown, WindowId};
    let (mut app, received) = common_escape_app(Some(WindowId::Bag(22)));
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Bag(22)));
    assert!(!common_escape_visible(&mut app, WindowId::Bag(22)));
    assert_eq!(
        common_escape_target(&app),
        None,
        "ordinary bag close must not consume target clear"
    );
    common_escape_cleared(&received);
}

#[test]
fn common_escape_without_a_window_clears_the_target_once() {
    let (mut app, received) = common_escape_app(None);
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert_eq!(common_escape_target(&app), None);
    common_escape_cleared(&received);
}

#[test]
fn common_escape_keeps_the_real_target_hud_while_clearing_its_target() {
    use crate::windows::WindowId;
    let (mut app, received) = common_escape_app(Some(WindowId::Target));
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert!(common_escape_visible(&mut app, WindowId::Target));
    assert_eq!(common_escape_target(&app), None);
    common_escape_cleared(&received);
}

#[test]
fn common_escape_rebound_close_alone_does_not_clear_the_target() {
    use crate::windows::WindowId;
    for id in [WindowId::Inventory, WindowId::Bag(22)] {
        let (mut app, received) = common_escape_app(Some(id));
        crate::keys::testing::bind(
            &mut app,
            Act::CloseTopWindow,
            crate::keys::Chord::key(KeyCode::KeyK),
        );
        common_escape_key(&mut app, KeyCode::KeyK, true);
        assert!(!common_escape_visible(&mut app, id), "{id:?}");
        assert_eq!(common_escape_target(&app), Some(2));
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn common_escape_rebound_clear_alone_does_not_close_the_window() {
    use crate::windows::WindowId;
    for id in [WindowId::Inventory, WindowId::Bag(22)] {
        let (mut app, received) = common_escape_app(Some(id));
        crate::keys::testing::bind(
            &mut app,
            Act::ClearTarget,
            crate::keys::Chord::key(KeyCode::KeyK),
        );
        common_escape_key(&mut app, KeyCode::KeyK, true);
        assert!(common_escape_visible(&mut app, id), "{id:?}");
        assert_eq!(common_escape_target(&app), None);
        common_escape_cleared(&received);
    }
}

#[test]
fn common_escape_held_and_release_do_not_clear_a_reselected_target() {
    let (mut app, received) = common_escape_app(None);
    common_escape_key(&mut app, KeyCode::Escape, true);
    common_escape_cleared(&received);
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    // Clear only edge flags: Escape remains held for this second update.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert_eq!(common_escape_target(&app), Some(2));
    assert!(received.try_recv().is_err());
    common_escape_key(&mut app, KeyCode::Escape, false);
    assert_eq!(common_escape_target(&app), Some(2));
    assert!(received.try_recv().is_err());
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert_eq!(common_escape_target(&app), None);
    common_escape_cleared(&received);
}

#[test]
fn common_escape_text_claim_preserves_window_and_target() {
    use crate::windows::WindowId;
    for id in [WindowId::Inventory, WindowId::Bag(22)] {
        for owner in 0..2 {
            let (mut app, received) = common_escape_app(Some(id));
            match owner {
                0 => {
                    app.world_mut()
                        .resource_mut::<crate::keys::Typing>()
                        .composing = true;
                }
                _ => app
                    .world_mut()
                    .resource_mut::<crate::keys::Typing>()
                    .take_escape(),
            }
            common_escape_key(&mut app, KeyCode::Escape, true);
            assert!(common_escape_visible(&mut app, id), "{id:?}, owner {owner}");
            assert_eq!(common_escape_target(&app), Some(2));
            assert!(received.try_recv().is_err());
        }
    }
}

#[test]
fn common_escape_confirmation_and_pending_answer_keep_the_target() {
    use crate::confirm::{Asked, Question};
    for answered in [false, true] {
        let (mut app, received) = common_escape_app(None);
        {
            let mut asked = app.world_mut().resource_mut::<Asked>();
            asked.put(Question::DeleteSpell {
                slot: 0,
                spell: 202,
            });
            if answered {
                asked.give(false);
            }
        }
        common_escape_key(&mut app, KeyCode::Escape, true);
        assert_eq!(common_escape_target(&app), Some(2));
        assert!(received.try_recv().is_err());
        let asked = app.world().resource::<Asked>();
        assert_eq!(asked.answered(), answered);
        assert_eq!(asked.question().is_some(), !answered);
    }
}

#[test]
fn common_escape_safe_lock_allows_close_but_never_target_clear() {
    use crate::windows::WindowId;
    for open in [None, Some(WindowId::Inventory), Some(WindowId::Bag(22))] {
        let (mut app, received) = common_escape_app(open);
        app.insert_resource(crate::safe_lock::SafeLocked(true));
        common_escape_key(&mut app, KeyCode::Escape, true);
        if let Some(id) = open {
            assert!(!common_escape_visible(&mut app, id), "{id:?}");
        }
        assert_eq!(common_escape_target(&app), Some(2));
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn common_escape_cancels_inventory_quantity_before_window_or_target() {
    use crate::windows::WindowId;
    let (mut app, received) = common_escape_app(Some(WindowId::Inventory));
    app.world_mut()
        .resource_mut::<crate::inventory::InventoryState>()
        .select_coins(
            eq_client_core::money::CoinPlace::Purse,
            eq_client_core::money::Coin::Gold,
            12,
        );
    assert!(
        app.world()
            .resource::<crate::inventory::InventoryState>()
            .splitting()
    );
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert!(
        !app.world()
            .resource::<crate::inventory::InventoryState>()
            .splitting()
    );
    assert!(common_escape_visible(&mut app, WindowId::Inventory));
    assert_eq!(common_escape_target(&app), Some(2));
    assert!(received.try_recv().is_err());
}

#[test]
fn common_escape_window_clear_does_not_leak_into_hold_release_or_text_claim() {
    use crate::windows::{Shown, WindowId};
    let (mut app, received) = common_escape_app(Some(WindowId::Inventory));
    common_escape_key(&mut app, KeyCode::Escape, true);
    common_escape_cleared(&received);
    assert!(app.world().resource::<crate::escape::TargetClear>().0);
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Inventory);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert!(!app.world().resource::<crate::escape::TargetClear>().0);
    assert!(common_escape_visible(&mut app, WindowId::Inventory));
    assert_eq!(common_escape_target(&app), Some(2));
    common_escape_key(&mut app, KeyCode::Escape, false);
    assert!(!app.world().resource::<crate::escape::TargetClear>().0);
    assert_eq!(common_escape_target(&app), Some(2));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .take_escape();
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert!(!app.world().resource::<crate::escape::TargetClear>().0);
    assert!(common_escape_visible(&mut app, WindowId::Inventory));
    assert_eq!(common_escape_target(&app), Some(2));
    assert!(received.try_recv().is_err());
}

#[test]
fn common_escape_menu_consumption_preserves_the_window_and_target() {
    use crate::windows::WindowId;
    let (mut app, received) = common_escape_app(Some(WindowId::Inventory));
    app.world_mut()
        .resource_mut::<crate::windows::menu::Menu>()
        .open = true;
    common_escape_key(&mut app, KeyCode::Escape, true);
    assert_eq!(
        *app.world().resource::<crate::escape::Escape>(),
        crate::escape::Escape::Close(WindowId::Selector)
    );
    assert!(!app.world().resource::<crate::escape::TargetClear>().0);
    assert!(common_escape_visible(&mut app, WindowId::Inventory));
    assert_eq!(common_escape_target(&app), Some(2));
    assert!(received.try_recv().is_err());
}

// A successful local /cast submission and controlled, source-matched worker
// events. These witnesses do not run the SDK worker or mutate Casting fields.
#[derive(Clone, Copy, Debug)]
enum SubmissionPhase {
    BeforeNotice,
    Pending,
    Released,
    Confirmed,
}

fn submission_app(
    enabled: bool,
    capacity: usize,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    submission_app_for_class(enabled, capacity, 2)
}

fn submission_app_for_class(
    enabled: bool,
    capacity: usize,
    class: u32,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    crate::online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    let mut player = crate::online::testing::player(7);
    player.class = Some(class);
    player.memorized_spells = [Some(14); 8];
    player.spell_refresh_ms = Some([0; 8]);
    crate::online::testing::admit(&mut online, 1, player);
    crate::online::testing::casting_options(&mut online, enabled);
    let (tx, rx) = std::sync::mpsc::sync_channel(capacity);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(
            Update,
            (crate::cast_loot::run, input, crate::trade::input).chain(),
        );
    crate::keys::testing::install(&mut app);
    crate::keys::testing::bind(&mut app, Act::Loot, crate::keys::Chord::key(KeyCode::KeyL));
    scene_camera(&mut app);
    body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
    (app, rx)
}

fn submit_gem_command(app: &mut App) {
    crate::chat::commands::testing::typed_in(app, "/cast 1").unwrap();
    app.update();
}

fn submitted_gem_stamp(app: &mut App, rx: &std::sync::mpsc::Receiver<ClientCommand>) -> Stamp {
    submitted_gem(app, rx).0
}

fn submitted_gem(app: &mut App, rx: &std::sync::mpsc::Receiver<ClientCommand>) -> (Stamp, u64) {
    submitted_gem_for(app, rx, 1)
}

fn submitted_gem_for(
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<ClientCommand>,
    admission: u64,
) -> (Stamp, u64) {
    submit_gem_command(app);
    let sent = rx
        .try_recv()
        .expect("the real cast owner must submit before the witness");
    let ClientCommand::Casting(Stamped {
        stamp,
        command:
            eq_client_core::CastCommand::Spell {
                gem: 0,
                spell_id: 14,
                target_id: 0,
                request_id,
            },
    }) = sent
    else {
        panic!("wrong submitted command: {sent:?}")
    };
    assert_eq!(stamp.session_id, admission);
    assert!(rx.try_recv().is_err());
    (stamp, request_id)
}

fn settle_gem(
    app: &mut App,
    session_id: u64,
    request_id: u64,
    outcome: eq_client_core::CastProducerOutcome,
) {
    receive_cast_answer(
        app,
        session_id,
        eq_client_core::CastAnswer::ProducerSettled {
            producer: eq_client_core::CastProducerKey::Gem { request_id },
            outcome,
        },
    );
}

fn receive_cast_answer(app: &mut App, session_id: u64, event: eq_client_core::CastAnswer) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::CastAnswer(Admitted {
            session_id,
            event,
        })],
    );
}

fn advance_cast_phase(app: &mut App, stamp: Stamp, phase: SubmissionPhase) {
    if matches!(phase, SubmissionPhase::BeforeNotice) {
        return;
    }
    receive_cast_answer(
        app,
        stamp.session_id,
        eq_client_core::CastAnswer::Pending {
            spell_id: Some(14),
            gem: Some(0),
        },
    );
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .pending,
        Some(14)
    );
    if matches!(phase, SubmissionPhase::Pending) {
        return;
    }
    receive_cast_answer(
        app,
        stamp.session_id,
        eq_client_core::CastAnswer::Pending {
            spell_id: None,
            gem: None,
        },
    );
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .pending
            .is_none()
    );
    if matches!(phase, SubmissionPhase::Confirmed) {
        crate::online::testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Began {
                caster_id: 7,
                spell_id: 14,
                duration_ms: 2000,
            },
        );
    }
}

fn press_loot_after_cast(
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<ClientCommand>,
) -> Vec<ClientCommand> {
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(42));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyL);
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyL);
        keys.clear();
    }
    rx.try_iter().collect()
}

fn expect_cast_loot_gate(
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<ClientCommand>,
    allowed: bool,
) {
    // Deliver the actual key before any expected hold assertion can panic.
    let held = app
        .world()
        .resource::<OnlineState>()
        .world()
        .casting()
        .holds_actions();
    let courtesy = app
        .world()
        .resource::<OnlineState>()
        .world()
        .casting()
        .holds_courtesy();
    let sent = press_loot_after_cast(app, rx);
    let current = app
        .world()
        .resource::<OnlineState>()
        .world()
        .session_id()
        .unwrap();
    if allowed {
        assert!(
            matches!(
                sent.as_slice(),
                [ClientCommand::Looting(Stamped {
                    command: eq_client_core::loot::LootCommand::Open { corpse_id: 42 },
                    stamp
                })] if stamp.session_id == current),
            "fresh Loot key must publish exactly one current-admission open: {sent:?}"
        );
    } else {
        assert!(
            sent.is_empty(),
            "unanswered cast leaked the real Loot key: held={held} courtesy={courtesy} sent={sent:?}"
        );
        assert!(
            held && courtesy,
            "unanswered cast must hold with either option"
        );
    }
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .loot()
            .is_some(),
        allowed
    );
    app.update();
    assert!(rx.try_recv().is_err(), "the consumed key must never replay");
}

fn expect_unanswered_cast(enabled: bool, phase: SubmissionPhase) {
    let (mut app, rx) = submission_app(enabled, 8);
    let stamp = submitted_gem_stamp(&mut app, &rx);
    advance_cast_phase(&mut app, stamp, phase);
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .cast
            .is_none()
    );
    expect_cast_loot_gate(&mut app, &rx, false);
}

#[test]
fn pending_cast_before_notice_blocks_loot_with_default_policy() {
    expect_unanswered_cast(false, SubmissionPhase::BeforeNotice);
}

#[test]
fn pending_cast_before_notice_blocks_loot_with_enabled_policy() {
    expect_unanswered_cast(true, SubmissionPhase::BeforeNotice);
}

#[test]
fn pending_cast_release_before_begin_blocks_loot_with_default_policy() {
    expect_unanswered_cast(false, SubmissionPhase::Released);
}

#[test]
fn pending_cast_release_before_begin_blocks_loot_with_enabled_policy() {
    expect_unanswered_cast(true, SubmissionPhase::Released);
}

#[test]
fn pending_cast_received_notice_and_confirmed_cast_keep_existing_loot_policy() {
    for enabled in [false, true] {
        for phase in [SubmissionPhase::Pending, SubmissionPhase::Confirmed] {
            let (mut app, rx) = submission_app(enabled, 8);
            let (stamp, request_id) = submitted_gem(&mut app, &rx);
            advance_cast_phase(&mut app, stamp, phase);
            if matches!(phase, SubmissionPhase::Confirmed) {
                settle_gem(
                    &mut app,
                    stamp.session_id,
                    request_id,
                    eq_client_core::CastProducerOutcome::StatePublished,
                );
            }
            expect_cast_loot_gate(
                &mut app,
                &rx,
                enabled && matches!(phase, SubmissionPhase::Confirmed),
            );
        }
    }
}

#[test]
fn pending_cast_refusal_before_notice_does_not_leave_a_hold() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let (stamp, request_id) = submitted_gem(&mut app, &rx);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            eq_client_core::CastAnswer::Rejected {
                spell_id: 14,
                reason: "controlled worker refusal".into(),
                string_id: None,
            },
        );
        settle_gem(
            &mut app,
            stamp.session_id,
            request_id,
            eq_client_core::CastProducerOutcome::Refused {
                reason: "controlled worker refusal".into(),
            },
        );
        assert!(
            !app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .holds_actions()
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

#[test]
fn pending_cast_worker_unconfirmed_notice_releases_without_a_begin() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let (stamp, request_id) = submitted_gem(&mut app, &rx);
        advance_cast_phase(&mut app, stamp, SubmissionPhase::Pending);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            eq_client_core::CastAnswer::RequestUnconfirmed { spell_id: 14 },
        );
        settle_gem(
            &mut app,
            stamp.session_id,
            request_id,
            eq_client_core::CastProducerOutcome::Unconfirmed,
        );
        assert!(
            !app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .holds_actions()
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

#[test]
fn pending_cast_rejected_send_does_not_create_a_hold() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 0);
        submit_gem_command(&mut app);
        assert!(rx.try_recv().is_err());
        let casting = app.world().resource::<OnlineState>().world().casting();
        assert!(!casting.holds_actions() && !casting.holds_courtesy());
        assert!(casting.pending.is_none() && casting.cast.is_none());
    }
}

#[test]
fn pending_cast_old_admission_notice_cannot_hold_the_new_player() {
    let (mut app, rx) = submission_app(false, 8);
    let stamp = submitted_gem_stamp(&mut app, &rx);
    advance_cast_phase(&mut app, stamp, SubmissionPhase::Pending);
    crate::online::testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        crate::online::testing::player(8),
    );
    body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
    receive_cast_answer(
        &mut app,
        stamp.session_id,
        eq_client_core::CastAnswer::Pending {
            spell_id: Some(14),
            gem: Some(0),
        },
    );
    assert!(
        !app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .holds_actions()
    );
    expect_cast_loot_gate(&mut app, &rx, true);
}

#[test]
fn pending_cast_stale_or_unrelated_refusals_cannot_clear_the_received_hold() {
    let (mut app, rx) = submission_app(true, 8);
    let stamp = submitted_gem_stamp(&mut app, &rx);
    advance_cast_phase(&mut app, stamp, SubmissionPhase::Pending);
    for (session_id, spell_id) in [(0, 14), (stamp.session_id, 99)] {
        receive_cast_answer(
            &mut app,
            session_id,
            eq_client_core::CastAnswer::Rejected {
                spell_id,
                reason: "unrelated worker refusal".into(),
                string_id: None,
            },
        );
    }
    receive_cast_answer(
        &mut app,
        stamp.session_id,
        eq_client_core::CastAnswer::RequestUnconfirmed { spell_id: 99 },
    );
    expect_cast_loot_gate(&mut app, &rx, false);
}

#[test]
fn pending_cast_release_followed_by_clear_does_not_stick() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let (stamp, request_id) = submitted_gem(&mut app, &rx);
        advance_cast_phase(&mut app, stamp, SubmissionPhase::Released);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            eq_client_core::CastAnswer::Cleared { spell_id: 14 },
        );
        settle_gem(
            &mut app,
            stamp.session_id,
            request_id,
            eq_client_core::CastProducerOutcome::StatePublished,
        );
        assert!(
            !app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .holds_actions()
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

// These controlled worker messages exercise host input boundaries, not a
// running SDK or server. No release-to-result policy is asserted here.
mod producer_pending {
    use super::*;
    use eq_client_core::inventory::{
        ClickEffect, ClickKind, InventoryAnswer, InventorySlot, InventoryUpdate,
    };
    use eq_client_core::{CastAnswer, CastCommand, WorldEvent, knights::KnightAbility};
    use std::sync::mpsc::Receiver;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Producer {
        Item,
        Discipline,
        Knight,
    }

    impl Producer {
        const ALL: [Self; 3] = [Self::Item, Self::Discipline, Self::Knight];
        const fn spell(self) -> u32 {
            match self {
                Self::Item => 14,
                Self::Discipline => 4503,
                Self::Knight => 88,
            }
        }
    }

    struct Submitted {
        stamp: Stamp,
        item_request: Option<u64>,
        key: eq_client_core::CastProducerKey,
    }

    fn names() -> crate::spellbook::SpellNames {
        let mut fields = vec!["0".to_owned(); 217];
        fields[0] = "4503".into();
        fields[1] = "Witness Discipline".into();
        for field in &mut fields[104..120] {
            *field = "255".into();
        }
        fields[104] = "1".into();
        fields[167] = "1".into();
        fields[168] = "1".into();
        fields[16] = "3".into();
        fields[98] = "6".into();
        crate::spellbook::SpellNames::parse(&fields.join("^"))
    }

    fn app(producer: Producer, enabled: bool, capacity: usize) -> (App, Receiver<ClientCommand>) {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        crate::online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
        let mut player = crate::online::testing::player(7);
        player.level = 60;
        player.class = Some(match producer {
            Producer::Item => 2,
            Producer::Discipline => 1,
            Producer::Knight => 5,
        });
        player.disciplines = Some(vec![4503]);
        crate::online::testing::admit(&mut online, 1, player);
        crate::online::testing::casting_options(&mut online, enabled);
        let (tx, rx) = std::sync::mpsc::sync_channel(capacity);
        let now = std::time::Instant::now();
        let mut outbox = Outbox::new(Some(tx));
        outbox.set_test_time(now);
        app.insert_resource(online)
            .insert_resource(outbox)
            .insert_resource(names())
            .insert_resource(crate::real_clock::TestNow(now))
            .add_systems(
                Update,
                (
                    crate::inventory::input,
                    crate::disciplines::run,
                    crate::cast_loot::run,
                    input,
                    crate::trade::input,
                )
                    .chain(),
            );
        crate::keys::testing::install(&mut app);
        crate::keys::testing::bind(&mut app, Act::Loot, crate::keys::Chord::key(KeyCode::KeyL));
        scene_camera(&mut app);
        body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
        set_item(&mut app, true);
        if producer == Producer::Knight {
            knight_target(&mut app);
        }
        app.world_mut().spawn((
            crate::inventory::SlotButton(InventorySlot(23)),
            Interaction::Hovered,
        ));
        (app, rx)
    }

    fn set_item(app: &mut App, effect: bool) {
        let mut item = crate::preview::items().remove(0);
        item.slot = InventorySlot(23);
        item.bag_slots = 0;
        item.book = None;
        item.rules.item_type = 0;
        item.charges = 3;
        item.activation.maximum_charges = 3;
        item.activation.effect = effect.then_some(ClickEffect {
            spell_id: 14,
            kind: ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 1000,
            recast_delay_seconds: 0,
            recast_type: 0,
        });
        crate::online::testing::inventory(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            InventoryUpdate::Snapshot(vec![item]),
        );
    }

    fn knight_target(app: &mut App) {
        let mut npc = crate::online::testing::pet(9, 0);
        npc.pet_owner = None;
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::spawn_entry(&mut online, 9, npc);
        let session_id = online.world().session_id().unwrap();
        crate::online::testing::news(
            &mut online,
            [WorldEvent::TargetAnswer(Admitted {
                session_id,
                event: TargetAnswer::Changed {
                    request_id: 0,
                    state: eq_client_core::targets::TargetState {
                        revision: 1,
                        spawn_id: Some(9),
                        available: true,
                    },
                },
            })],
        );
    }

    fn typed(app: &mut App, line: &str) -> Result<(), String> {
        let result = crate::chat::commands::testing::typed_in(app, line);
        app.update();
        result
    }

    fn item_click(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();
            mouse.release(MouseButton::Right);
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }

    fn attempt(app: &mut App, producer: Producer) {
        match producer {
            Producer::Item => item_click(app),
            Producer::Discipline => {
                let _ = typed(app, "/discipline Witness");
            }
            Producer::Knight => {
                let _ = typed(app, "/harmtouch");
            }
        }
    }

    fn submit(app: &mut App, rx: &Receiver<ClientCommand>, producer: Producer) -> Submitted {
        attempt(app, producer);
        let sent = rx
            .try_recv()
            .expect("the real producer must enqueue before the witness");
        let (stamp, item_request, key) = match (producer, sent) {
            (
                Producer::Item,
                ClientCommand::Inventory(Stamped {
                    stamp,
                    command: InventoryCommand::Use(request),
                }),
            ) => {
                assert_eq!(request.slot, InventorySlot(23));
                assert_eq!(request.target_id, 0);
                assert_eq!(
                    request.revision,
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .inventory()
                        .revision()
                );
                assert!(request.request_id > 0);
                (
                    stamp,
                    Some(request.request_id),
                    eq_client_core::CastProducerKey::ItemUse {
                        request_id: request.request_id,
                    },
                )
            }
            (
                Producer::Discipline,
                ClientCommand::Casting(Stamped {
                    stamp,
                    command:
                        CastCommand::Discipline {
                            request_id,
                            spell_id: 4503,
                            timer: 1,
                            target_id: 0,
                            timed_self: true,
                        },
                }),
            ) => {
                assert!(request_id > 0);
                (
                    stamp,
                    None,
                    eq_client_core::CastProducerKey::Discipline { request_id },
                )
            }
            (
                Producer::Knight,
                ClientCommand::Casting(Stamped {
                    stamp,
                    command:
                        CastCommand::KnightAbility {
                            request_id,
                            ability: KnightAbility::HarmTouch,
                            target,
                        },
                }),
            ) => {
                assert_eq!(target.spawn_id, Some(9));
                assert!(target.available);
                assert!(request_id > 0);
                (
                    stamp,
                    None,
                    eq_client_core::CastProducerKey::KnightAbility { request_id },
                )
            }
            (producer, sent) => panic!("wrong {producer:?} producer command: {sent:?}"),
        };
        assert_eq!(
            stamp.session_id,
            app.world()
                .resource::<OnlineState>()
                .world()
                .session_id()
                .unwrap()
        );
        assert!(rx.try_recv().is_err(), "one producer request only");
        let online = app.world().resource::<OnlineState>();
        assert!(online.world().casting().pending.is_none());
        assert!(online.world().casting().cast.is_none());
        Submitted {
            stamp,
            item_request,
            key,
        }
    }

    fn settled(app: &mut App, submitted: &Submitted, outcome: eq_client_core::CastProducerOutcome) {
        receive_cast_answer(
            app,
            submitted.stamp.session_id,
            CastAnswer::ProducerSettled {
                producer: submitted.key,
                outcome,
            },
        );
    }

    fn expected_red(producer: Producer, enabled: bool) {
        let (mut app, rx) = app(producer, enabled, 8);
        submit(&mut app, &rx, producer);
        expect_cast_loot_gate(&mut app, &rx, false);
    }

    #[test]
    fn item_click_before_worker_notice_holds_loot_with_default_policy() {
        expected_red(Producer::Item, false);
    }
    #[test]
    fn item_click_before_worker_notice_holds_loot_with_enabled_policy() {
        expected_red(Producer::Item, true);
    }
    #[test]
    fn discipline_before_worker_notice_holds_loot_with_default_policy() {
        expected_red(Producer::Discipline, false);
    }
    #[test]
    fn discipline_before_worker_notice_holds_loot_with_enabled_policy() {
        expected_red(Producer::Discipline, true);
    }
    #[test]
    fn knight_before_worker_notice_holds_loot_with_default_policy() {
        expected_red(Producer::Knight, false);
    }
    #[test]
    fn knight_before_worker_notice_holds_loot_with_enabled_policy() {
        expected_red(Producer::Knight, true);
    }

    fn pending(app: &mut App, producer: Producer, submitted: &Submitted) {
        receive_cast_answer(
            app,
            submitted.stamp.session_id,
            CastAnswer::Pending {
                spell_id: Some(producer.spell()),
                gem: None,
            },
        );
    }

    fn assert_idle(app: &App) {
        let online = app.world().resource::<OnlineState>();
        let casting = online.world().casting();
        assert!(!casting.holds_actions() && !casting.holds_courtesy());
        assert!(casting.pending.is_none() && casting.cast.is_none());
    }

    #[test]
    fn received_non_gem_pending_keeps_the_existing_worker_owned_loot_hold() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                pending(&mut app, producer, &submitted);
                expect_cast_loot_gate(&mut app, &rx, false);
            }
        }
    }

    #[test]
    fn failed_producer_enqueues_do_not_hold_or_replay_the_real_loot_key() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 0);
                attempt(&mut app, producer);
                assert!(rx.try_recv().is_err());
                assert!(
                    app.world()
                        .resource::<Outbox>()
                        .take_refused()
                        .contains(&crate::outbox::Refusal::Busy)
                );
                assert_idle(&app);
                let (tx, rx) = std::sync::mpsc::sync_channel(8);
                app.insert_resource(Outbox::new(Some(tx)));
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    #[test]
    fn missing_effect_unknown_discipline_and_invalid_knight_input_are_not_casts() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                match producer {
                    Producer::Item => {
                        set_item(&mut app, false);
                        item_click(&mut app);
                    }
                    Producer::Discipline => {
                        typed(&mut app, "/discipline Absent").unwrap();
                    }
                    Producer::Knight => {
                        assert!(typed(&mut app, "/harmtouch extra").is_err());
                    }
                }
                assert!(rx.try_recv().is_err());
                assert_idle(&app);
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    #[test]
    fn typed_producer_refusals_before_pending_leave_loot_available() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                if let Some(request_id) = submitted.item_request {
                    crate::online::testing::news(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        [WorldEvent::InventoryAnswer(Admitted {
                            session_id: submitted.stamp.session_id,
                            event: InventoryAnswer::ItemUse {
                                request_id,
                                error: Some("controlled worker refusal".into()),
                                string_id: None,
                            },
                        })],
                    );
                } else {
                    receive_cast_answer(
                        &mut app,
                        submitted.stamp.session_id,
                        CastAnswer::Rejected {
                            spell_id: producer.spell(),
                            reason: "controlled worker refusal".into(),
                            string_id: None,
                        },
                    );
                }
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_actions(),
                    "legacy feedback alone cannot retire an exact producer key"
                );
                settled(
                    &mut app,
                    &submitted,
                    eq_client_core::CastProducerOutcome::Refused {
                        reason: "controlled worker refusal".into(),
                    },
                );
                assert_idle(&app);
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    #[test]
    fn instant_non_gem_results_need_no_begin_to_leave_loot_available() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                pending(&mut app, producer, &submitted);
                receive_cast_answer(
                    &mut app,
                    submitted.stamp.session_id,
                    CastAnswer::Pending {
                        spell_id: None,
                        gem: None,
                    },
                );
                // Deliver the terminal result together; no input or new policy is
                // tested in the separate release-to-result interval.
                crate::online::testing::spell(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    eq_client_core::SpellUpdate::Mana {
                        spell_id: producer.spell(),
                        keep_casting: false,
                    },
                );
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_actions(),
                    "legacy feedback alone cannot retire an exact producer key"
                );
                settled(
                    &mut app,
                    &submitted,
                    eq_client_core::CastProducerOutcome::StatePublished,
                );
                assert_idle(&app);
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    #[test]
    fn worker_unconfirmed_non_gem_requests_release_without_inventing_a_cast() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                pending(&mut app, producer, &submitted);
                receive_cast_answer(
                    &mut app,
                    submitted.stamp.session_id,
                    CastAnswer::RequestUnconfirmed {
                        spell_id: producer.spell(),
                    },
                );
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_actions(),
                    "legacy feedback alone cannot retire an exact producer key"
                );
                settled(
                    &mut app,
                    &submitted,
                    eq_client_core::CastProducerOutcome::Unconfirmed,
                );
                assert_idle(&app);
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    #[test]
    fn knight_rank_alias_begin_and_terminal_keep_the_existing_option_policy() {
        for enabled in [false, true] {
            for ended in [false, true] {
                let (mut app, rx) = app(Producer::Knight, enabled, 8);
                let submitted = submit(&mut app, &rx, Producer::Knight);
                pending(&mut app, Producer::Knight, &submitted);
                receive_cast_answer(
                    &mut app,
                    submitted.stamp.session_id,
                    CastAnswer::Pending {
                        spell_id: None,
                        gem: None,
                    },
                );
                crate::online::testing::spell(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    eq_client_core::SpellUpdate::Began {
                        caster_id: 7,
                        spell_id: 2821,
                        duration_ms: 1000,
                    },
                );
                settled(
                    &mut app,
                    &submitted,
                    eq_client_core::CastProducerOutcome::StatePublished,
                );
                if ended {
                    crate::online::testing::spell(
                        &mut app.world_mut().resource_mut::<OnlineState>(),
                        eq_client_core::SpellUpdate::Mana {
                            spell_id: 2821,
                            keep_casting: false,
                        },
                    );
                    assert_idle(&app);
                }
                expect_cast_loot_gate(&mut app, &rx, ended || enabled);
            }
        }
    }

    #[test]
    fn old_admission_non_gem_pending_cannot_hold_the_new_player() {
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                crate::online::testing::admit(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    2,
                    crate::online::testing::player(8),
                );
                body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
                pending(&mut app, producer, &submitted);
                assert_idle(&app);
                expect_cast_loot_gate(&mut app, &rx, true);
            }
        }
    }

    fn released_without_result(producer: Producer, enabled: bool) {
        let (mut app, rx) = app(producer, enabled, 8);
        let submitted = submit(&mut app, &rx, producer);
        pending(&mut app, producer, &submitted);
        app.update();
        assert!(rx.try_recv().is_err());
        receive_cast_answer(
            &mut app,
            submitted.stamp.session_id,
            CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        );
        // Keep the release in its own receive frame. Do not manufacture a
        // Begin, terminal result, or cast state to bridge this boundary.
        app.update();
        let casting = app.world().resource::<OnlineState>().world().casting();
        assert!(casting.pending.is_none());
        assert!(casting.cast.is_none());
        expect_cast_loot_gate(&mut app, &rx, false);
    }

    #[test]
    fn item_release_before_result_keeps_loot_held_with_default_policy() {
        released_without_result(Producer::Item, false);
    }

    #[test]
    fn item_release_before_result_keeps_loot_held_with_enabled_policy() {
        released_without_result(Producer::Item, true);
    }

    #[test]
    fn discipline_release_before_result_keeps_loot_held_with_default_policy() {
        released_without_result(Producer::Discipline, false);
    }

    #[test]
    fn discipline_release_before_result_keeps_loot_held_with_enabled_policy() {
        released_without_result(Producer::Discipline, true);
    }

    #[test]
    fn knight_release_before_result_keeps_loot_held_with_default_policy() {
        released_without_result(Producer::Knight, false);
    }

    #[test]
    fn knight_release_before_result_keeps_loot_held_with_enabled_policy() {
        released_without_result(Producer::Knight, true);
    }

    #[test]
    fn instant_knight_rank_alias_without_begin_leaves_loot_available() {
        for enabled in [false, true] {
            let (mut app, rx) = app(Producer::Knight, enabled, 8);
            let submitted = submit(&mut app, &rx, Producer::Knight);
            pending(&mut app, Producer::Knight, &submitted);
            receive_cast_answer(
                &mut app,
                submitted.stamp.session_id,
                CastAnswer::Pending {
                    spell_id: None,
                    gem: None,
                },
            );
            // The SDK's Knight source accepts this rank's terminal Mana even
            // without Begin. Keep this distinct from the release-only reds.
            crate::online::testing::spell(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                eq_client_core::SpellUpdate::Mana {
                    spell_id: 2821,
                    keep_casting: false,
                },
            );
            assert!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .casting()
                    .holds_actions(),
                "legacy feedback alone cannot retire an exact producer key"
            );
            settled(
                &mut app,
                &submitted,
                eq_client_core::CastProducerOutcome::StatePublished,
            );
            assert_idle(&app);
            expect_cast_loot_gate(&mut app, &rx, true);
        }
    }

    #[test]
    fn exact_producer_receipts_ignore_wrong_keys_and_admissions() {
        use eq_client_core::{CastProducerKey, CastProducerOutcome};
        for producer in Producer::ALL {
            let (mut app, rx) = app(producer, true, 8);
            let submitted = submit(&mut app, &rx, producer);
            for key in [
                CastProducerKey::BeltUse { request_id: 0 },
                CastProducerKey::ItemUse {
                    request_id: u64::MAX,
                },
            ] {
                receive_cast_answer(
                    &mut app,
                    submitted.stamp.session_id,
                    CastAnswer::ProducerSettled {
                        producer: key,
                        outcome: CastProducerOutcome::Refused {
                            reason: "other intent".into(),
                        },
                    },
                );
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_courtesy()
                );
            }
            receive_cast_answer(
                &mut app,
                submitted.stamp.session_id + 1,
                CastAnswer::ProducerSettled {
                    producer: submitted.key,
                    outcome: CastProducerOutcome::Unconfirmed,
                },
            );
            assert!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .casting()
                    .holds_actions()
            );
            settled(
                &mut app,
                &submitted,
                CastProducerOutcome::Refused {
                    reason: "controlled refusal".into(),
                },
            );
            assert_idle(&app);
            expect_cast_loot_gate(&mut app, &rx, true);
        }
    }

    #[test]
    fn actual_producers_hold_across_release_and_begin_until_the_keyed_handoff() {
        use eq_client_core::CastProducerOutcome;
        for producer in Producer::ALL {
            for enabled in [false, true] {
                let (mut app, rx) = app(producer, enabled, 8);
                let submitted = submit(&mut app, &rx, producer);
                pending(&mut app, producer, &submitted);
                expect_cast_loot_gate(&mut app, &rx, false);
                receive_cast_answer(
                    &mut app,
                    submitted.stamp.session_id,
                    CastAnswer::Pending {
                        spell_id: None,
                        gem: None,
                    },
                );
                expect_cast_loot_gate(&mut app, &rx, false);
                crate::online::testing::spell(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    eq_client_core::SpellUpdate::Began {
                        caster_id: 7,
                        spell_id: u16::try_from(producer.spell()).unwrap(),
                        duration_ms: 1000,
                    },
                );
                assert!(
                    app.world()
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_courtesy(),
                    "even an active update does not retire a different local layer"
                );
                settled(&mut app, &submitted, CastProducerOutcome::StatePublished);
                expect_cast_loot_gate(&mut app, &rx, enabled);
            }
        }
    }

    #[test]
    fn repeated_real_knight_requests_have_unique_keys_and_duplicates_cannot_release_the_new_one() {
        use eq_client_core::CastProducerOutcome;
        let (mut app, rx) = app(Producer::Knight, true, 8);
        let first = submit(&mut app, &rx, Producer::Knight);
        settled(
            &mut app,
            &first,
            CastProducerOutcome::Refused {
                reason: "first refused".into(),
            },
        );
        let second = submit(&mut app, &rx, Producer::Knight);
        assert_ne!(first.key, second.key);
        settled(&mut app, &first, CastProducerOutcome::Unconfirmed);
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .holds_actions()
        );
        settled(
            &mut app,
            &second,
            CastProducerOutcome::Refused {
                reason: "second refused".into(),
            },
        );
        assert_idle(&app);
        expect_cast_loot_gate(&mut app, &rx, true);
    }

    #[test]
    fn ended_worker_without_receipt_clears_keys_before_a_new_admission() {
        use eq_client_core::{CastProducerOutcome, WorldUpdate, world::Link};
        for producer in Producer::ALL {
            let (mut app, rx) = app(producer, true, 8);
            let submitted = submit(&mut app, &rx, producer);
            crate::online::testing::apply(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                &WorldUpdate::Connection(Link::Ended),
            );
            assert_idle(&app);
            crate::online::testing::admit(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                2,
                crate::online::testing::player(8),
            );
            settled(&mut app, &submitted, CastProducerOutcome::Unconfirmed);
            assert_idle(&app);
        }
    }

    #[test]
    fn old_admission_receipt_cannot_release_a_reused_key_from_a_new_real_producer() {
        use eq_client_core::CastProducerOutcome;
        let (mut app, rx) = app(Producer::Knight, true, 8);
        let old = submit(&mut app, &rx, Producer::Knight);
        {
            let mut player = crate::online::testing::player(7);
            player.class = Some(5);
            player.level = 60;
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            crate::online::testing::admit(&mut online, 2, player);
        }
        knight_target(&mut app);
        body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
        let current = submit(&mut app, &rx, Producer::Knight);
        assert_eq!(
            old.key, current.key,
            "IDs may restart only in a new admission"
        );
        assert_ne!(old.stamp.session_id, current.stamp.session_id);
        settled(&mut app, &old, CastProducerOutcome::Unconfirmed);
        assert!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .holds_courtesy()
        );
        settled(
            &mut app,
            &current,
            CastProducerOutcome::Refused {
                reason: "current refused".into(),
            },
        );
        assert_idle(&app);
        expect_cast_loot_gate(&mut app, &rx, true);
    }

    #[test]
    fn item_submission_reuse_and_unrelated_supersession_are_not_exact_settlement() {
        use eq_client_core::{
            CastProducerOutcome,
            knights::{KnightAnswer, ReuseSource},
        };
        use std::time::Duration;
        for producer in Producer::ALL {
            let (mut app, rx) = app(producer, true, 8);
            let submitted = submit(&mut app, &rx, producer);
            if let Some(request_id) = submitted.item_request {
                crate::online::testing::news(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    [WorldEvent::InventoryAnswer(Admitted {
                        session_id: submitted.stamp.session_id,
                        event: InventoryAnswer::ItemUse {
                            request_id,
                            error: None,
                            string_id: None,
                        },
                    })],
                );
            }
            crate::online::testing::news(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                [WorldEvent::KnightAnswer(Admitted {
                    session_id: submitted.stamp.session_id,
                    event: KnightAnswer::Reuse {
                        remaining: Duration::ZERO,
                        source: ReuseSource::Profile,
                    },
                })],
            );
            receive_cast_answer(
                &mut app,
                submitted.stamp.session_id,
                CastAnswer::Cleared { spell_id: u32::MAX },
            );
            expect_cast_loot_gate(&mut app, &rx, false);
            pending(&mut app, producer, &submitted);
            receive_cast_answer(
                &mut app,
                submitted.stamp.session_id,
                CastAnswer::RequestUnconfirmed {
                    spell_id: producer.spell(),
                },
            );
            assert!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .casting()
                    .holds_actions()
            );
            settled(&mut app, &submitted, CastProducerOutcome::Unconfirmed);
            assert_idle(&app);
            expect_cast_loot_gate(&mut app, &rx, true);
        }
    }
}

// These are frames in which the exact disposition of the submitted press
// has not arrived. A legacy notice names a spell, not the local press.
#[test]
fn gem_disposition_same_spell_refusal_alone_cannot_release_the_press() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let stamp = submitted_gem_stamp(&mut app, &rx);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            eq_client_core::CastAnswer::Rejected {
                spell_id: 14,
                reason: "same spell, request not identified".into(),
                string_id: None,
            },
        );
        expect_cast_loot_gate(&mut app, &rx, false);
    }
}

#[test]
fn gem_disposition_worker_timeout_alone_is_not_a_keyed_reply() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let stamp = submitted_gem_stamp(&mut app, &rx);
        advance_cast_phase(&mut app, stamp, SubmissionPhase::Pending);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            eq_client_core::CastAnswer::RequestUnconfirmed { spell_id: 14 },
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .casting()
                .pending,
            None
        );
        expect_cast_loot_gate(&mut app, &rx, false);
    }
}

#[test]
fn gem_disposition_pre_notice_wait_does_not_expire_on_the_host_clock() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let stamp = submitted_gem_stamp(&mut app, &rx);
        let later = stamp.created + std::time::Duration::from_secs(7);
        app.world_mut()
            .resource_mut::<OnlineState>()
            .tick(later, &crate::spellbook::SpellNames::default());
        let casting = app.world().resource::<OnlineState>().world().casting();
        assert_eq!(casting.pending, None);
        assert_eq!(casting.cast, None);
        expect_cast_loot_gate(&mut app, &rx, false);
    }
}

#[test]
fn gem_disposition_an_instant_result_cannot_identify_the_press() {
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let stamp = submitted_gem_stamp(&mut app, &rx);
        advance_cast_phase(&mut app, stamp, SubmissionPhase::Released);
        crate::online::testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Mana {
                spell_id: 14,
                keep_casting: false,
            },
        );
        assert_eq!(
            app.world().resource::<OnlineState>().world().casting().cast,
            None
        );
        expect_cast_loot_gate(&mut app, &rx, false);
    }
}

#[test]
fn gem_disposition_enabled_courtesy_still_waits_between_begin_and_receipt() {
    let (mut app, rx) = submission_app(true, 8);
    let stamp = submitted_gem_stamp(&mut app, &rx);
    advance_cast_phase(&mut app, stamp, SubmissionPhase::Confirmed);
    let casting = app.world().resource::<OnlineState>().world().casting();
    assert_eq!(casting.cast.map(|(spell, ..)| spell), Some(14));
    expect_cast_loot_gate(&mut app, &rx, false);
}

#[test]
fn repeated_gem_keeps_the_first_press_until_its_own_current_receipt() {
    use eq_client_core::CastProducerOutcome;
    for enabled in [false, true] {
        let (mut app, rx) = submission_app(enabled, 8);
        let (first, a) = submitted_gem(&mut app, &rx);
        let (second, b) = submitted_gem(&mut app, &rx);
        assert_eq!(first.session_id, second.session_id);
        assert_ne!(a, b);
        advance_cast_phase(&mut app, first, SubmissionPhase::Pending);
        receive_cast_answer(
            &mut app,
            second.session_id,
            eq_client_core::CastAnswer::Rejected {
                spell_id: 14,
                reason: "another request is pending".into(),
                string_id: None,
            },
        );
        let refusal = CastProducerOutcome::Refused {
            reason: "another request is pending".into(),
        };
        settle_gem(&mut app, second.session_id, b, refusal.clone());
        receive_cast_answer(
            &mut app,
            first.session_id,
            eq_client_core::CastAnswer::Pending {
                spell_id: None,
                gem: None,
            },
        );
        crate::online::testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Mana {
                spell_id: 14,
                keep_casting: false,
            },
        );
        settle_gem(&mut app, second.session_id, b, refusal);
        settle_gem(&mut app, 0, a, CastProducerOutcome::StatePublished);
        expect_cast_loot_gate(&mut app, &rx, false);
        settle_gem(
            &mut app,
            first.session_id,
            a,
            CastProducerOutcome::StatePublished,
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

#[test]
fn a_new_admission_ignores_the_previous_gem_receipt() {
    use eq_client_core::CastProducerOutcome;
    let (mut app, rx) = submission_app(true, 8);
    let (old, old_id) = submitted_gem(&mut app, &rx);
    let mut player = crate::online::testing::player(7);
    player.class = Some(2);
    player.memorized_spells = [Some(14); 8];
    player.spell_refresh_ms = Some([0; 8]);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        crate::online::testing::admit(&mut online, 2, player);
        crate::online::testing::casting_options(&mut online, true);
        assert!(!online.world().casting().holds_actions());
    }
    body_at_origin(&mut app, 42, SpawnKind::NpcCorpse);
    let (current, current_id) = submitted_gem_for(&mut app, &rx, 2);
    assert_ne!(current.session_id, old.session_id);
    settle_gem(
        &mut app,
        old.session_id,
        old_id,
        CastProducerOutcome::StatePublished,
    );
    if old_id != current_id {
        settle_gem(
            &mut app,
            old.session_id,
            current_id,
            CastProducerOutcome::StatePublished,
        );
    }
    expect_cast_loot_gate(&mut app, &rx, false);
    receive_cast_answer(
        &mut app,
        current.session_id,
        eq_client_core::CastAnswer::Rejected {
            spell_id: 14,
            reason: "controlled refusal".into(),
            string_id: None,
        },
    );
    settle_gem(
        &mut app,
        current.session_id,
        current_id,
        CastProducerOutcome::Refused {
            reason: "controlled refusal".into(),
        },
    );
    expect_cast_loot_gate(&mut app, &rx, true);
}

fn singing_submission(
    enabled: bool,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>, Stamp, u64) {
    let (mut app, rx) = submission_app_for_class(enabled, 8, 8);
    receive_cast_answer(
        &mut app,
        1,
        eq_client_core::CastAnswer::Singing { spell_id: Some(73) },
    );
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .casting()
            .gem_stops_song()
    );
    let (stamp, id) = submitted_gem(&mut app, &rx);
    (app, rx, stamp, id)
}

#[test]
fn gem_disposition_predicted_stop_that_casts_holds_loot_until_the_matching_receipt() {
    use eq_client_core::{CastAnswer, CastProducerOutcome};
    for enabled in [false, true] {
        let (mut app, rx, stamp, id) = singing_submission(enabled);
        expect_cast_loot_gate(&mut app, &rx, false);
        // The session had already stopped singing and submitted a new spell.
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            CastAnswer::Singing { spell_id: None },
        );
        advance_cast_phase(&mut app, stamp, SubmissionPhase::Released);
        expect_cast_loot_gate(&mut app, &rx, false);
        crate::online::testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Mana {
                spell_id: 14,
                keep_casting: false,
            },
        );
        expect_cast_loot_gate(&mut app, &rx, false);
        settle_gem(
            &mut app,
            stamp.session_id,
            id,
            CastProducerOutcome::StatePublished,
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

#[test]
fn gem_disposition_stop_only_releases_on_the_worker_answer_without_server_news() {
    use eq_client_core::{CastAnswer, CastProducerOutcome};
    for enabled in [false, true] {
        let (mut app, rx, stamp, id) = singing_submission(enabled);
        receive_cast_answer(
            &mut app,
            stamp.session_id,
            CastAnswer::Singing { spell_id: None },
        );
        let other = app
            .world()
            .resource::<OnlineState>()
            .world()
            .reserve_cast_producer_id()
            .unwrap();
        assert_ne!(id, other);
        settle_gem(
            &mut app,
            stamp.session_id,
            other,
            CastProducerOutcome::NoCastWait,
        );
        expect_cast_loot_gate(&mut app, &rx, false);
        settle_gem(
            &mut app,
            stamp.session_id,
            id,
            CastProducerOutcome::NoCastWait,
        );
        expect_cast_loot_gate(&mut app, &rx, true);
    }
}

fn received_hp(app: &mut App, current: i32, maximum: i32) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::HitPoints {
            spawn_id: 7,
            current,
            maximum,
            items: eq_client_core::ItemHitPoints::LeftOut,
        }],
    );
}

fn received_target(
    app: &mut App,
    session_id: u64,
    revision: u64,
    id: Option<u16>,
    available: bool,
) {
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::TargetAnswer(Admitted {
            session_id,
            event: TargetAnswer::Changed {
                request_id: 0,
                state: eq_client_core::targets::TargetState {
                    revision,
                    spawn_id: id,
                    available,
                },
            },
        })],
    );
}

fn check_target_hp(app: &App, bar: Entity, expected: f32, tint: Color) {
    let Val::Percent(width) = app.world().get::<Node>(bar).unwrap().width else {
        panic!("target fill must use a percentage");
    };
    assert!((width - expected).abs() < 0.0001, "{width} != {expected}");
    assert_eq!(app.world().get::<BackgroundColor>(bar).unwrap().0, tint);
}

#[test]
fn fallback_self_target_reuses_own_hp_reserve_without_changing_percent_text() {
    let (mut app, sent, _, bar) = target_app();
    app.world_mut()
        .entity_mut(bar)
        .insert(BackgroundColor(theme::HP));
    let details = app.world_mut().spawn((TargetDetails, Text::default())).id();
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [eq_client_core::WorldEvent::Inventory(
            eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
        )],
    );
    received_target(&mut app, 1, 1, Some(7), true);
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .spawn(7)
            .is_none()
    );
    for (current, maximum, width, color, label) in [
        (-3, 75, 70.0, Color::srgb_u8(128, 0, 128), "HP 0%"),
        (-3, 100, 80.0, Color::srgb_u8(128, 0, 128), "HP 0%"),
        (-1, 23, 67.0, Color::srgb_u8(128, 0, 128), "HP 0%"),
        (-2, 23, 24.0, Color::srgb_u8(128, 0, 128), "HP 0%"),
        (-3, 23, 0.0, Color::srgb_u8(128, 0, 128), "HP 0%"),
        (-3, 1000, 0.0, theme::HP, "HP 0%"),
        (-2, 1000, 100.0, Color::srgb_u8(128, 0, 0), "HP 0%"),
        (0, 100, 0.0, theme::HP, "HP 0%"),
        (25, 100, 25.0, theme::HP, "HP 25%"),
    ] {
        received_hp(&mut app, current, maximum);
        app.update();
        check_target_hp(&app, bar, width, color);
        assert!(app.world().get::<Text>(details).unwrap().0.contains(label));
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .vitals()
                .reported_hp
                .unwrap()
                .current,
            current
        );
        assert!(!app.world().resource::<OnlineState>().world().is_dead());
        assert!(sent.try_recv().is_err());
    }
}

#[test]
fn fallback_self_target_reserve_does_not_leak_across_identity_counts_or_death() {
    use crate::online::testing;
    use eq_client_core::{WorldEvent, ZoningAnswer};
    let (mut app, sent, _, bar) = target_app();
    app.world_mut()
        .entity_mut(bar)
        .insert(BackgroundColor(theme::HP));
    received_target(&mut app, 1, 1, Some(7), true);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HealthPercent {
            spawn_id: 7,
            percent: 31,
        }],
    );
    app.update();
    check_target_hp(&app, bar, 31.0, theme::HP); // no own count: preserve reported percent
    received_hp(&mut app, -3, 0); // unusable maximum does not invent reserve/tint
    app.update();
    check_target_hp(&app, bar, 31.0, theme::HP);
    received_hp(&mut app, -3, 100);
    app.update();
    check_target_hp(&app, bar, 80.0, Color::srgb_u8(128, 0, 128));
    testing::spawn_entry(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        9,
        testing::pet(9, 0),
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HealthPercent {
            spawn_id: 9,
            percent: 42,
        }],
    );
    received_target(&mut app, 1, 2, Some(9), true);
    app.update();
    check_target_hp(&app, bar, 42.0, theme::HP);
    received_target(&mut app, 1, 3, Some(7), true);
    app.update();
    check_target_hp(&app, bar, 80.0, Color::srgb_u8(128, 0, 128));
    received_target(&mut app, 1, 4, Some(7), false);
    app.update();
    check_target_hp(&app, bar, 0.0, theme::HP); // unavailable authority cannot borrow reserve
    received_target(&mut app, 1, 5, None, true);
    app.update();
    check_target_hp(&app, bar, 0.0, theme::HP);
    received_target(&mut app, 1, 6, Some(7), true);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ZoningAnswer(Admitted {
            session_id: 1,
            event: ZoningAnswer::DeathBind,
        })],
    );
    received_hp(&mut app, 25, 100); // a late positive report is not recovery from death
    app.update();
    assert!(app.world().resource::<OnlineState>().world().is_dead());
    check_target_hp(&app, bar, 0.0, theme::HP);
    testing::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        2,
        testing::player(8),
    );
    received_target(&mut app, 1, 7, Some(7), true); // stale admission has no identity
    app.update();
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .vitals()
            .reported_hp
            .is_none()
    );
    check_target_hp(&app, bar, 0.0, theme::HP);
    assert!(sent.try_recv().is_err());
}

fn health_button(app: &mut App, member: Option<u8>) -> Entity {
    app.world_mut()
        .spawn((health::Health(member), Interaction::None))
        .id()
}

fn health_edge(app: &mut App, control: Entity, button: MouseButton, state: Interaction) {
    let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    mouse.clear();
    if state == Interaction::Pressed {
        mouse.press(button);
    } else {
        mouse.release(button);
    }
    *app.world_mut().get_mut::<Interaction>(control).unwrap() = state;
    app.update();
}

fn health_app(carried: bool) -> (App, std::sync::mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = if carried {
        drop_scene(eq_client_core::options::NoSafeDrop::Ask)
    } else {
        let (app, receiver, ..) = target_app();
        (app, receiver)
    };
    app.init_resource::<crate::clicks::LeftButton>()
        .add_systems(PreUpdate, crate::clicks::track);
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        target_key_actor(&mut online, 9, "First", SpawnKind::Player, 21.0, None);
        target_key_actor(&mut online, 12, "Group Pet", SpawnKind::Npc, 22.0, Some(9));
        target_key_actor(&mut online, 13, "Own Pet", SpawnKind::Npc, 5.0, Some(7));
        crate::online::testing::news(
            &mut online,
            ["FIRST", "Away"].map(|member| {
                eq_client_core::WorldEvent::Group(eq_client_core::group::GroupUpdate::Joined {
                    member: member.into(),
                })
            }),
        );
    }
    (app, receiver)
}

#[test]
fn health_clicks_select_once_on_release_and_leave_the_cursor_alone() {
    use eq_client_core::inventory::InventorySlot;
    for carried in [false, true] {
        let (mut app, commands) = health_app(carried);
        let member = health_button(&mut app, Some(0));
        let away = health_button(&mut app, Some(1));
        let empty = health_button(&mut app, Some(2));
        let own = health_button(&mut app, None);
        let cursor = |app: &App| {
            app.world()
                .resource::<OnlineState>()
                .world()
                .inventory()
                .items()
                .get(&InventorySlot::CURSOR)
                .cloned()
        };
        let original = cursor(&app);
        assert_eq!(original.is_some(), carried);
        for (control, expected, sent) in [
            (member, Some(9), true),
            (member, Some(9), false),
            (empty, Some(9), false),
            (own, Some(7), true),
            (own, Some(7), false),
            (away, None, true),
        ] {
            health_edge(&mut app, control, MouseButton::Left, Interaction::Pressed);
            assert!(commands.try_recv().is_err());
            health_edge(&mut app, control, MouseButton::Left, Interaction::Hovered);
            if sent {
                assert!(matches!(
                    commands.try_recv(),
                    Ok(ClientCommand::Target(Stamped {
                        command: TargetCommand::Select {spawn_id, ..}, ..
                    })) if spawn_id == expected
                ));
            }
            assert_eq!(
                app.world()
                    .resource::<OnlineState>()
                    .world()
                    .target()
                    .selected,
                expected
            );
            assert_eq!(cursor(&app), original);
            assert!(!app.world().resource::<crate::confirm::Asked>().busy());
            assert!(commands.try_recv().is_err());
        }
    }
}

#[test]
fn health_clicks_ignore_right_release_misses_and_a_replaced_member() {
    use eq_client_core::{WorldEvent, group::GroupUpdate};
    for carried in [false, true] {
        let (mut app, commands) = health_app(carried);
        let member = health_button(&mut app, Some(0));
        let own = health_button(&mut app, None);
        for control in [own, member] {
            health_edge(&mut app, control, MouseButton::Right, Interaction::Pressed);
            health_edge(&mut app, control, MouseButton::Right, Interaction::Hovered);
            health_edge(&mut app, control, MouseButton::Left, Interaction::Pressed);
            health_edge(&mut app, control, MouseButton::Left, Interaction::None);
            assert!(commands.try_recv().is_err());
        }
        health_edge(&mut app, member, MouseButton::Left, Interaction::Pressed);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            target_key_actor(&mut online, 10, "Next", SpawnKind::Player, 20.0, None);
            crate::online::testing::news(
                &mut online,
                [WorldEvent::Group(GroupUpdate::Members {
                    leader: "Next".into(),
                    members: vec!["Next".into()],
                })],
            );
        }
        health_edge(&mut app, member, MouseButton::Left, Interaction::Hovered);
        assert!(commands.try_recv().is_err());
        health_edge(&mut app, member, MouseButton::Left, Interaction::Pressed);
        health_edge(&mut app, member, MouseButton::Left, Interaction::Hovered);
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            Some(10)
        );
    }
}

fn gauge_cursor(app: &mut App, at: Vec2) {
    app.world_mut()
        .query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap()
        .set_physical_cursor_position(Some(at.as_dvec2()));
}

fn gauge_frame(app: &mut App, member: Option<u8>, name: bool) -> (Entity, Entity) {
    use crate::windows::{self, WindowId};
    use eq_client_assets::{
        sidl::{Element, Gauge},
        ui::Area,
    };
    let id = if member.is_some() {
        WindowId::Group
    } else {
        WindowId::Player
    };
    let gauge = Gauge {
        area: Area {
            x: 0.,
            y: 0.,
            width: 108.,
            height: 30.,
        },
        eq_type: Some(if member.is_some() { 11 } else { 1 }),
        look: default(),
        fill_tint: None,
        draw_lines_fill: false,
        lines_fill_tint: None,
        text_color: None,
        text_offset: (0., 0.),
        bar_offset: 16.,
        bar_left: 0.,
    };
    let size = Vec2::new(120., 60.);
    let frame = app
        .world_mut()
        .spawn((
            id,
            windows::Frame::default(),
            Node {
                left: px(100),
                top: px(100),
                ..default()
            },
            ComputedNode {
                size,
                inverse_scale_factor: 1.,
                ..default()
            },
            UiGlobalTransform::from(bevy::math::Affine2::from_translation(
                Vec2::splat(100.) + size / 2.,
            )),
        ))
        .id();
    let mut commands = app.world_mut().commands();
    windows::drag_anywhere(&mut commands, frame, id);
    commands.entity(frame).with_children(|parent| {
        crate::window_skins::owner(id).skin.client_controls(
            frame,
            parent,
            &[("HP".into(), Element::Gauge(gauge))],
        );
    });
    app.world_mut().flush();
    app.init_resource::<windows::DragState>()
        .add_systems(Update, windows::input.after(input));
    let world = app.world_mut();
    let control = world
        .query::<(Entity, &crate::script::Named)>()
        .iter(world)
        .find(|(_, label)| label.0 == crate::script::ClickTarget::Health { member, name })
        .unwrap()
        .0;
    (frame, control)
}

fn check_gauge_gesture(member: Option<u8>, name: bool, locked: bool, move_pointer: bool) {
    use crate::windows::{DragState, PositionLocked};
    let (mut app, commands) = health_app(false);
    let (frame, control) = gauge_frame(&mut app, member, name);
    if locked {
        app.world_mut().entity_mut(frame).insert(PositionLocked);
    }
    let start = Vec2::new(130., if name { 108. } else { 122. });
    gauge_cursor(&mut app, start);
    health_edge(&mut app, control, MouseButton::Left, Interaction::Pressed);
    assert!(commands.try_recv().is_err());
    if move_pointer {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        gauge_cursor(&mut app, start + Vec2::new(20., 5.));
        app.update();
    }
    let moved = move_pointer && !locked;
    let node = app.world().get::<Node>(frame).unwrap();
    let expected = if moved {
        (Val::Px(120.), Val::Px(105.))
    } else {
        (Val::Px(100.), Val::Px(100.))
    };
    assert_eq!((node.left, node.top), expected);
    assert!(commands.try_recv().is_err());
    // The same gauge is still under the pointer after moving the window.
    health_edge(&mut app, control, MouseButton::Left, Interaction::Hovered);
    assert!(!app.world().resource::<DragState>().dragging());
    let target = (!moved).then_some(if member.is_some() { 9 } else { 7 });
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        target
    );
    if target.is_some() {
        assert!(
            matches!(commands.try_recv(),Ok(ClientCommand::Target(Stamped {
            command:TargetCommand::Select{spawn_id,..},..
        })) if spawn_id == target)
        );
    }
    assert!(commands.try_recv().is_err());
}

#[test]
fn health_clicks_drag_the_window_without_selecting_on_release() {
    for member in [None, Some(0)] {
        for name in [true, false] {
            check_gauge_gesture(member, name, false, true);
        }
    }
}

#[test]
fn health_clicks_in_place_select_with_window_dragging_enabled() {
    for member in [None, Some(0)] {
        for name in [true, false] {
            check_gauge_gesture(member, name, false, false);
        }
    }
}

#[test]
fn health_clicks_on_a_locked_window_select_without_moving_it() {
    for member in [None, Some(0)] {
        for name in [true, false] {
            check_gauge_gesture(member, name, true, true);
            check_gauge_gesture(member, name, true, false);
        }
    }
}

fn held_gauge_move(app: &mut App, at: Vec2) {
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    gauge_cursor(app, at);
    app.update();
}

fn gauge_position(app: &App, frame: Entity) -> (Val, bool) {
    (
        app.world().get::<Node>(frame).unwrap().left,
        app.world()
            .get::<crate::windows::Frame>(frame)
            .unwrap()
            .placed(),
    )
}

#[test]
fn health_clicks_with_a_three_pixel_tremble_select_without_placing_the_window() {
    for member in [None, Some(0)] {
        for name in [true, false] {
            let (mut app, commands) = health_app(false);
            let (frame, control) = gauge_frame(&mut app, member, name);
            let start = Vec2::new(130., if name { 108. } else { 122. });
            gauge_cursor(&mut app, start);
            health_edge(&mut app, control, MouseButton::Left, Interaction::Pressed);
            assert_eq!(gauge_position(&app, frame), (Val::Px(100.), false));
            held_gauge_move(&mut app, start + Vec2::X * 3.);
            assert_eq!(gauge_position(&app, frame), (Val::Px(100.), false));
            health_edge(&mut app, control, MouseButton::Left, Interaction::Hovered);
            assert_eq!(gauge_position(&app, frame), (Val::Px(100.), false));
            let expected = Some(if member.is_some() { 9 } else { 7 });
            assert!(
                matches!(commands.try_recv(),Ok(ClientCommand::Target(Stamped {
                command:TargetCommand::Select{spawn_id,..},..
            })) if spawn_id==expected)
            );
            assert!(commands.try_recv().is_err());
        }
    }
}

#[test]
fn health_clicks_claim_at_six_logical_pixels_even_when_the_pointer_returns() {
    let (mut app, commands) = health_app(false);
    let (frame, control) = gauge_frame(&mut app, None, true);
    let scale = 1.5;
    let size = Vec2::new(120., 60.) * scale;
    app.world_mut().entity_mut(frame).insert((
        ComputedNode {
            size,
            inverse_scale_factor: 1. / scale,
            ..default()
        },
        UiGlobalTransform::from(bevy::math::Affine2::from_translation(
            Vec2::splat(100.) * scale + size / 2.,
        )),
    ));
    let start = Vec2::new(130., 108.) * scale;
    gauge_cursor(&mut app, start);
    health_edge(&mut app, control, MouseButton::Left, Interaction::Pressed);
    held_gauge_move(&mut app, start + Vec2::X * 8.);
    assert_eq!(gauge_position(&app, frame), (Val::Px(100.), false));
    held_gauge_move(&mut app, start + Vec2::X * 9.);
    assert_eq!(gauge_position(&app, frame), (Val::Px(106.), true));
    held_gauge_move(&mut app, start);
    assert_eq!(gauge_position(&app, frame), (Val::Px(100.), true));
    health_edge(&mut app, control, MouseButton::Left, Interaction::Hovered);
    assert!(commands.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
}

#[test]
fn health_clicks_leave_the_rest_of_the_frame_immediately_draggable() {
    let (mut app, commands) = health_app(false);
    let (frame, _) = gauge_frame(&mut app, None, true);
    let start = Vec2::new(130., 145.);
    gauge_cursor(&mut app, start);
    health_edge(&mut app, frame, MouseButton::Left, Interaction::Pressed);
    held_gauge_move(&mut app, start + Vec2::X);
    assert_eq!(gauge_position(&app, frame), (Val::Px(101.), true));
    health_edge(&mut app, frame, MouseButton::Left, Interaction::Hovered);
    assert!(commands.try_recv().is_err());
}
