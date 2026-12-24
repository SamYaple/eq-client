use super::*;
use crate::{
    chat::ChatState,
    online::{OnlineState, testing},
    outbox::Outbox,
};
use bevy::ui::RelativeCursorPosition;
use eq_client_core::CastCommand;
use eq_client_core::LeaveCommand;
use eq_client_core::PostureCommand;
use eq_client_core::SpellbookCommand;
use eq_client_core::control::ControlAnswer;
use eq_client_core::{CastAnswer, stamp::Admitted};
use eq_client_core::{
    ClientCommand, PlayerState, SpellUpdate, WorldEvent, WorldPosition, world::ClientWorld,
};
use eq_client_core::{group::GroupCommand, stamp::Stamp, stamp::Stamped};

mod cast_targets;

#[test]
fn fallback_hp_fill_uses_the_signed_purple_scale_and_restores_normal_tint() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Inventory(eq_client_core::inventory::InventoryUpdate::Snapshot(
                Vec::new(),
            )),
            WorldEvent::HitPoints {
                spawn_id: 7,
                current: -5,
                maximum: 100,
                items: eq_client_core::ItemHitPoints::LeftOut,
            },
        ],
    );
    let mut app = App::new();
    app.insert_resource(online)
        .init_resource::<HudState>()
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<messages::Messages>()
        .add_systems(Update, update);
    let fill = app
        .world_mut()
        .spawn((
            HudFill(Stat::Hp),
            Node::default(),
            BackgroundColor(theme::HP.with_alpha(0.3)),
        ))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Node>(fill).unwrap().width,
        Val::Percent(60.0)
    );
    assert_eq!(
        app.world().get::<BackgroundColor>(fill).unwrap().0,
        Color::srgb_u8(128, 0, 128)
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::HitPoints {
            spawn_id: 7,
            current: 25,
            maximum: 100,
            items: eq_client_core::ItemHitPoints::LeftOut,
        }],
    );
    app.update();
    assert_eq!(
        app.world().get::<Node>(fill).unwrap().width,
        Val::Percent(25.0)
    );
    assert_eq!(
        app.world().get::<BackgroundColor>(fill).unwrap().0,
        theme::HP.with_alpha(0.58)
    );
}

#[test]
fn fallback_titanium_hp_text_retains_the_signed_count_at_maximum_23() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    for (current, text) in [(-1, "-1/23"), (-2, "-2/23"), (0, "0/23")] {
        testing::news(
            &mut online,
            [WorldEvent::HitPoints {
                spawn_id: 7,
                current,
                maximum: 23,
                items: eq_client_core::ItemHitPoints::LeftOut,
            }],
        );
        assert_eq!(Stat::Hp.text(online.world(), None).as_deref(), Some(text));
    }
}

/// A cleric with spell 73 in its first gem, admitted in session 7 as spawn 12.
pub(super) fn caster() -> PlayerState {
    let mut gems = [None; 8];
    gems[0] = Some(73);
    PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(2),
        spawn_id: 12,
        race: 1,
        gender: 0,
        level: 1,
        position: WorldPosition::default(),
        mana: 50,
        endurance: None,
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: gems,
        size: 6.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

/// The caster, admitted and connected.
fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, caster());
    online
}

fn world(app: &App) -> &ClientWorld {
    app.world().resource::<OnlineState>().world()
}

fn online(app: &mut App) -> Mut<'_, OnlineState> {
    app.world_mut().resource_mut::<OnlineState>()
}

#[test]
fn a_gem_clicked_with_a_spell_from_the_book_memorizes_it_instead_of_casting() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut state = admitted();
    let mut book = eq_client_core::SpellBook::default();
    book.apply(&SpellUpdate::Slot {
        slot: 3,
        spell_id: 74,
        mode: 0,
    });
    testing::news(&mut state, [eq_client_core::WorldEvent::SpellBook(book)]);
    let mut hand = crate::spellbook::BookHand::default();
    hand.held = Some(crate::spellbook::Entry { slot: 3, spell: 74 });
    app.insert_resource(state)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<GemPress>()
        .init_resource::<HudState>()
        .init_resource::<hotbar::Bindings>()
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<messages::Messages>()
        .init_resource::<action_bar::ActionRequests>()
        .insert_resource(hand)
        .add_systems(Update, actions);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    // The gem holds spell 73, which a click would cast.
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    crate::clicks::testing::click(&mut app, gem);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Memorize {
                gem: 0,
                spell_id: 74,
                ..
            },
            ..
        })
    ));
    assert!(rx.try_recv().is_err());
    assert!(
        app.world()
            .resource::<crate::spellbook::BookHand>()
            .held
            .is_none()
    );
}

/// Synthetic pointer and mouse edges as Bevy presents them to the HUD.
fn hud_pointer(app: &mut App, on: Option<Entity>, button: MouseButton, down: bool) {
    let world = app.world_mut();
    let mut interactions = world.query::<&mut Interaction>();
    for mut interaction in interactions.iter_mut(world) {
        interaction.set_if_neq(Interaction::None);
    }
    if let Some(on) = on {
        if let Some(mut relative) = app.world_mut().get_mut::<RelativeCursorPosition>(on) {
            *relative = RelativeCursorPosition {
                cursor_over: true,
                normalized: Some(Vec2::ZERO),
            };
        }
        *app.world_mut().get_mut::<Interaction>(on).unwrap() =
            if down && button == MouseButton::Left {
                Interaction::Pressed
            } else {
                Interaction::Hovered
            };
    }
    let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if down {
        mouse.press(button);
    } else {
        mouse.release(button);
    }
    app.update();
    let world = app.world_mut();
    world.resource_mut::<ButtonInput<MouseButton>>().clear();
}

#[test]
fn a_gem_casts_as_its_click_is_let_go_and_a_hold_puts_it_on_a_hotbutton_instead() {
    let mut app = crate::testing::app();
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .add_systems(Update, (hotbar::carry::route, actions).chain());
    let gem = app
        .world_mut()
        .spawn((
            SpellGem(0),
            hotbar::Pickable(hotbar::Source::Gem(0)),
            Interaction::None,
        ))
        .id();
    let fifth = app
        .world_mut()
        .spawn((
            hotbar::Slot(4),
            hotbar::Pickable(hotbar::Source::Slot(4)),
            Interaction::None,
        ))
        .id();
    // Bevy marks the control pressed, or the one the button is let go over
    // hovered.
    let button = |app: &mut App, on, down| hud_pointer(app, on, MouseButton::Left, down);
    button(&mut app, Some(gem), true);
    assert!(rx.try_recv().is_err());
    button(&mut app, Some(gem), false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
    testing::pending_cast(&mut online(&mut app), None);
    // Let go off the gem, a quick press casts nothing.
    button(&mut app, Some(gem), true);
    button(&mut app, None, false);
    assert!(rx.try_recv().is_err());
    // Held, the gem casts nothing and its hotkey goes onto the fifth
    // hotbutton; neither press sends. Its stored fifth-gem shortcut comes
    // onto the cursor even though that gem has no memorized spell.
    button(&mut app, Some(gem), true);
    app.world_mut()
        .resource_mut::<hotbar::carry::Presses>()
        .hold_past();
    app.update();
    button(&mut app, None, false);
    button(&mut app, Some(fifth), true);
    button(&mut app, None, false);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        app.world().resource::<hotbar::Bindings>().0[4],
        Some(hotbar::Action::Gem(0))
    );
    assert_eq!(
        app.world().resource::<hotbar::carry::Carry>().hotkey(),
        Some(hotbar::Action::Gem(4))
    );
    button(&mut app, None, true);
    button(&mut app, None, false);
    // The next quick click on the gem casts, and the fifth hotbutton now
    // casts the first gem's spell.
    button(&mut app, Some(gem), true);
    button(&mut app, Some(gem), false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
    testing::pending_cast(&mut online(&mut app), None);
    button(&mut app, Some(fifth), true);
    button(&mut app, Some(fifth), false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
}

/// The caster in the world with the bar's default keys, its actions run and
/// their refusals said, sending into this channel.
fn bar_app(tx: std::sync::mpsc::SyncSender<ClientCommand>) -> App {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<GemPress>()
        .init_resource::<hotbar::Bindings>()
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<messages::Messages>()
        .init_resource::<crate::spellbook::BookHand>()
        .add_systems(Update, (actions, crate::chat::refusals::show).chain());
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    app
}

#[test]
fn dimmed_normal_and_skinned_gems_still_print_the_normal_click_warning() {
    for fallback in [true, false] {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut app = bar_app(tx);
        crate::clicks::testing::install(&mut app);
        let mut player = caster();
        player.spell_refresh_ms = Some([30_000; 8]);
        {
            let mut state = online(&mut app);
            testing::generation(&mut state, eq_client_core::GameDialect::Titanium);
            testing::admit(&mut state, 8, player);
        }
        app.add_systems(
            Update,
            (crate::spell_gems::refresh, crate::spell_gems::pieces)
                .chain()
                .before(actions),
        );
        let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
        if fallback {
            app.world_mut().entity_mut(gem).insert(FallbackGem);
        }
        let icon = app
            .world_mut()
            .spawn((
                crate::spell_gems::GemPiece::Icon,
                Node::default(),
                ImageNode::default(),
            ))
            .id();
        app.world_mut().entity_mut(gem).add_child(icon);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            app.world().get::<ImageNode>(icon).unwrap().color,
            Color::srgba_u8(255, 255, 255, 45)
        );
        crate::clicks::testing::click(&mut app, gem);
        assert!(rx.try_recv().is_err());
        assert!(
            app.world()
                .resource::<ChatState>()
                .newest()
                .contains("Spell available in")
        );
        assert_eq!(world(&app).gem(0), Some(73));
        assert_eq!(
            app.world().get::<Node>(icon).unwrap().display,
            Display::Flex
        );
    }
}

#[test]
fn titanium_locked_gem_clicks_each_print_once_without_casting_or_echoing_a_song_stop() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    crate::clicks::testing::install(&mut app);
    app.insert_resource(messages::Messages::parse(
        "EQST0002\n0 0\n12029 Synthetic gem lock\n",
    ));
    let mut player = caster();
    player.class = Some(8);
    player.spell_refresh_ms = Some([30_000; 8]);
    {
        let mut state = online(&mut app);
        testing::generation(&mut state, eq_client_core::GameDialect::Titanium);
        testing::admit(&mut state, 8, player);
    }
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    let number_of_warnings = |app: &App| {
        app.world()
            .resource::<ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .into_iter()
            .filter(|(_, line)| {
                line.message.text == "Synthetic gem lock"
                    && line.message_type == Some(0x108)
                    && line.source == eq_client_core::chat::Source::Official
            })
            .count()
    };
    for clicks in 1..=3 {
        crate::clicks::testing::click(&mut app, gem);
        assert_eq!(number_of_warnings(&app), clicks);
        assert!(rx.try_recv().is_err());
        assert!(world(&app).casting().pending.is_none());
    }
    testing::news(
        &mut online(&mut app),
        [WorldEvent::CastAnswer(Admitted {
            session_id: 8,
            event: CastAnswer::Singing { spell_id: Some(73) },
        })],
    );
    crate::clicks::testing::click(&mut app, gem);
    assert_eq!(number_of_warnings(&app), 3);
    let sent = rx.try_recv().unwrap();
    let ClientCommand::Casting(Stamped {
        stamp,
        command:
            CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                request_id,
                ..
            },
    }) = sent
    else {
        panic!("wrong song press: {sent:?}");
    };
    assert_eq!(stamp.session_id, 8);
    assert!(world(&app).casting().holds_actions());
    assert!(rx.try_recv().is_err());

    let reply = |event| {
        WorldEvent::CastAnswer(Admitted {
            session_id: 8,
            event,
        })
    };
    testing::news(
        &mut online(&mut app),
        [reply(CastAnswer::Singing { spell_id: None })],
    );
    assert!(world(&app).casting().holds_actions());
    testing::news(
        &mut online(&mut app),
        [reply(CastAnswer::ProducerSettled {
            producer: eq_client_core::CastProducerKey::Gem { request_id },
            outcome: eq_client_core::CastProducerOutcome::NoCastWait,
        })],
    );
    app.update();
    assert_eq!(number_of_warnings(&app), 3);
    assert!(world(&app).casting().singing.is_none());
    assert!(world(&app).casting().pending.is_none());
    assert!(world(&app).casting().cast.is_none());
    assert!(
        !world(&app).casting().holds_actions(),
        "a song stop queues no new cast"
    );
    assert!(rx.try_recv().is_err());
}

fn prepare_empty_gem(app: &mut App, gem: u8, spell_id: u32) {
    use eq_client_core::{BookActionStatus, MemorizationProgress};
    let mut state = online(app);
    testing::book_action(&mut state, BookActionStatus::Preparing);
    testing::news(
        &mut state,
        [WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::Memorization {
                progress: Some(MemorizationProgress {
                    gem,
                    spell_id,
                    remaining: 69,
                    approximate: false,
                }),
            },
        })],
    );
}

#[test]
fn titanium_clicking_the_memorizing_empty_gem_is_silent_until_cancellation() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    crate::clicks::testing::install(&mut app);
    prepare_empty_gem(&mut app, 2, 201);
    let preparing = app.world_mut().spawn((SpellGem(2), Interaction::None)).id();
    let other = app.world_mut().spawn((SpellGem(1), Interaction::None)).id();
    let revision = |app: &App| app.world().resource::<ChatState>().history.revision();
    let initial = revision(&app);
    let progress = world(&app).memorization_progress().copied();
    assert_eq!(world(&app).gem(2), None);
    for _ in 0..2 {
        crate::clicks::testing::click(&mut app, preparing);
        assert_eq!(revision(&app), initial);
        assert_eq!(world(&app).memorization_progress(), progress.as_ref());
        assert!(world(&app).casting().pending.is_none());
        assert!(rx.try_recv().is_err());
    }

    crate::clicks::testing::click(&mut app, other);
    assert!(
        app.world()
            .resource::<ChatState>()
            .newest()
            .contains("Gem 2 is empty")
    );
    assert!(rx.try_recv().is_err());

    testing::book_action(
        &mut online(&mut app),
        eq_client_core::BookActionStatus::Cancelled("Spellbook closed".into()),
    );
    assert!(world(&app).memorization_progress().is_none());
    crate::clicks::testing::click(&mut app, preparing);
    assert!(
        app.world()
            .resource::<ChatState>()
            .newest()
            .contains("Gem 3 is empty")
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn titanium_clicking_the_completed_gem_prints_its_typed_lock_without_casting() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    crate::clicks::testing::install(&mut app);
    app.insert_resource(messages::Messages::parse(
        "EQST0002\n0 0\n12029 Synthetic gem lock\n",
    ));
    let mut fields = ["0"; 120];
    fields[0] = "201";
    fields[1] = "Synthetic spell";
    fields[15] = "30000";
    app.insert_resource(crate::spellbook::SpellNames::parse(&fields.join("^")));
    prepare_empty_gem(&mut app, 2, 201);
    app.world_mut()
        .resource_scope(|world, mut state: Mut<OnlineState>| {
            testing::news_with(
                &mut state,
                [
                    WorldEvent::Spell(SpellUpdate::Slot {
                        slot: 2,
                        spell_id: 201,
                        mode: 1,
                    }),
                    WorldEvent::BookAction(eq_client_core::BookActionStatus::Confirmed),
                ],
                world.resource::<crate::spellbook::SpellNames>(),
            );
        });
    app.add_systems(Update, crate::online::tick.before(actions));
    let gem = app.world_mut().spawn((SpellGem(2), Interaction::None)).id();
    crate::clicks::testing::click(&mut app, gem);
    assert_eq!(world(&app).gem(2), Some(201));
    assert!(world(&app).memorization_progress().is_none());
    assert!(world(&app).casting().pending.is_none());
    assert!(
        world(&app)
            .casting()
            .gem_cast_wait(2, 201, None, std::time::Instant::now())
            .is_some_and(|wait| !wait.is_zero())
    );
    let chat = app.world().resource::<ChatState>();
    let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
    assert_eq!(lines.len(), 1);
    let (_, line) = &lines[0];
    assert_eq!(line.message.text, "Synthetic gem lock");
    assert_eq!(line.message_type, Some(0x108));
    assert_eq!(line.source, eq_client_core::chat::Source::Official);
    assert!(rx.try_recv().is_err());
}

#[test]
fn titanium_memorizing_refuses_a_carried_spell_but_a_normal_gem_stands_and_casts() {
    use eq_client_core::{BookActionStatus, MemorizationProgress, Posture, PostureState};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    crate::clicks::testing::install(&mut app);
    let carried = crate::spellbook::Entry {
        slot: 2,
        spell: 202,
    };
    app.world_mut()
        .resource_mut::<crate::spellbook::BookHand>()
        .held = Some(carried);
    let initial = MemorizationProgress {
        gem: 1,
        spell_id: 201,
        remaining: 69,
        approximate: false,
    };
    testing::book_action(&mut online(&mut app), BookActionStatus::Preparing);
    testing::news(
        &mut online(&mut app),
        [
            WorldEvent::Posture {
                spawn_id: 12,
                posture: PostureState::Sitting,
            },
            WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event: CastAnswer::Memorization {
                    progress: Some(initial),
                },
            }),
        ],
    );
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    let feedback = app.world().resource::<ChatState>().history.revision();
    crate::clicks::testing::click(&mut app, gem);
    assert_eq!(
        app.world().resource::<ChatState>().history.revision(),
        feedback
    );
    assert_eq!(
        app.world().resource::<crate::spellbook::BookHand>().held,
        Some(carried)
    );
    assert!(rx.try_recv().is_err());

    app.world_mut()
        .resource_mut::<crate::spellbook::BookHand>()
        .held = None;
    crate::clicks::testing::click(&mut app, gem);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                spawn_id: 12,
                posture: Posture::Standing
            },
            ..
        }))
    ));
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
    assert!(rx.try_recv().is_err());
    assert_eq!(world(&app).memorization_progress(), Some(&initial));
    assert!(world(&app).casting().pending.is_none());
    assert_eq!(world(&app).posture(12), Some(PostureState::Sitting));
}

/// Presses one key alone.
fn tap(app: &mut App, key: KeyCode) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    keys.press(key);
    app.update();
}

#[test]
fn native_sit_stand_chord_uses_reported_posture_and_respects_typing() {
    use eq_client_core::{Posture, PostureState};
    for client in [
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::ui::InstalledClient::EqMac,
    ] {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut app = bar_app(tx);
        app.insert_resource(crate::keys::KeyMap::for_client(client));
        let chord = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::KeyS);
            app.update();
        };
        for (reported, wanted) in [
            (PostureState::Standing, Posture::Sitting),
            (PostureState::Sitting, Posture::Standing),
            (PostureState::Ducking, Posture::Sitting),
        ] {
            testing::news(
                &mut online(&mut app),
                [WorldEvent::Posture {
                    spawn_id: 12,
                    posture: reported,
                }],
            );
            chord(&mut app);
            assert!(
                matches!(rx.try_recv(), Ok(ClientCommand::Posture(Stamped { command: PostureCommand::Set { posture, .. }, .. })) if posture == wanted)
            );
            // A key does not manufacture the server's changed posture.
            assert_eq!(
                app.world().resource::<OnlineState>().world().posture(12),
                Some(reported)
            );
        }
        app.world_mut()
            .resource_mut::<crate::keys::Typing>()
            .composing = true;
        chord(&mut app);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn the_duck_key_toggles_between_standing_and_ducking_and_leaves_other_stances() {
    use eq_client_core::{Posture, PostureState};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Duck,
        crate::keys::Chord::key(KeyCode::KeyC),
    );
    // Titanium 0x4619cd case 0x4623b1 and EQMac 0x54050c: a key-down ducks
    // a standing player and stands a ducking one (audit D1). The key acts
    // only from standing or ducking (read R19, key command 0xc), so it
    // leaves a sitting, lying or looting player alone and sends nothing.
    for (reported, wanted) in [
        (PostureState::Standing, Some(Posture::Ducking)),
        (PostureState::Ducking, Some(Posture::Standing)),
        (PostureState::Sitting, None),
        (PostureState::Lying, None),
        (PostureState::Looting, None),
    ] {
        testing::news(
            &mut online(&mut app),
            [WorldEvent::Posture {
                spawn_id: 12,
                posture: reported,
            }],
        );
        tap(&mut app, KeyCode::KeyC);
        match wanted {
            Some(wanted) => assert!(
                matches!(rx.try_recv(), Ok(ClientCommand::Posture(Stamped { command: PostureCommand::Set { posture, .. }, .. })) if posture == wanted),
                "{reported:?}"
            ),
            None => assert!(rx.try_recv().is_err(), "{reported:?}"),
        }
    }
}

#[test]
fn a_hotbuttons_sit_and_stand_send_the_postures_their_keys_send_and_say_a_refusal_once() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    // The bar's ninth and tenth slots hold Sit and Stand by default, which
    // run `/sit` and `/stand`. Direct posture keys are explicit user choices.
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Sit,
        crate::keys::Chord::key(KeyCode::KeyX),
    );
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Stand,
        crate::keys::Chord::key(KeyCode::KeyV),
    );
    for (slot, key, wanted) in [
        (
            KeyCode::Digit9,
            KeyCode::KeyX,
            eq_client_core::Posture::Sitting,
        ),
        (
            KeyCode::Digit0,
            KeyCode::KeyV,
            eq_client_core::Posture::Standing,
        ),
    ] {
        for pressed in [slot, key] {
            tap(&mut app, pressed);
            let sent = rx.try_recv().unwrap();
            assert!(
                matches!(
                    sent,
                    ClientCommand::Posture(Stamped { stamp: Stamp { session_id: 7, .. }, command: PostureCommand::Set { spawn_id: 12, posture, .. } }) if posture == wanted
                ),
                "{pressed:?}: {sent:?}"
            );
            assert!(rx.try_recv().is_err());
        }
    }
    // With no session to take it, the hotbutton's Sit is refused, and the
    // refusal is the one line said, though the outbox says it too.
    let lines = |app: &App| {
        let chat = app.world().resource::<ChatState>();
        chat.history.lines(eq_client_core::chat::ChatTab::All).len()
    };
    let before = lines(&app);
    app.insert_resource(Outbox::new(None));
    tap(&mut app, KeyCode::Digit9);
    assert_eq!(lines(&app), before + 1);
    assert_eq!(
        app.world().resource::<ChatState>().newest(),
        crate::outbox::Refusal::Offline.text()
    );
}

#[test]
fn a_hotbuttons_camp_and_group_kinds_send_what_their_buttons_send() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    let kinds = [
        hotbar::Action::Camp,
        hotbar::Action::Follow,
        hotbar::Action::Disband,
    ];
    let mut bindings = hotbar::Bindings::default();
    for (slot, kind) in bindings.0.iter_mut().zip(kinds) {
        *slot = Some(kind);
    }
    app.insert_resource(bindings);
    // Camping sits first, as `/camp` does.
    tap(&mut app, KeyCode::Digit1);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: eq_client_core::Posture::Sitting,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Leave(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: LeaveCommand::Camp
        })
    ));
    // Follow follows the target on foot, which movement starts; it sends
    // nothing of its own.
    tap(&mut app, KeyCode::Digit2);
    assert!(rx.try_recv().is_err());
    assert!(
        app.world_mut()
            .resource_mut::<eq_client_state::asks::Asks>()
            .take::<crate::motion::Follow>()
            .is_some()
    );
    tap(&mut app, KeyCode::Digit3);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Group(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: GroupCommand::Disband
        })
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn the_actions_follow_hotbutton_accepts_an_invitation_without_starting_movement() {
    use eq_client_core::group::{GroupUpdate, InvitationId, InvitationKind};
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let mut app = bar_app(tx);
    app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::AcceptGroup);
    tap(&mut app, KeyCode::Digit1);
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
    let id = InvitationId::new(2);
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Group(GroupUpdate::Invited {
            inviter: "Leader".into(),
            player: "Example".into(),
            kind: InvitationKind::Initial,
            id,
        })],
    );
    tap(&mut app, KeyCode::Digit1);
    let ClientCommand::Group(accepted) = rx.try_recv().unwrap() else {
        panic!("expected a group acceptance");
    };
    assert_eq!(accepted.stamp.session_id, 7);
    assert_eq!(
        accepted.command,
        GroupCommand::Follow {
            inviter: "Leader".into(),
            invitation_id: id,
        }
    );
    assert!(
        app.world()
            .resource::<eq_client_state::asks::Asks>()
            .waiting::<crate::motion::Follow>()
            .is_none()
    );
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn keep_camping_when_hit_hotbutton_starts_the_normal_countdown_seated() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    app.init_resource::<crate::options::OptionsState>();
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::KeepCampingWhenHit, true);
    app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::Camp);
    tap(&mut app, KeyCode::Digit1);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: eq_client_core::Posture::Sitting,
                ..
            },
            ..
        }))
    ));
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Leave(Stamped {
            command: LeaveCommand::CampKeepingSeat,
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn opted_in_camp_hotbutton_sends_no_sit_and_flight_duck_sends_no_posture() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    app.init_resource::<crate::options::OptionsState>();
    {
        let mut options = app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>();
        options
            .options
            .qol
            .set(eq_client_core::qol::Fix::ExitAtOnce, true);
        options.options.qol.set(eq_client_core::qol::Fix::Fly, true);
    }
    app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::Camp);
    tap(&mut app, KeyCode::Digit1);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Leave(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: LeaveCommand::AtOnce
        }))
    ));
    assert!(rx.try_recv().is_err());
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Duck,
        crate::keys::Chord::key(KeyCode::KeyC),
    );
    tap(&mut app, KeyCode::KeyC);
    assert!(
        rx.try_recv().is_err(),
        "flight owns Duck without changing posture"
    );
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::Fly, false);
    tap(&mut app, KeyCode::KeyC);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: eq_client_core::Posture::Ducking,
                ..
            },
            ..
        }))
    ));
}

#[test]
fn estimated_resource_bars_fill_and_clear_with_their_maxima() {
    let mut app = App::new();
    let mut state = OnlineState::new(true);
    testing::resources(&mut state, 10, 15);
    app.insert_resource(HudState {
        resource_estimate: Some((20, 20)),
        ..Default::default()
    })
    .insert_resource(state)
    .init_resource::<crate::spellbook::SpellNames>()
    .init_resource::<messages::Messages>()
    .add_systems(Update, update);
    let mana = app
        .world_mut()
        .spawn((Text::default(), HudLabel::Stat(super::Stat::Mana)))
        .id();
    let fill = app
        .world_mut()
        .spawn((Node::default(), HudFill(super::Stat::Mana)))
        .id();
    let stamina = app
        .world_mut()
        .spawn((Node::default(), HudFill(super::Stat::Stamina)))
        .id();
    app.update();
    assert_eq!(app.world().get::<Text>(mana).unwrap().0, "10 / ~20");
    assert_eq!(app.world().get::<Node>(fill).unwrap().width, percent(50));
    assert_eq!(app.world().get::<Node>(stamina).unwrap().width, percent(75));
    app.world_mut().resource_mut::<HudState>().resource_estimate = None;
    app.update();
    assert_eq!(app.world().get::<Text>(mana).unwrap().0, "10 / ?");
    assert_eq!(app.world().get::<Node>(fill).unwrap().width, percent(0));
}

#[test]
fn current_resources_do_not_claim_an_unknown_maximum_or_percentage() {
    let mut app = App::new();
    let mut state = OnlineState::new(true);
    testing::resources(&mut state, 25, 20);
    app.init_resource::<HudState>()
        .insert_resource(state)
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<messages::Messages>()
        .add_systems(Update, update);
    let mana = app
        .world_mut()
        .spawn((Text::default(), HudLabel::Stat(super::Stat::Mana)))
        .id();
    let stamina = app
        .world_mut()
        .spawn((Text::default(), HudLabel::Stat(super::Stat::Stamina)))
        .id();
    app.update();
    assert_eq!(app.world().get::<Text>(mana).unwrap().0, "25 / ?");
    assert_eq!(app.world().get::<Text>(stamina).unwrap().0, "20 / ?");
    testing::news(&mut online(&mut app), [WorldEvent::Mana(0)]);
    app.update();
    assert_eq!(app.world().get::<Text>(mana).unwrap().0, "0 / ?");
}

#[test]
fn interruption_label_uses_local_text_then_expires() {
    let mut app = App::new();
    let interrupted = |message_id| SpellUpdate::Interrupted {
        caster_id: 12,
        message_id,
        caster_name: None,
    };
    let mut state = admitted();
    testing::spell(&mut state, interrupted(73));
    app.init_resource::<HudState>()
        .insert_resource(state)
        .init_resource::<crate::spellbook::SpellNames>()
        .insert_resource(messages::Messages::parse(
            "EQST0002\n0 1\n73 Synthetic failure",
        ))
        .add_systems(Update, update);
    let label = app
        .world_mut()
        .spawn((Text::default(), HudLabel::Casting))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Text>(label).unwrap().0,
        "Synthetic failure"
    );
    testing::spell(&mut online(&mut app), interrupted(99));
    app.update();
    assert!(
        app.world()
            .get::<Text>(label)
            .unwrap()
            .0
            .contains("server reason 99")
    );
    let long_ago = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(4))
        .unwrap();
    testing::news_at(
        &mut online(&mut app),
        [WorldEvent::Spell(interrupted(73))],
        long_ago,
    );
    app.update();
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "");
}

#[test]
fn pending_cast_is_labelled_as_awaiting_and_cleared_on_reset() {
    let mut app = App::new();
    let mut state = admitted();
    testing::pending_cast(&mut state, Some(73));
    app.init_resource::<HudState>()
        .insert_resource(state)
        .insert_resource(crate::spellbook::SpellNames::parse("73^Synthetic spell"))
        .init_resource::<messages::Messages>()
        .add_systems(Update, update);
    let label = app
        .world_mut()
        .spawn((Text::default(), HudLabel::Casting))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Text>(label).unwrap().0,
        "Awaiting cast acknowledgement | Synthetic spell"
    );
    // A dropped connection forgets the request.
    testing::connect(&mut online(&mut app), false);
    app.update();
    assert_eq!(app.world().get::<Text>(label).unwrap().0, "");
}

#[test]
fn spell_hover_tracks_live_gem_contents_and_clears_when_pointer_leaves() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut state = OnlineState::new(true);
    let mut player = caster();
    player.memorized_spells[0] = Some(42);
    testing::admit(&mut state, 7, player);
    app.init_resource::<HudState>()
        .insert_resource(state)
        .insert_resource(crate::spellbook::SpellNames::parse("42^Synthetic spell"))
        .add_systems(Update, spell_details);
    let gem = app
        .world_mut()
        .spawn((
            SpellGem(0),
            Interaction::Hovered,
            BackgroundColor::default(),
        ))
        .id();
    let details = app.world_mut().spawn((SpellDetails, Text::default())).id();
    app.update();
    let text = &app.world().get::<Text>(details).unwrap().0;
    assert!(text.contains("Synthetic spell"));
    // The gem's key is in its tooltip, written from the key map.
    assert!(!text.contains("Alt+1"));
    assert!(text.contains("timing unavailable"));
    // The server empties the gem.
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Slot {
            slot: 0,
            spell_id: 42,
            mode: 2,
        },
    );
    app.update();
    assert!(
        app.world()
            .get::<Text>(details)
            .unwrap()
            .0
            .contains("Gem 1 is empty")
    );
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    app.update();
    assert_eq!(app.world().get::<Text>(details).unwrap().0, "");
}

#[test]
fn gems_and_action_slots_name_their_keys_from_the_key_map() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut online = OnlineState::new(true);
    let mut player = caster();
    player.memorized_spells = [None; 8];
    player.memorized_spells[1] = Some(42);
    testing::admit(&mut online, 7, player);
    let mut bindings = hotbar::Bindings::default();
    bindings.0[3] = None;
    app.insert_resource(online)
        .insert_resource(crate::spellbook::SpellNames::parse("42^Synthetic spell"))
        .insert_resource(bindings)
        .add_systems(Update, key_help);
    let gem = app.world_mut().spawn(SpellGem(0)).id();
    let memorized = app.world_mut().spawn(SpellGem(1)).id();
    let slot = app.world_mut().spawn(hotbar::Slot(1)).id();
    let spellless = app.world_mut().spawn(hotbar::Slot(2)).id();
    let empty = app.world_mut().spawn(hotbar::Slot(3)).id();
    app.update();
    let tooltip = |entity| {
        app.world()
            .get::<crate::tooltip::Tooltip>(entity)
            .unwrap()
            .0
            .clone()
    };
    assert_eq!(tooltip(gem), "Alt+1: cast");
    // A gem with a spell names it first, and a hold picks it up.
    assert_eq!(
        tooltip(memorized),
        "Synthetic spell
Alt+2: cast | Right-click: forget | Hold: pick up"
    );
    // A stored shortcut can be picked up even if its gem is currently empty.
    assert_eq!(tooltip(slot), "2: use | Hold: pick up");
    assert_eq!(tooltip(spellless), "3: use | Hold: pick up");
    assert_eq!(tooltip(empty), "4: use");
}

#[test]
fn right_click_does_not_forget_an_empty_or_replaced_gem() {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    let empty = app.world_mut().spawn((SpellGem(1), Interaction::None)).id();
    let right = |app: &mut App, on, down| hud_pointer(app, on, MouseButton::Right, down);

    right(&mut app, Some(empty), true);
    right(&mut app, Some(empty), false);
    right(&mut app, None, true);
    right(&mut app, Some(gem), false);
    right(&mut app, Some(gem), true);
    right(&mut app, None, false);
    assert!(rx.try_recv().is_err());

    right(&mut app, Some(gem), true);
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Slot {
            slot: 0,
            spell_id: 74,
            mode: 1,
        },
    );
    right(&mut app, Some(gem), false);
    assert!(rx.try_recv().is_err());

    right(&mut app, Some(gem), true);
    assert!(rx.try_recv().is_err());
    right(&mut app, Some(gem), false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Forget {
                gem: 0,
                spell_id: 74,
                ..
            },
            ..
        })
    ));
    right(&mut app, Some(gem), true);
    right(&mut app, Some(gem), false);
    assert!(rx.try_recv().is_err());
    assert_eq!(world(&app).gem(0), Some(74));
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the ordered UI interaction scenario together"
)]
fn gem_clicks_cast_or_forget_without_predicting_slots_and_chat_blocks_actions() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    app.insert_resource(admitted())
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(crate::slash_commands::all())
        .init_resource::<GemPress>()
        .init_resource::<HudState>()
        .init_resource::<hotbar::Bindings>()
        .init_resource::<crate::spellbook::SpellNames>()
        .init_resource::<crate::ViewerSettings>()
        .init_resource::<messages::Messages>()
        .init_resource::<crate::spellbook::BookHand>()
        .add_systems(Update, actions);
    crate::clicks::testing::install(&mut app);
    app.world_mut().spawn((
        Window {
            focused: true,
            ..default()
        },
        bevy::window::PrimaryWindow,
    ));
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    crate::clicks::testing::click(&mut app, gem);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                target_id: 0,
                ..
            }
        })
    ));
    let bar = app
        .world_mut()
        .spawn((hotbar::Slot(0), Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, bar);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
    *app.world_mut().get_mut::<Interaction>(bar).unwrap() = Interaction::None;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Digit9);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                posture: eq_client_core::Posture::Sitting,
                ..
            },
            ..
        })
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let press = |app: &mut App| crate::clicks::testing::click(app, gem);
    let forget = |app: &mut App| {
        hud_pointer(app, Some(gem), MouseButton::Right, true);
        hud_pointer(app, Some(gem), MouseButton::Right, false);
    };
    let feedback = |app: &App| app.world().resource::<ChatState>().newest();
    // A submitted request blocks another click even before a server Begin notification.
    // The program's gem click and right click say nothing for it (reads
    // R49-34 d, h).
    testing::pending_cast(&mut online(&mut app), Some(73));
    let said = feedback(&app);
    press(&mut app);
    assert!(rx.try_recv().is_err());
    assert_eq!(feedback(&app), said);
    forget(&mut app);
    assert!(rx.try_recv().is_err());
    assert_eq!(feedback(&app), said);
    testing::pending_cast(&mut online(&mut app), None);
    // A server-confirmed cast blocks a cast, but never predicts a new slot.
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Began {
            caster_id: 12,
            spell_id: 73,
            duration_ms: 2000,
        },
    );
    // A left click clears a melody even when its cast is refused (0x47e8e0
    // before 0x4ecb56, read R49-34 d).
    assert_eq!(online(&mut app).start_melody(vec![0, 1]), Some(0));
    press(&mut app);
    assert!(rx.try_recv().is_err());
    assert!(feedback(&app).contains("Already casting"));
    assert_eq!(world(&app).casting().melody.gems(), &[] as &[u8]);
    // A right click forgets at once all the same: the program tests only
    // for a pending request (read R49-34 d).
    forget(&mut app);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Forget { spell_id: 73, .. },
            ..
        })
    ));
    // The book holds one edit until its answer; this one is refused, so the
    // gem keeps its spell for the steps below.
    app.world().resource::<crate::outbox::Outbox>().book_news(
        &WorldEvent::BookAction(eq_client_core::BookActionStatus::Rejected("Refused".into())),
        Some(7),
    );
    // While the session says a Bard sings that song, a press goes to it:
    // the session stops the song (read R49-21c).
    testing::news(
        &mut online(&mut app),
        [WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::Singing { spell_id: Some(73) },
        })],
    );
    // The press also clears a melody (0x47e8e0, read R49-33 c).
    assert_eq!(online(&mut app).start_melody(vec![0, 1]), Some(0));
    press(&mut app);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { spell_id: 73, .. },
            ..
        })
    ));
    assert_eq!(world(&app).casting().melody.gems(), &[] as &[u8]);
    testing::news(
        &mut online(&mut app),
        [WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::Singing { spell_id: None },
        })],
    );
    testing::news(
        &mut online(&mut app),
        [WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::SongStopUnconfirmed { spell_id: Some(73) },
        })],
    );
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    press(&mut app);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            },
            ..
        })
    ));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Began {
            caster_id: 12,
            spell_id: 73,
            duration_ms: 2000,
        },
    );
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Mana {
            spell_id: 73,
            keep_casting: false,
        },
    );
    let mut fields = vec!["0"; 16];
    fields[0] = "73";
    fields[1] = "Synthetic spell";
    fields[15] = "30000";
    let names = crate::spellbook::SpellNames::parse(&fields.join("^"));
    let now = std::time::Instant::now();
    {
        let mut state = online(&mut app);
        // A refresh for a changed slot cannot start a timer for an unrelated spell.
        let refresh = |spell_id| SpellUpdate::BarRefresh {
            slot: 0,
            spell_id,
            reduction_ms: 0,
        };
        testing::news_at(&mut state, [WorldEvent::Spell(refresh(74))], now);
        state.tick(now, &names);
        assert_eq!(
            state.world().casting().gem_wait(0, 73, None, now),
            Some(std::time::Duration::ZERO)
        );
        testing::news_at(&mut state, [WorldEvent::Spell(refresh(73))], now);
        state.tick(now, &names);
    }
    press(&mut app);
    assert!(rx.try_recv().is_err());
    forget(&mut app);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::Spellbook(Stamped {
            stamp: Stamp { session_id: 7, .. },
            command: SpellbookCommand::Forget {
                gem: 0,
                spell_id: 73,
                ..
            }
        })
    ));
    assert_eq!(world(&app).player().unwrap().memorized_spells[0], Some(73));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    forget(&mut app);
    assert!(rx.try_recv().is_err());
    // A dropped connection forgets the gem timers.
    testing::connect(&mut online(&mut app), false);
    assert_eq!(
        world(&app)
            .casting()
            .gem_wait(0, 73, None, std::time::Instant::now()),
        Some(std::time::Duration::ZERO)
    );
    // Requests go out only while the player is in the world.
    testing::connect(&mut online(&mut app), true);
    let player = world(&app).player().cloned().unwrap();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let sender = Outbox::new(Some(sender));
    let mut chat = ChatState::default();
    let request = |gem, target_id| requests::Request {
        gem,
        target: Ok(target_id),
        forgetting: false,
        stopped: false,
        linked_timer: None,
        checks: requests::CastChecks::default(),
    };
    let messages = messages::Messages::default();
    requests::spell(
        &mut chat,
        world(&app),
        &player,
        &sender,
        &request(1, 12),
        (&messages, &crate::keys::KeyMap::default()),
        Vec::new,
    );
    assert!(chat.newest().contains("Gem 2 is empty"));
    let said = chat.history.lines(eq_client_core::chat::ChatTab::All).len();
    assert!(receiver.try_recv().is_err());
    requests::spell(
        &mut chat,
        world(&app),
        &player,
        &sender,
        &request(0, 99),
        (&messages, &crate::keys::KeyMap::default()),
        Vec::new,
    );
    // A request sent says nothing, and never claims a cast the server has
    // not answered.
    assert_eq!(
        chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
        said
    );
    assert!(world(&app).casting().pending.is_none());
    assert!(world(&app).casting().cast.is_none());
    requests::spell(
        &mut chat,
        world(&app),
        &player,
        &sender,
        &request(0, 99),
        (&messages, &crate::keys::KeyMap::default()),
        Vec::new,
    );
    // The outbox refuses a full queue and says why itself.
    assert_eq!(sender.take_refused(), [crate::outbox::Refusal::Busy]);
    assert!(matches!(
        receiver.try_recv().unwrap(),
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { target_id: 99, .. },
            ..
        })
    ));
    assert!(receiver.try_recv().is_err());
    drop(receiver);
    requests::spell(
        &mut chat,
        world(&app),
        &player,
        &sender,
        &request(0, 99),
        (&messages, &crate::keys::KeyMap::default()),
        Vec::new,
    );
    assert_eq!(sender.take_refused(), [crate::outbox::Refusal::Ended]);
}

#[test]
fn a_cast_short_of_mana_goes_to_the_server_as_the_programs_does() {
    // The program compares no mana before it sends (read R49-34 g); the
    // server's answer ends the cast (chat tests).
    let player = caster();
    let mut online = admitted();
    testing::resources(&mut online, 0, 0);
    let request = requests::Request {
        gem: 0,
        target: Ok(12),
        forgetting: false,
        stopped: false,
        linked_timer: None,
        checks: requests::CastChecks::default(),
    };
    assert_eq!(online.world().vitals().mana, Some(0));
    assert_eq!(
        requests::check(
            online.world(),
            &player,
            &request,
            (
                &messages::Messages::default(),
                &crate::keys::KeyMap::default()
            ),
            std::time::Instant::now(),
        )
        .map(|checked| checked.spell_id),
        Ok(73)
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Walk the program's checks in their order in one scenario"
)]
fn a_gem_cast_meets_the_programs_checks_in_its_order() {
    use eq_client_core::{PostureState, control::StunState};
    let mut player = caster();
    player.level = 10;
    let messages = messages::Messages::default();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, player.clone());
    let posture = |online: &mut OnlineState, posture| {
        testing::news(
            online,
            [WorldEvent::Posture {
                spawn_id: 12,
                posture,
            }],
        );
    };
    let request = |checks| requests::Request {
        gem: 0,
        target: Ok(12),
        forgetting: false,
        stopped: false,
        linked_timer: None,
        checks,
    };
    let check = |online: &OnlineState, checks| {
        requests::check(
            online.world(),
            &player,
            &request(checks),
            (&messages, &crate::keys::KeyMap::default()),
            std::time::Instant::now(),
        )
    };
    let words = |result: Result<requests::Checked, Option<requests::Feedback>>| {
        result.map_err(|feedback| feedback.map(|feedback| feedback.said.words.text))
    };
    let plain = requests::CastChecks::default();
    let standing = requests::Checked {
        spell_id: 73,
        target: Ok(12),
        aimed: true,
        stand_first: false,
    };
    assert_eq!(words(check(&online, plain)), Ok(standing));
    // Sitting: stands first with Allow Auto Stand, else the server decides.
    posture(&mut online, PostureState::Sitting);
    let auto_stand = requests::CastChecks {
        auto_stand: true,
        ..plain
    };
    assert_eq!(
        words(check(&online, auto_stand)),
        Ok(requests::Checked {
            stand_first: true,
            ..standing
        })
    );
    assert_eq!(words(check(&online, plain)), Ok(standing));
    // The level below the spell's for the class, 255 for none.
    posture(&mut online, PostureState::Standing);
    for level in [11, u8::MAX] {
        let checks = requests::CastChecks {
            spell_level: Some(level),
            ..plain
        };
        assert_eq!(
            words(check(&online, checks)),
            Err(Some("Your level is too low for that spell.".into()))
        );
    }
    let at_level = requests::CastChecks {
        spell_level: Some(10),
        ..plain
    };
    assert_eq!(words(check(&online, at_level)), Ok(standing));
    // Crouched refuses a spell but not a song.
    posture(&mut online, PostureState::Ducking);
    assert_eq!(
        words(check(&online, plain)),
        Err(Some("You must be standing to cast that.".into()))
    );
    let song = requests::CastChecks {
        song: true,
        ..plain
    };
    assert_eq!(words(check(&online, song)), Ok(standing));
    // Stunned comes before the level and the ducking.
    testing::news(
        &mut online,
        [WorldEvent::ControlAnswer(Admitted {
            session_id: 1,
            event: ControlAnswer::Stun {
                revision: 1,
                state: StunState::Stunned,
            },
        })],
    );
    let everything = requests::CastChecks {
        spell_level: Some(60),
        ..plain
    };
    assert_eq!(
        words(check(&online, everything)),
        Err(Some("You are stunned.".into()))
    );
    // The gem click's own tests come first (read R49-34 h): a request the
    // server hasn't answered makes it do nothing, saying nothing...
    testing::pending_cast(&mut online, Some(73));
    assert_eq!(words(check(&online, everything)), Err(None));
    // ...and a cast under way says 0x2efd, here in our words.
    testing::spell(
        &mut online,
        SpellUpdate::Began {
            caster_id: 12,
            spell_id: 73,
            duration_ms: 2000,
        },
    );
    assert!(matches!(
        words(check(&online, everything)),
        Err(Some(text)) if text.starts_with("Already casting")
    ));
}

#[test]
fn titaniums_sit_toggle_stands_a_lying_or_looting_player_and_the_mac_clients_leaves_them() {
    use eq_client_core::{GameDialect, Posture, PostureState};
    for (posture, titanium, eqmac) in [
        (None, Some(Posture::Sitting), Some(Posture::Sitting)),
        (
            Some(PostureState::Standing),
            Some(Posture::Sitting),
            Some(Posture::Sitting),
        ),
        (
            Some(PostureState::Ducking),
            Some(Posture::Sitting),
            Some(Posture::Sitting),
        ),
        (
            Some(PostureState::Sitting),
            Some(Posture::Standing),
            Some(Posture::Standing),
        ),
        (Some(PostureState::Lying), Some(Posture::Standing), None),
        (Some(PostureState::Looting), Some(Posture::Standing), None),
        (Some(PostureState::Frozen), None, None),
    ] {
        assert_eq!(
            toggled_seat(posture, GameDialect::Titanium),
            titanium,
            "{posture:?}"
        );
        assert_eq!(
            toggled_seat(posture, GameDialect::EqMac),
            eqmac,
            "{posture:?}"
        );
    }
}

#[test]
fn titaniums_sit_toggle_refuses_under_a_mesmerize() {
    use eq_client_core::{Buff, BuffUpdate, Posture, PostureState};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    app.insert_resource(crate::keys::KeyMap::for_client(
        eq_client_assets::ui::InstalledClient::Titanium,
    ));
    app.insert_resource(messages::Messages::parse(
        "EQST0002\n0 0\n12368 You can't do that while mesmerized.\n",
    ));
    let mut fields = vec!["0"; 183];
    fields[0] = "42";
    fields[1] = "Synthetic mesmerize";
    fields[86..98].fill("254");
    fields[86] = "31";
    app.insert_resource(crate::spellbook::SpellNames::parse(&fields.join("^")));
    let chord = |app: &mut App| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyS);
        app.update();
    };
    testing::news(
        &mut online(&mut app),
        [WorldEvent::Posture {
            spawn_id: 12,
            posture: PostureState::Lying,
        }],
    );
    chord(&mut app);
    assert!(
        matches!(rx.try_recv(), Ok(ClientCommand::Posture(Stamped { command: PostureCommand::Set { posture, .. }, .. })) if posture == Posture::Standing)
    );
    testing::news(
        &mut online(&mut app),
        [
            WorldEvent::BuffSnapshot(Vec::new()),
            WorldEvent::Buff(BuffUpdate {
                applies: eq_client_core::buffs::Applies::Received,
                record_type: 2,
                entity_id: 12,
                slot: 0,
                spell_id: 42,
                buff: Some(Buff {
                    spell_id: 42,
                    caster_level: 20,
                    bard_modifier: 10,
                    effect_type: 2,
                    duration_ticks: 10,
                    counters: 0,
                    caster_id: 30,
                }),
            }),
        ],
    );
    chord(&mut app);
    assert!(rx.try_recv().is_err(), "refused");
    let chat = app.world().resource::<ChatState>();
    assert!(chat.newest().contains("mesmerized"), "{}", chat.newest());
}

#[test]
fn pending_asks_hold_hotbuttons_but_direct_gems_are_silent_and_release_is_admitted() {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let mut app = bar_app(tx);
    crate::clicks::testing::install(&mut app);
    testing::generation(&mut online(&mut app), eq_client_core::GameDialect::Titanium);
    testing::admit(&mut online(&mut app), 8, caster());
    let mut bindings = hotbar::Bindings::default();
    bindings.0[0] = Some(hotbar::Action::Disband);
    app.insert_resource(bindings);
    app.insert_resource(messages::Messages::parse(
        "EQST0002\n0 0\n12084 Held hotbutton\n",
    ));
    let gem = app.world_mut().spawn((SpellGem(0), Interaction::None)).id();
    testing::pending_asks(&mut online(&mut app), 8, 2);
    crate::clicks::testing::click(&mut app, gem);
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::All)
            .len(),
        0
    );
    for (session, count) in [(8, 1), (7, 0)] {
        testing::pending_asks(&mut online(&mut app), session, count);
        tap(&mut app, KeyCode::Digit1);
        assert!(rx.try_recv().is_err());
        assert!(world(&app).ability_reply_pending());
    }
    let lines = app
        .world()
        .resource::<ChatState>()
        .history
        .lines(eq_client_core::chat::ChatTab::All);
    assert_eq!(lines.len(), 2);
    assert!(
        lines.iter().all(
            |(_, line)| line.message.text == "Held hotbutton" && line.message_type == Some(273)
        )
    );
    testing::pending_asks(&mut online(&mut app), 8, 0);
    tap(&mut app, KeyCode::Digit1);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Group(Stamped {
            command: GroupCommand::Disband,
            ..
        }))
    ));
}

fn casting_hotbar_fixture(
    enabled: bool,
    pending: bool,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>, Entity) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut app = bar_app(sender);
    crate::clicks::testing::install(&mut app);
    app.init_resource::<crate::options::OptionsState>();
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ActWhileCasting, enabled);
    testing::generation(&mut online(&mut app), eq_client_core::GameDialect::Titanium);
    testing::admit(&mut online(&mut app), 7, caster());
    testing::casting_options(&mut online(&mut app), enabled);
    testing::spell(
        &mut online(&mut app),
        SpellUpdate::Began {
            caster_id: 12,
            spell_id: 73,
            duration_ms: 10000,
        },
    );
    testing::pending_cast(&mut online(&mut app), pending.then_some(74));
    let cell = app
        .world_mut()
        .spawn((hotbar::Slot(0), Interaction::None))
        .id();
    (app, receiver, cell)
}

fn trigger_hotbar(app: &mut App, cell: Entity, mouse: bool) {
    if mouse {
        crate::clicks::testing::click(app, cell);
    } else {
        tap(app, KeyCode::Digit1);
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

fn social_casting_fixture(
    enabled: bool,
    pending: bool,
) -> (App, std::sync::mpsc::Receiver<ClientCommand>, Entity) {
    let (mut app, receiver, cell) = casting_hotbar_fixture(enabled, pending);
    let (social, bindings) = crate::socials::State::bound_for_test(
        "/social set Test | /pet attack | /attack | /say Cast social control",
    );
    app.insert_resource(social)
        .insert_resource(bindings)
        .init_resource::<Time<Real>>()
        .add_systems(
            Update,
            (crate::socials::update, crate::combat::input)
                .chain()
                .after(actions),
        );
    {
        let mut state = online(&mut app);
        testing::spawn_entry(&mut state, 200, testing::pet(200, 12));
        let mut target = testing::pet(201, 0);
        target.kind = eq_client_core::SpawnKind::Npc;
        testing::spawn_entry(&mut state, 201, target);
        testing::news(
            &mut state,
            [WorldEvent::PetAnswer(Admitted {
                session_id: 7,
                event: eq_client_core::pets::PetAnswer::Own {
                    pet: Some(eq_client_core::pets::PetIdentity {
                        spawn_id: 200,
                        revision: 1,
                    }),
                },
            })],
        );
        let request_id = state.world().next_target_request();
        state.select_target(Some(201));
        assert_eq!(state.world().target_intent(), None);
        testing::news(
            &mut state,
            [WorldEvent::TargetAnswer(Admitted {
                session_id: 7,
                event: eq_client_core::targets::TargetAnswer::Sent {
                    request_id,
                    state: eq_client_core::targets::TargetState {
                        revision: 1,
                        spawn_id: Some(201),
                        available: true,
                    },
                },
            })],
        );
    }
    assert!(world(&app).pet_intent().is_some());
    assert_eq!(world(&app).target_intent().unwrap().spawn_id, Some(201));
    (app, receiver, cell)
}

#[test]
fn a_bound_social_hotkey_runs_pet_attack_autoattack_and_say_once_during_casting() {
    use crate::real_clock::TestNow;
    use eq_client_core::{
        OutboundChat,
        combat::CombatCommand,
        pets::{PetCommand, PetRequest},
    };
    for enabled in [false, true] {
        for pending in [false, true] {
            for mouse in [false, true] {
                let (mut app, receiver, cell) = social_casting_fixture(enabled, pending);
                let cast = world(&app).casting().cast;
                let cast_pending = world(&app).casting().pending;
                let pet = world(&app).pet_intent();
                let target = world(&app).target_intent();
                let start = std::time::Instant::now();
                app.insert_resource(TestNow(start));
                trigger_hotbar(&mut app, cell, mouse);
                for ms in [100, 200, 500, 1000] {
                    app.insert_resource(TestNow(start + std::time::Duration::from_millis(ms)));
                    app.update();
                }
                let sent: Vec<_> = receiver.try_iter().collect();
                assert!(matches!(sent.as_slice(), [
                    ClientCommand::Pet(Stamped { stamp: Stamp { session_id: 7, .. },
                        command: PetRequest::Order { command: PetCommand::Attack, pet: asked_pet, target: asked_target } }),
                    ClientCommand::Combat(Stamped { stamp: Stamp { session_id: 7, .. },
                        command: CombatCommand::AutoAttack { enabled: true } }),
                    ClientCommand::SendChat(OutboundChat::Say(words)),
                ] if asked_pet.as_ref() == pet.as_ref() && asked_target.as_ref() == target.as_ref()
                    && words == "Cast social control"));
                assert_eq!(world(&app).casting().cast, cast);
                assert_eq!(world(&app).casting().pending, cast_pending);
                app.update();
                assert!(
                    receiver.try_recv().is_err(),
                    "each social line ran exactly once"
                );
            }
        }
    }
}

fn install_casting_hotbar_item(app: &mut App) -> hotbar::Action {
    use eq_client_core::inventory::{ClickEffect, ClickKind, InventorySlot, InventoryUpdate};
    let mut item = crate::preview::items().remove(0);
    item.slot = InventorySlot(23);
    item.bag_slots = 0;
    item.book = None;
    item.activation.effect = Some(ClickEffect {
        spell_id: 45,
        kind: ClickKind::Click,
        required_level: 1,
        effect_level: 1,
        cast_time_ms: 1000,
        recast_delay_seconds: 0,
        recast_type: 0,
    });
    let action = hotbar::Action::Item {
        slot: item.slot,
        id: item.details.id,
    };
    testing::inventory(&mut online(app), InventoryUpdate::Snapshot(vec![item]));
    action
}

#[test]
fn usable_hotbuttons_keep_gem_and_item_cast_refusals_and_never_replay_them() {
    for enabled in [false, true] {
        for pending in [false, true] {
            for item in [false, true] {
                for mouse in [false, true] {
                    let (mut app, receiver, cell) = casting_hotbar_fixture(enabled, pending);
                    app.init_resource::<crate::inventory::InventoryState>()
                        .add_systems(
                            Update,
                            (hotbar::item_actions, crate::inventory::say_refusals)
                                .chain()
                                .after(actions),
                        );
                    let binding = if item {
                        install_casting_hotbar_item(&mut app)
                    } else {
                        hotbar::Action::Gem(0)
                    };
                    app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(binding);
                    trigger_hotbar(&mut app, cell, mouse);
                    assert!(receiver.try_recv().is_err());
                    let chat = app.world().resource::<ChatState>();
                    if item {
                        // The program returns with no line (0x51a2f5).
                        assert!(
                            chat.history
                                .lines(eq_client_core::chat::ChatTab::All)
                                .is_empty()
                        );
                    } else if !pending {
                        assert!(chat.newest().contains("Already casting"));
                    }
                    testing::pending_cast(&mut online(&mut app), None);
                    testing::spell(
                        &mut online(&mut app),
                        SpellUpdate::Mana {
                            spell_id: 73,
                            keep_casting: false,
                        },
                    );
                    app.update();
                    assert!(
                        receiver.try_recv().is_err(),
                        "a refused cast is not buffered"
                    );
                }
            }
        }
    }
}

/// The program says nothing of an item held back by a cast, so a script reads
/// it in its run's log.
#[test]
fn a_scripts_item_use_held_back_by_a_cast_is_in_its_runs_log() {
    use crate::{outbox::Issuer, script::Script};
    for scripted in [false, true] {
        let (mut app, receiver, cell) = casting_hotbar_fixture(false, false);
        app.init_resource::<crate::inventory::InventoryState>()
            .insert_resource(Script::new(Vec::new()))
            .add_systems(
                Update,
                (hotbar::item_actions, crate::inventory::say_refusals)
                    .chain()
                    .after(actions),
            );
        let binding = install_casting_hotbar_item(&mut app);
        app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(binding);
        if scripted {
            app.world_mut()
                .resource_mut::<Outbox>()
                .issue_for(Issuer::Script(None));
        }
        trigger_hotbar(&mut app, cell, true);
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world().resource::<Script>().last_event(),
            scripted.then_some("Item use in slot 23 not sent: a cast or song is under way")
        );
    }
}

#[test]
fn a_bards_item_hotbutton_says_to_stop_singing_during_a_song_only() {
    for (mouse, song) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut app, receiver, cell) = casting_hotbar_fixture(false, false);
        let mut bard = caster();
        bard.class = Some(8);
        testing::admit(&mut online(&mut app), 8, bard);
        testing::spell(
            &mut online(&mut app),
            SpellUpdate::Began {
                caster_id: 12,
                spell_id: 73,
                duration_ms: 10000,
            },
        );
        if song {
            testing::news(
                &mut online(&mut app),
                [WorldEvent::CastAnswer(Admitted {
                    session_id: 8,
                    event: CastAnswer::Singing { spell_id: Some(73) },
                })],
            );
            assert!(!world(&app).casting().holds_actions());
        }
        app.insert_resource(messages::Messages::parse(
            "EQST0002\n0 0\n12082 Synthetic song line\n",
        ))
        .init_resource::<crate::inventory::InventoryState>()
        .add_systems(
            Update,
            (hotbar::item_actions, crate::inventory::say_refusals)
                .chain()
                .after(actions),
        );
        let binding = install_casting_hotbar_item(&mut app);
        app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(binding);
        trigger_hotbar(&mut app, cell, mouse);
        assert!(receiver.try_recv().is_err());
        let chat = app.world().resource::<ChatState>();
        let lines = chat.history.lines(eq_client_core::chat::ChatTab::All);
        // During any other cast the program returns with no line (0x51a3a0).
        assert_eq!(lines.len(), usize::from(song));
        if song {
            assert_eq!(lines[0].1.message.text, "Synthetic song line");
            assert_eq!(lines[0].1.message_type, Some(264));
        }
    }
}

#[test]
fn bandage_hotbuttons_allow_pending_casts_but_keep_unrelated_ability_reply_holds() {
    for enabled in [false, true] {
        for mouse in [false, true] {
            for asks in [false, true] {
                let (mut app, rx, cell) = casting_hotbar_fixture(enabled, true);
                let cast = world(&app).casting().cast;
                testing::pending_asks(&mut online(&mut app), 7, u32::from(asks));
                app.insert_resource(messages::Messages::parse(
                    "EQST0002\n0 0\n12084 Button pending\n",
                ));
                app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(
                    hotbar::Action::Ability(eq_client_core::abilities::Ability::BindWound),
                );
                trigger_hotbar(&mut app, cell, mouse);
                if asks {
                    assert!(rx.try_recv().is_err());
                    let chat = app.world().resource::<ChatState>();
                    assert_eq!(chat.newest(), "Button pending");
                    assert_eq!(
                        chat.history.lines(eq_client_core::chat::ChatTab::All).len(),
                        1
                    );
                } else {
                    assert!(matches!(
                        rx.try_recv(),
                        Ok(ClientCommand::Skill(Stamped {
                            command: eq_client_core::abilities::SkillCommand::Use {
                                ability: eq_client_core::abilities::Ability::BindWound,
                                ..
                            },
                            ..
                        }))
                    ));
                    assert_eq!(
                        app.world()
                            .resource::<ChatState>()
                            .history
                            .lines(eq_client_core::chat::ChatTab::All)
                            .len(),
                        0
                    );
                }
                assert!(rx.try_recv().is_err());
                assert_eq!(world(&app).casting().cast, cast);
                assert_eq!(world(&app).casting().pending, Some(74));
                testing::pending_cast(&mut online(&mut app), None);
                testing::pending_asks(&mut online(&mut app), 7, 0);
                app.update();
                assert!(
                    rx.try_recv().is_err(),
                    "no refused or accepted press replays"
                );
            }
        }
    }
}

#[test]
fn pending_asks_clear_on_admission_and_only_hold_titanium_book_actions() {
    use eq_client_core::GameDialect::{EqMac, Rof2, Titanium};
    for generation in [Titanium, EqMac, Rof2] {
        let mut state = OnlineState::new(true);
        testing::generation(&mut state, generation);
        testing::admit(&mut state, 7, caster());
        testing::pending_asks(&mut state, 7, 1);
        assert_eq!(
            crate::spellbook::action_pending(state.world()),
            generation == Titanium
        );
        assert_eq!(
            crate::spellbook::memorize_pending(state.world()),
            generation == Titanium
        );
        testing::admit(&mut state, 8, caster());
        testing::pending_asks(&mut state, 7, 2);
        assert!(!state.world().ability_reply_pending());
    }
}

fn silent_melody_gem_press(key: KeyCode) {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = bar_app(tx);
    let mut player = caster();
    player.class = Some(8);
    testing::admit(&mut online(&mut app), 8, player);
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Gem(0),
        crate::keys::Chord::key(KeyCode::F8),
    );
    app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::Gem(0));
    assert_eq!(online(&mut app).start_melody(vec![0, 1]), Some(0));
    assert!(world(&app).casting().singing.is_none());
    tap(&mut app, key);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Casting(Stamped {
            stamp: Stamp { session_id: 8, .. },
            command: CastCommand::Spell {
                gem: 0,
                spell_id: 73,
                ..
            }
        }))
    ));
    assert!(rx.try_recv().is_err());
    assert_eq!(world(&app).casting().melody.gems(), &[] as &[u8]);
}

#[test]
fn a_manual_gem_key_clears_a_silent_melody() {
    silent_melody_gem_press(KeyCode::F8);
}

#[test]
fn a_gem_hotbutton_clears_a_silent_melody() {
    silent_melody_gem_press(KeyCode::Digit1);
}

#[test]
fn unavailable_find_hotbutton_is_labelled_and_never_sends_from_mouse_or_key() {
    for mouse in [false, true] {
        let (sender, receiver) = std::sync::mpsc::sync_channel(8);
        let mut app = bar_app(sender);
        crate::clicks::testing::install(&mut app);
        app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::Find);
        let cell = app
            .world_mut()
            .spawn((hotbar::Slot(0), Interaction::None))
            .id();
        let cast = world(&app).casting().cast;
        let pending = world(&app).casting().pending;
        assert_eq!(
            hotbar::need(Some(hotbar::Action::Find)),
            crate::outbox::Needs::Missing
        );
        assert_eq!(hotbar::command(hotbar::Action::Find), None);
        assert_eq!(
            hotbar::caption_text(
                Some(hotbar::Action::Find),
                world(&app),
                app.world().resource::<crate::spellbook::SpellNames>()
            ),
            "Find"
        );
        trigger_hotbar(&mut app, cell, mouse);
        assert!(receiver.try_recv().is_err());
        assert_eq!(world(&app).casting().cast, cast);
        assert_eq!(world(&app).casting().pending, pending);
    }
}
