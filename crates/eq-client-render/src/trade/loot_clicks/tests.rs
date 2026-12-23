use super::super::{Action, TradeState, input, no_drop, taking_loot};
use crate::controls_base::{Button, Interaction};
use bevy::prelude::*;
use eq_client_core::world::{Asked, Request, Stage, Waiting};
use eq_client_core::{
    ClientCommand, Coins, WorldEvent,
    inventory::{InventorySlot, InventoryUpdate},
    loot::{LootResponse, LootUpdate},
};
use eq_client_core::{loot::LootCommand, stamp::Stamp, stamp::Stamped};
use std::sync::mpsc::{self, Receiver};

fn ordinary(mut commands: Commands) {
    super::super::show_panel(
        &mut commands,
        None,
        "Corpse",
        (
            super::super::Rows::Loot,
            &[
                (
                    Action::Take {
                        place: 0,
                        auto: false,
                    },
                    "First".into(),
                ),
                (
                    Action::Take {
                        place: 1,
                        auto: false,
                    },
                    "Second".into(),
                ),
            ],
            0.0,
        ),
        &[],
    );
}

fn skinned(mut commands: Commands, mut art: crate::sheets::Art) {
    commands.spawn(Node::default()).with_children(|parent| {
        crate::item_slots::testing_loot_slot(parent, &mut art, 0);
        crate::item_slots::testing_loot_slot(parent, &mut art, 1);
    });
}

fn fixture(skin: bool, no_drop_item: bool) -> (App, Receiver<ClientCommand>, [Entity; 2]) {
    use crate::online::{OnlineState, testing};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 5, testing::player(7));
    testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
    online.open_loot(9);
    testing::news(
        &mut online,
        [WorldEvent::Loot(LootUpdate::Opened {
            response: LootResponse::Normal,
            coins: Coins::default(),
        })],
    );
    for place in [0, 1] {
        let mut item = crate::preview::items().remove(0);
        item.details.flags = if no_drop_item {
            vec!["NO DROP".into()]
        } else {
            Vec::new()
        };
        testing::news(
            &mut online,
            [WorldEvent::Loot(LootUpdate::Item {
                place,
                item: Box::new(item),
            })],
        );
    }
    testing::news(
        &mut online,
        [WorldEvent::Loot(LootUpdate::Listed { corpse_id: 9 })],
    );
    let (tx, rx) = mpsc::sync_channel(8);
    let mut app = crate::testing::app();
    app.insert_resource(online)
        .insert_resource(crate::outbox::Outbox::new(Some(tx)))
        .insert_resource(TradeState { ..default() })
        .add_systems(
            Update,
            (crate::online::carry_as, input, no_drop::confirm).chain(),
        );
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    crate::keys::testing::install(&mut app);
    if skin {
        app.add_systems(Startup, skinned);
    } else {
        app.add_systems(Startup, ordinary);
    }
    app.update();
    let mut query = app.world_mut().query::<(Entity, &Action)>();
    let cells = [0, 1].map(|place| {
        query
            .iter(app.world())
            .find_map(|(entity, action)| {
                matches!(action, Action::Take { place: current, .. } if *current == place)
                    .then_some(entity)
            })
            .unwrap()
    });
    (app, rx, cells)
}

/// Whether an item on the corpse is on its way.
fn taking(app: &App) -> bool {
    taking_loot(app.world().resource::<crate::online::OnlineState>().world())
}

fn right_press(app: &mut App, cell: Entity) {
    *app.world_mut().get_mut::<Interaction>(cell).unwrap() = Interaction::Hovered;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

fn right_release(app: &mut App, over: Option<Entity>) {
    let world = app.world_mut();
    let mut query = world.query::<(Entity, &mut Interaction)>();
    for (entity, mut interaction) in query.iter_mut(world) {
        *interaction = if Some(entity) == over {
            Interaction::Hovered
        } else {
            Interaction::None
        };
    }
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Right);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
}

fn request(app: &App, rx: &Receiver<ClientCommand>, auto: bool) {
    request_at(app, rx, 0, auto);
}

fn request_at(app: &App, rx: &Receiver<ClientCommand>, expected_place: u16, auto: bool) {
    let ClientCommand::Looting(Stamped {
        stamp: Stamp {
            session_id,
            created,
        },
        command:
            LootCommand::Take {
                corpse_id,
                own_id,
                place,
                auto: sent,
            },
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected the normal loot item command")
    };
    assert_eq!(
        (session_id, corpse_id, own_id, place, sent),
        (5, 9, 7, expected_place, auto)
    );
    let body = eq_client_core::loot::item_request(corpse_id, own_id, place, sent).unwrap();
    assert_eq!(&body[12..], &u32::from(auto).to_le_bytes());
    assert_eq!(
        app.world()
            .resource::<crate::online::OnlineState>()
            .world()
            .requests()
            .get(Asked::Loot)
            .copied(),
        Some(Waiting {
            request: Request::TakeLoot {
                corpse_id,
                own_id,
                place,
                auto
            },
            stamp: crate::outbox::Stamp {
                session_id,
                created
            },
            stage: Stage::Queued,
        })
    );
    assert!(rx.try_recv().is_err(), "one gesture queues one request");
    let world = app.world().resource::<crate::online::OnlineState>().world();
    assert!(
        world.loot().unwrap().items.contains_key(&expected_place),
        "no optimistic removal"
    );
    assert!(
        !world
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR),
        "no invented cursor delivery"
    );
}

#[test]
fn competing_hover_cannot_redirect_a_right_gesture() {
    for skin in [false, true] {
        for no_drop in [false, true] {
            let (mut app, rx, cells) = fixture(skin, no_drop);
            // The press is on row one, and row zero is already empty.
            crate::online::testing::news(
                &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                [WorldEvent::Loot(LootUpdate::Taken {
                    place: 0,
                    accepted: true,
                })],
            );
            right_press(&mut app, cells[1]);
            assert!(rx.try_recv().is_err());
            // Check the original cell on release, independent of query order.
            for cell in cells {
                *app.world_mut().get_mut::<Interaction>(cell).unwrap() = Interaction::Hovered;
            }
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .release(MouseButton::Right);
            app.update();
            if no_drop {
                assert!(rx.try_recv().is_err());
                assert!(matches!(
                    app.world().resource::<crate::confirm::Asked>().question(),
                    Some(crate::confirm::Question::LootNoDrop {
                        place: 1,
                        auto: true,
                        ..
                    })
                ));
                app.world_mut()
                    .resource_mut::<crate::confirm::Asked>()
                    .give(true);
                app.update();
            }
            request_at(&app, &rx, 1, true);
        }
    }
}

#[test]
fn own_no_drop_loot_never_asks_in_either_ui_or_destination() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{SpawnKind, no_drop::LootNoDrop};
    for skin in [false, true] {
        for auto in [false, true] {
            for own in [false, true] {
                let (mut app, rx, cells) = fixture(skin, true);
                let mut corpse = testing::pet(9, 0);
                corpse.kind = SpawnKind::NpcCorpse;
                corpse.name = if own {
                    "eXaMpLe's_corpse679"
                } else {
                    "Other's_corpse9"
                }
                .into();
                testing::spawns(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    vec![corpse],
                );
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .loot_no_drop = LootNoDrop::Ask;
                if auto {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::press(&mut app, Some(cells[0]));
                }
                let question = app.world().resource::<crate::confirm::Asked>().question();
                if own {
                    assert_eq!(question, None, "own corpse must never ask, even Always Ask");
                    request(&app, &rx, auto);
                } else {
                    assert!(question.is_some(), "another corpse remains the control");
                    assert!(rx.try_recv().is_err());
                }
            }
        }
    }
}

#[test]
fn real_ordinary_and_skinned_cells_keep_both_button_destinations() {
    for skin in [false, true] {
        let (mut app, rx, cells) = fixture(skin, false);
        crate::clicks::testing::press(&mut app, Some(cells[0]));
        request(&app, &rx, false);
        crate::clicks::testing::release(&mut app, Some(cells[0]));
        assert!(
            rx.try_recv().is_err(),
            "left release must not queue an auto request"
        );
        right_press(&mut app, cells[1]);
        right_release(&mut app, Some(cells[1]));
        assert!(
            rx.try_recv().is_err(),
            "pending pickup excludes another item request"
        );
        let (mut app, rx, cells) = fixture(skin, false);
        right_press(&mut app, cells[0]);
        assert!(
            rx.try_recv().is_err(),
            "right press waits for same-cell release"
        );
        right_release(&mut app, Some(cells[0]));
        request(&app, &rx, true);
    }
}

#[test]
fn right_loot_courtesy_uses_the_real_release_and_keeps_no_drop_consent() {
    use crate::online::{OnlineState, testing};
    for skin in [false, true] {
        let (mut app, rx, cells) = fixture(skin, true);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::spell(
                &mut online,
                eq_client_core::SpellUpdate::Began {
                    caster_id: 7,
                    spell_id: 42,
                    duration_ms: 1000,
                },
            );
        }
        right_press(&mut app, cells[0]);
        right_release(&mut app, Some(cells[0]));
        assert!(rx.try_recv().is_err());
        assert!(
            app.world()
                .resource::<crate::confirm::Asked>()
                .question()
                .is_none()
        );
        testing::casting_options(&mut app.world_mut().resource_mut::<OnlineState>(), true);
        app.update();
        assert!(rx.try_recv().is_err(), "the refused release was not queued");
        right_press(&mut app, cells[0]);
        right_release(&mut app, Some(cells[0]));
        assert!(matches!(
            app.world().resource::<crate::confirm::Asked>().question(),
            Some(crate::confirm::Question::LootNoDrop { auto: true, .. })
        ));
        assert!(rx.try_recv().is_err());
        app.world_mut()
            .resource_mut::<crate::confirm::Asked>()
            .give(true);
        app.update();
        request(&app, &rx, true);
    }
}

#[test]
fn right_release_off_cell_stale_item_and_script_cancellation_queue_nothing() {
    for skin in [false, true] {
        for outcome in [0, 1, 2, 3, 4, 5] {
            let (mut app, rx, cells) = fixture(skin, false);
            right_press(&mut app, cells[0]);
            match outcome {
                0 => right_release(&mut app, Some(cells[1])),
                1 => right_release(&mut app, None),
                2 => {
                    let mut item = crate::preview::items().remove(0);
                    item.details.id += 1;
                    crate::online::testing::news(
                        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                        [WorldEvent::Loot(LootUpdate::Item {
                            place: 0,
                            item: Box::new(item),
                        })],
                    );
                    right_release(&mut app, Some(cells[0]));
                }
                3 => {
                    app.world_mut()
                        .resource_mut::<TradeState>()
                        .cancel_loot_press(cells[0]);
                    right_release(&mut app, Some(cells[0]));
                }
                4 => {
                    app.world_mut()
                        .resource_mut::<crate::online::OnlineState>()
                        .open_loot(10);
                    right_release(&mut app, Some(cells[0]));
                }
                _ => {
                    crate::online::testing::admit(
                        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                        6,
                        crate::online::testing::player(7),
                    );
                    right_release(&mut app, Some(cells[0]));
                }
            }
            assert!(rx.try_recv().is_err());
        }
    }
}

#[test]
fn both_destinations_require_an_empty_cursor_even_after_confirmation() {
    for skin in [false, true] {
        for after_question in [false, true] {
            for auto in [false, true] {
                let (mut app, rx, cells) = fixture(skin, after_question);
                if after_question {
                    if auto {
                        right_press(&mut app, cells[0]);
                        right_release(&mut app, Some(cells[0]));
                    } else {
                        crate::clicks::testing::click(&mut app, cells[0]);
                    }
                    assert!(
                        app.world()
                            .resource::<crate::confirm::Asked>()
                            .question()
                            .is_some()
                    );
                }
                let mut held = crate::preview::items().remove(0);
                held.slot = InventorySlot::CURSOR;
                crate::online::testing::inventory(
                    &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                    InventoryUpdate::Snapshot(vec![held]),
                );
                if after_question {
                    app.world_mut()
                        .resource_mut::<crate::confirm::Asked>()
                        .give(true);
                    app.update();
                } else if auto {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::click(&mut app, cells[0]);
                }
                assert!(rx.try_recv().is_err());
                let messages = app
                    .world()
                    .resource::<crate::chat::ChatState>()
                    .history
                    .lines(eq_client_core::chat::ChatTab::System);
                assert_eq!(
                    messages
                        .iter()
                        .filter(
                            |(_, line)| line.message.text == "Your cursor must be empty to loot."
                        )
                        .count(),
                    1
                );
                assert!(!taking(&app));
            }
        }
    }
}

#[test]
fn no_drop_yes_retains_the_original_button_and_no_never_sends() {
    for skin in [false, true] {
        for auto in [false, true] {
            for yes in [false, true] {
                let (mut app, rx, cells) = fixture(skin, true);
                if auto {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::click(&mut app, cells[0]);
                }
                assert!(
                    matches!(app.world().resource::<crate::confirm::Asked>().question(),
                    Some(crate::confirm::Question::LootNoDrop { auto: asked, .. }) if asked == auto)
                );
                assert!(rx.try_recv().is_err());
                app.world_mut()
                    .resource_mut::<crate::confirm::Asked>()
                    .give(yes);
                app.update();
                if yes {
                    request(&app, &rx, auto);
                } else {
                    assert!(rx.try_recv().is_err());
                }
            }
        }
    }
}

#[test]
fn holding_a_corpse_cell_shows_its_details_without_looting_on_release() {
    let (mut app, rx, cells) = fixture(true, false);
    let since = std::time::Instant::now();
    app.insert_resource(crate::real_clock::TestNow(since));
    right_press(&mut app, cells[1]);
    app.insert_resource(crate::real_clock::TestNow(
        since + std::time::Duration::from_millis(751),
    ));
    app.update();
    assert!(
        app.world()
            .resource::<crate::items::ItemState>()
            .selected()
            .is_some()
    );
    right_release(&mut app, Some(cells[1]));
    assert_eq!(
        app.world().resource::<crate::items::ItemState>().selected(),
        None
    );
    assert!(rx.try_recv().is_err());
}

fn loot_casting_begin(app: &mut App, enabled: bool, pending: bool, song: bool) {
    use crate::online::{OnlineState, testing};
    let mut online = app.world_mut().resource_mut::<OnlineState>();
    testing::casting_options(&mut online, enabled);
    testing::spell(
        &mut online,
        eq_client_core::SpellUpdate::Began {
            caster_id: 7,
            spell_id: 42,
            duration_ms: 10000,
        },
    );
    if song {
        testing::news(
            &mut online,
            [WorldEvent::CastAnswer(eq_client_core::stamp::Admitted {
                session_id: 5,
                event: eq_client_core::CastAnswer::Singing { spell_id: Some(42) },
            })],
        );
    }
    testing::pending_cast(&mut online, pending.then_some(43));
}

#[test]
fn loot_casting_both_take_buttons_share_the_manual_initiation_gate() {
    for skin in [false, true] {
        for right in [false, true] {
            for (enabled, pending, song) in [
                (false, false, false),
                (true, false, false),
                (false, true, false),
                (true, true, false),
                (true, true, true),
                (false, false, true),
            ] {
                let (mut app, rx, cells) = fixture(skin, false);
                loot_casting_begin(&mut app, enabled, pending, song);
                if right {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::click(&mut app, cells[0]);
                }
                if (enabled || song) && !pending {
                    request(&app, &rx, right);
                } else {
                    assert!(rx.try_recv().is_err());
                    assert!(
                        app.world()
                            .resource::<crate::confirm::Asked>()
                            .question()
                            .is_none()
                    );
                    assert!(!taking(&app));
                    crate::online::testing::casting_options(
                        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                        true,
                    );
                    crate::online::testing::pending_cast(
                        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                        None,
                    );
                    app.update();
                    assert!(rx.try_recv().is_err(), "no refused click replay");
                    assert!(
                        app.world()
                            .resource::<crate::confirm::Asked>()
                            .question()
                            .is_none()
                    );
                }
            }
        }
    }
}

#[test]
fn loot_casting_confirmation_keeps_both_destinations_when_a_cast_starts_after_the_click() {
    use crate::confirm::{Asked, Question};
    for skin in [false, true] {
        for right in [false, true] {
            for yes in [false, true] {
                let (mut app, rx, cells) = fixture(skin, true);
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .loot_no_drop = eq_client_core::no_drop::LootNoDrop::Ask;
                if right {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::click(&mut app, cells[0]);
                }
                let question = app.world().resource::<Asked>().question();
                assert!(
                    matches!(question, Some(Question::LootNoDrop { auto, .. }) if auto == right)
                );
                assert!(rx.try_recv().is_err());
                loot_casting_begin(&mut app, false, false, false);
                assert!(
                    app.world()
                        .resource::<crate::online::OnlineState>()
                        .world()
                        .casting()
                        .holds_courtesy()
                );
                app.world_mut().resource_mut::<Asked>().give(yes);
                app.update();
                assert!(!app.world().resource::<TradeState>().no_drop.active());
                if yes {
                    request(&app, &rx, right);
                } else {
                    assert!(!taking(&app));
                }
                app.update();
                assert!(
                    rx.try_recv().is_err(),
                    "skin={skin} right={right} yes={yes}"
                );
            }
        }
    }
}

#[test]
fn loot_casting_take_all_waits_with_work_intact_even_with_manual_opt_in() {
    use crate::online::{OnlineState, testing};
    for (enabled, automatic, song) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, false),
        (true, true, true),
    ] {
        let (mut app, rx, _) = fixture(false, false);
        if automatic {
            app.world_mut()
                .resource_mut::<crate::options::OptionsState>()
                .options
                .qol
                .set(eq_client_core::qol::Fix::AutoLoot, true);
            app.world_mut()
                .resource_mut::<TradeState>()
                .automatic
                .active = Some((5, 9));
        }
        loot_casting_begin(&mut app, enabled, false, song);
        if automatic {
            app.world_mut().resource_mut::<TradeState>().loot_all = true;
            app.update();
        } else {
            let all = app
                .world_mut()
                .spawn((Button, Action::TakeAll, Interaction::None))
                .id();
            crate::clicks::testing::click(&mut app, all);
        }
        assert!(rx.try_recv().is_err());
        assert!(app.world().resource::<TradeState>().loot_all);
        assert!(!taking(&app));
        testing::spell(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            eq_client_core::SpellUpdate::Interrupted {
                caster_id: 7,
                message_id: 0,
                caster_name: None,
            },
        );
        app.update();
        request(&app, &rx, true);
    }
}

#[test]
fn loot_all_says_once_that_an_item_on_the_cursor_holds_it() {
    use crate::online::{OnlineState, testing};
    let (mut app, rx, _) = fixture(false, false);
    let hold = |app: &mut App, held: bool| {
        let mut item = crate::preview::items().remove(0);
        item.slot = InventorySlot::CURSOR;
        testing::inventory(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            InventoryUpdate::Snapshot(if held { vec![item] } else { Vec::new() }),
        );
    };
    let said = |app: &App| {
        app.world()
            .resource::<crate::chat::ChatState>()
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .iter()
            .filter(|(_, line)| line.message.text == super::super::CURSOR_FULL)
            .count()
    };
    let all = app
        .world_mut()
        .spawn((Button, Action::TakeAll, Interaction::None))
        .id();
    hold(&mut app, true);
    crate::clicks::testing::click(&mut app, all);
    for _ in 0..3 {
        app.update();
    }
    assert!(rx.try_recv().is_err());
    assert_eq!(said(&app), 1);
    // The player asks again and is told again.
    crate::clicks::testing::click(&mut app, all);
    assert_eq!(said(&app), 2);
    // It goes on by itself once the cursor is empty, and says nothing more.
    hold(&mut app, false);
    app.update();
    request(&app, &rx, true);
    assert_eq!(said(&app), 2);
}

/// The server grants an item before it sends it. With full packs it lands on
/// the cursor, and asking for the next one meanwhile ends the looting.
#[test]
fn loot_all_waits_for_each_item_to_arrive_before_the_next() {
    use crate::online::{OnlineState, testing};
    let (mut app, rx, _) = fixture(false, false);
    let hear = |app: &mut App, event| {
        testing::news(&mut app.world_mut().resource_mut::<OnlineState>(), [event]);
        app.update();
    };
    let all = app
        .world_mut()
        .spawn((Button, Action::TakeAll, Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, all);
    request(&app, &rx, true);
    let mut item = app
        .world()
        .resource::<OnlineState>()
        .world()
        .loot()
        .unwrap()
        .items[&0]
        .clone();
    hear(
        &mut app,
        WorldEvent::Loot(LootUpdate::Taken {
            place: 0,
            accepted: true,
        }),
    );
    assert!(rx.try_recv().is_err(), "the item is still on its way");
    item.slot = InventorySlot::CURSOR;
    hear(
        &mut app,
        WorldEvent::Inventory(InventoryUpdate::Set(vec![item])),
    );
    assert!(rx.try_recv().is_err(), "the cursor holds it");
    hear(
        &mut app,
        WorldEvent::Inventory(InventoryUpdate::Remove(InventorySlot::CURSOR)),
    );
    request_at(&app, &rx, 1, true);
}

#[test]
fn loot_casting_refused_take_never_asks_no_drop_after_the_hold_clears() {
    use crate::online::{OnlineState, testing};
    for skin in [false, true] {
        for right in [false, true] {
            for (enabled, pending) in [(false, false), (true, true)] {
                let (mut app, rx, cells) = fixture(skin, true);
                app.world_mut()
                    .resource_mut::<crate::options::OptionsState>()
                    .options
                    .loot_no_drop = eq_client_core::no_drop::LootNoDrop::Ask;
                loot_casting_begin(&mut app, enabled, pending, false);
                if right {
                    right_press(&mut app, cells[0]);
                    right_release(&mut app, Some(cells[0]));
                } else {
                    crate::clicks::testing::click(&mut app, cells[0]);
                }
                assert!(rx.try_recv().is_err());
                assert!(
                    app.world()
                        .resource::<crate::confirm::Asked>()
                        .question()
                        .is_none()
                );
                assert!(!app.world().resource::<TradeState>().no_drop.active());
                {
                    let mut online = app.world_mut().resource_mut::<OnlineState>();
                    testing::spell(
                        &mut online,
                        eq_client_core::SpellUpdate::Interrupted {
                            caster_id: 7,
                            message_id: 0,
                            caster_name: None,
                        },
                    );
                    testing::pending_cast(&mut online, None);
                }
                app.update();
                assert!(
                    rx.try_recv().is_err(),
                    "cast completion cannot replay a take"
                );
                assert!(
                    app.world()
                        .resource::<crate::confirm::Asked>()
                        .question()
                        .is_none(),
                    "cast completion cannot create deferred consent"
                );
                assert!(!app.world().resource::<TradeState>().no_drop.active());
            }
        }
    }
}

#[test]
fn loot_casting_left_hold_and_release_never_replay_a_refused_press() {
    use crate::online::{OnlineState, testing};
    for skin in [false, true] {
        for no_drop in [false, true] {
            let (mut app, rx, cells) = fixture(skin, no_drop);
            loot_casting_begin(&mut app, false, false, false);
            crate::clicks::testing::press(&mut app, Some(cells[0]));
            assert!(rx.try_recv().is_err());
            assert!(
                app.world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_none()
            );
            testing::spell(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                eq_client_core::SpellUpdate::Interrupted {
                    caster_id: 7,
                    message_id: 0,
                    caster_name: None,
                },
            );
            app.update();
            assert!(rx.try_recv().is_err(), "holding is not a new press");
            crate::clicks::testing::release(&mut app, Some(cells[0]));
            assert!(
                rx.try_recv().is_err(),
                "release cannot replay the refused press"
            );
            assert!(
                app.world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_none()
            );
            assert!(!taking(&app));
        }
    }
}

#[test]
fn loot_casting_hold_inspect_is_independent_of_the_take_gate() {
    for skin in [false, true] {
        for (enabled, pending) in [(false, false), (true, true)] {
            let (mut app, rx, cells) = fixture(skin, false);
            loot_casting_begin(&mut app, enabled, pending, false);
            let since = std::time::Instant::now();
            app.insert_resource(crate::real_clock::TestNow(since));
            right_press(&mut app, cells[1]);
            app.insert_resource(crate::real_clock::TestNow(
                since + std::time::Duration::from_millis(751),
            ));
            app.update();
            assert!(
                app.world()
                    .resource::<crate::items::ItemState>()
                    .selected()
                    .is_some()
            );
            assert!(rx.try_recv().is_err());
            right_release(&mut app, Some(cells[1]));
            assert!(
                app.world()
                    .resource::<crate::items::ItemState>()
                    .selected()
                    .is_none()
            );
            assert!(rx.try_recv().is_err());
            assert!(
                app.world()
                    .resource::<crate::confirm::Asked>()
                    .question()
                    .is_none()
            );
        }
    }
}
