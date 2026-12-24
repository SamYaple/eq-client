use super::*;
use crate::online::testing;
use eq_client_core::inventory::InventoryUpdate;
use eq_client_core::{inventory::InventoryAnswer, stamp::Admitted};
use eq_client_core::{money::CoinCommand, stamp::Stamped};

#[test]
fn dependent_refusals_drain_actions_without_repeating_the_root_chat_notice() {
    let mut state = InventoryState::default();
    state.actions.pending = Some((7, 3, false));
    state.actions.auto_store = true;
    let inventory = Inventory::default();
    state.action_result(7, 1, Some("Access changed".into()), true, &inventory);
    state.action_result(7, 2, Some("Predecessor refused".into()), false, &inventory);
    state.action_result(7, 3, Some("Predecessor refused".into()), false, &inventory);
    assert_eq!(state.refused, ["Access changed"]);
    assert_eq!(state.actions.message, "Access changed");
    assert_eq!(state.actions.pending, None);
    assert!(!state.actions.auto_store);
    state.actions.pending = Some((7, 4, false));
    state.action_result(7, 4, Some("Different root".into()), true, &inventory);
    assert_eq!(state.refused, ["Access changed", "Different root"]);
}

#[test]
fn pending_asks_raced_move_clears_its_own_pending_caption_silently() {
    let mut state = InventoryState::default();
    let inventory = Inventory::default();
    state.actions.pending = Some((7, 3, true));
    state.actions.message = "Picking item up onto cursor".into();
    for (session, revision) in [(6, 3), (7, 2), (7, 3)] {
        state.action_result(
            session,
            revision,
            Some(eq_client_core::abilities::PENDING_ASK_REASON.into()),
            true,
            &inventory,
        );
        if (session, revision) != (7, 3) {
            assert_eq!(state.actions.pending, Some((7, 3, true)));
            assert_eq!(state.actions.message, "Picking item up onto cursor");
        }
    }
    assert_eq!(state.actions.pending, None);
    assert_eq!(state.actions.message, "");
    assert_eq!(state.refused, [] as [&str; 0]);
}

/// The inventory window beside the world holding the items.
struct Bench {
    state: InventoryState,
    online: OnlineState,
}

impl Bench {
    /// The offline demo's items, with an empty cursor, for a player
    /// admitted in this session.
    fn demo(session_id: u64) -> Self {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, session_id, test_player());
        let mut bench = Self {
            state: InventoryState::default(),
            online,
        };
        bench.tell(InventoryUpdate::Snapshot(
            crate::preview::items()
                .into_iter()
                .filter(|item| item.slot != InventorySlot::CURSOR)
                .collect(),
        ));
        bench.state.demo = true;
        bench
    }

    /// The items as the world has them.
    fn data(&self) -> &Inventory {
        self.online.world().inventory()
    }

    /// The session reports a change to the inventory.
    fn tell(&mut self, update: InventoryUpdate) {
        testing::inventory(&mut self.online, update);
        self.state.refresh(self.data().stale());
    }

    /// The demo's own moves reach the world.
    fn settle(&mut self) {
        for update in std::mem::take(&mut self.state.demo_news) {
            self.tell(update);
        }
    }

    fn click(&mut self, slot: i32, split: bool) {
        self.state.click_slot(
            InventorySlot(slot),
            split,
            &mut self.online,
            &crate::outbox::Outbox::new(None),
        );
        self.settle();
    }

    fn split(&mut self, action: SplitAction) {
        self.state
            .split_action(action, &mut self.online, &crate::outbox::Outbox::new(None));
        self.settle();
    }

    fn store(&mut self) {
        self.state
            .store_cursor(&mut self.online, &crate::outbox::Outbox::new(None));
        self.settle();
    }

    fn select_split(&mut self, slot: i32) {
        self.state
            .select_split(InventorySlot(slot), self.online.world());
    }

    /// Puts five of the rations on the cursor beside a stack of eighteen.
    fn hold_rations(&mut self) {
        let mut cursor = self.data().items()[&InventorySlot(251)].clone();
        cursor.slot = InventorySlot::CURSOR;
        cursor.stack_count = Some(5);
        let mut destination = self.data().items()[&InventorySlot(251)].clone();
        destination.stack_count = Some(18);
        self.tell(InventoryUpdate::Set(vec![cursor, destination]));
    }
}

#[test]
fn an_item_use_carries_the_song_test_for_its_spell_and_the_players_class() {
    use eq_client_core::inventory::{ClickEffect, ClickKind, ItemActivation};
    let mut fields = [""; 120];
    fields[0] = "73";
    // The test player is a Warrior: field 104.
    for (level, class_spell) in [("1", Some(true)), ("255", Some(false)), ("", None)] {
        let mut bench = Bench::demo(9);
        let mut item = bench.data().items().values().next().unwrap().clone();
        item.slot = InventorySlot(13);
        item.activation = ItemActivation {
            effect: Some(ClickEffect {
                spell_id: 73,
                kind: ClickKind::Click,
                required_level: 1,
                effect_level: 1,
                cast_time_ms: 3000,
                recast_delay_seconds: 0,
                recast_type: 0,
            }),
            ..ItemActivation::default()
        };
        bench.tell(InventoryUpdate::Snapshot(vec![item]));
        let Bench { state, online } = &mut bench;
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let sender = crate::outbox::Outbox::new(Some(sender));
        fields[104] = level;
        let spells = crate::spellbook::SpellNames::parse(&fields.join("^"));
        let _ = state.use_slot(
            InventorySlot(13),
            (online, &spells, &eq_client_core::qol::Settings::default()),
            &sender,
            None,
            Vec::new,
        );
        let ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(request),
            ..
        }) = receiver.try_recv().unwrap()
        else {
            panic!("expected item use")
        };
        assert_eq!(request.installed_class_spell, class_spell, "{level:?}");
    }
}

/// Clicks an item of this class and type whose effect is a spell of this
/// target type and field 150: whom the use names, if one goes, and the
/// program's line refused with.
fn aimed_click(
    (class, item_type): (u8, u8),
    charges: i32,
    (target_type, off_caster): (&str, &str),
    chosen: Option<u16>,
) -> (Option<u16>, Option<u32>) {
    use eq_client_core::inventory::{ClickEffect, ClickKind, ItemActivation};
    use eq_client_core::world::TargetMove;
    let mut fields = vec!["0"; 183];
    fields[0] = "73";
    fields[98] = target_type;
    fields[150] = off_caster;
    let spells = crate::spellbook::SpellNames::parse(&fields.join("^"));
    let mut bench = Bench::demo(9);
    let mut item = bench.data().items().values().next().unwrap().clone();
    item.slot = InventorySlot(13);
    item.rules.titanium_item_class = Some(class);
    item.rules.item_type = item_type;
    item.charges = charges;
    item.activation = ItemActivation {
        effect: Some(ClickEffect {
            spell_id: 73,
            kind: ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 3000,
            recast_delay_seconds: 0,
            recast_type: 0,
        }),
        maximum_charges: 5,
        ..ItemActivation::default()
    };
    bench.tell(InventoryUpdate::Snapshot(vec![item]));
    let Bench { state, online } = &mut bench;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let moved = state.use_slot(
        InventorySlot(13),
        (online, &spells, &eq_client_core::qol::Settings::default()),
        &crate::outbox::Outbox::new(Some(sender)),
        chosen,
        Vec::new,
    );
    let named = receiver.try_iter().find_map(|command| match command {
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(request),
            ..
        }) => Some(request.target_id),
        _ => None,
    });
    // A potion that came to its target moves it to the drinker, sent or
    // refused; nothing else here moves it.
    let came = named.is_some() || state.refused_line.is_some();
    let potion = (class, item_type) == (0, 21);
    let drinker = TargetMove(online.world().player().map(|player| player.spawn_id));
    assert_eq!(moved, (potion && came).then_some(drinker));
    (named, state.refused_line.take().map(|line| line.string_id))
}

#[test]
fn a_clicked_item_is_aimed_by_the_same_target_rules_as_a_gem() {
    let own = test_player().spawn_id;
    let (plain, off_caster) = ("0", "1234");
    let foe = Some(65500);
    // Its spell needs a target: refused with the program's line, not cast at
    // the player.
    assert_eq!(
        aimed_click((0, 0), 5, ("5", plain), None),
        (None, Some(214))
    );
    // One the program keeps off the caster, on the caster.
    assert_eq!(
        aimed_click((0, 0), 5, ("5", off_caster), Some(own)),
        (None, Some(210))
    );
    // A self spell needs no target.
    assert_eq!(aimed_click((0, 0), 5, ("6", plain), None), (Some(0), None));
    // A potion goes to its drinker, whatever is chosen, and is refused where
    // the program keeps its spell off them.
    for chosen in [None, foe, Some(own)] {
        assert_eq!(
            aimed_click((0, 21), 5, ("5", plain), chosen),
            (Some(own), None)
        );
        assert_eq!(
            aimed_click((0, 21), 5, ("5", off_caster), chosen),
            (None, Some(210))
        );
    }
    // Type 21 is a potion among common items alone.
    assert_eq!(
        aimed_click((1, 21), 5, ("5", plain), None),
        (None, Some(214))
    );
    // The item's own checks speak first, as in the program.
    assert_eq!(aimed_click((0, 0), 0, ("5", plain), None), (None, None));
}

/// The program asks for a click spell of 2 or more before it turns a potion to
/// its drinker (0x412e0b).
#[test]
fn a_potion_has_a_click_spell_of_two_or_more() {
    use eq_client_core::inventory::{ClickEffect, ClickKind};
    let bench = Bench::demo(9);
    let mut item = bench.data().items().values().next().unwrap().clone();
    item.rules.titanium_item_class = Some(0);
    item.rules.item_type = 21;
    for (spell_id, potion) in [(1, false), (2, true)] {
        item.activation.effect = Some(ClickEffect {
            spell_id,
            kind: ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 0,
            recast_delay_seconds: 0,
            recast_type: 0,
        });
        assert_eq!(super::is_potion(&item), potion, "spell {spell_id}");
    }
    item.activation.effect = None;
    assert!(!super::is_potion(&item));
}

/// The session settles a refused item use's own hold.
fn use_settled(online: &mut OnlineState, request_id: u64) {
    use eq_client_core::{CastAnswer, CastProducerKey, CastProducerOutcome, WorldEvent};
    testing::news(
        online,
        [WorldEvent::CastAnswer(Admitted {
            session_id: 9,
            event: CastAnswer::ProducerSettled {
                producer: CastProducerKey::ItemUse { request_id },
                outcome: CastProducerOutcome::Refused {
                    reason: "Synthetic rejection".into(),
                },
            },
        })],
    );
}

#[test]
fn item_use_queues_current_instance_without_consuming_it_and_rejects_duplicate_or_busy_actions() {
    use eq_client_core::inventory::{ClickEffect, ClickKind, ItemActivation};
    let mut bench = Bench::demo(9);
    let mut item = bench.data().items().values().next().unwrap().clone();
    item.slot = InventorySlot(13);
    item.activation = ItemActivation {
        effect: Some(ClickEffect {
            spell_id: 73,
            kind: ClickKind::Click,
            required_level: 1,
            effect_level: 1,
            cast_time_ms: 1000,
            recast_delay_seconds: 0,
            recast_type: 0,
        }),
        ..ItemActivation::default()
    };
    item.charges = 3;
    bench.tell(InventoryUpdate::Snapshot(vec![item]));
    let before = bench.data().clone();
    let Bench { state, online } = &mut bench;
    let (sender, receiver) = std::sync::mpsc::sync_channel(2);
    let sender = crate::outbox::Outbox::new(Some(sender));
    let spells = crate::spellbook::SpellNames::default();
    let used = |state: &mut InventoryState, online: &OnlineState, target| {
        let _ = state.use_slot(
            InventorySlot(13),
            (online, &spells, &eq_client_core::qol::Settings::default()),
            &sender,
            target,
            Vec::new,
        );
    };
    testing::pending_cast(online, Some(73));
    used(state, online, None);
    assert!(receiver.try_recv().is_err());
    assert_eq!(state.refused, Vec::<String>::new());
    assert!(state.refused_line.is_none());
    testing::pending_cast(online, None);
    used(state, online, Some(65500));
    assert!(receiver.try_recv().is_err());
    used(state, online, None);
    let ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Use(request),
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected item use")
    };
    let request = stamp.on(request);
    assert_eq!(request.command.slot, InventorySlot(13));
    assert_eq!(request.stamp.session_id, 9);
    assert_eq!(request.command.revision, before.revision());
    assert_eq!(request.command.target_id, 0);
    assert_eq!(online.world().inventory(), &before);
    used(state, online, None);
    assert!(receiver.try_recv().is_err());
    // Elapsing the rate limit cannot replace a request awaiting worker feedback.
    state.actions.last_use = Instant::now().checked_sub(std::time::Duration::from_secs(2));
    used(state, online, None);
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        state.actions.pending_use,
        Some((9, request.command.request_id))
    );
    state.item_use_result(8, request.command.request_id, None, true);
    state.item_use_result(9, request.command.request_id + 1, None, true);
    used(state, online, None);
    assert!(receiver.try_recv().is_err());
    state.item_use_result(
        9,
        request.command.request_id,
        Some("Synthetic rejection".into()),
        true,
    );
    use_settled(online, request.command.request_id);
    used(state, online, None);
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Use(next),
        ..
    }) = receiver.try_recv().unwrap()
    else {
        panic!("expected a fresh manual item-use request")
    };
    assert_eq!(next.request_id, request.command.request_id + 1);
    state.cancel_actions();
    let _ = state.use_slot(
        InventorySlot(13),
        (online, &spells, &eq_client_core::qol::Settings::default()),
        &crate::outbox::Outbox::new(None),
        None,
        Vec::new,
    );
    assert!(state.actions.last_use.is_none());
    testing::connect(online, false);
    used(state, online, None);
    assert!(receiver.try_recv().is_err());
    assert_eq!(online.world().inventory(), &before);
}

#[test]
fn item_use_feedback_ignores_old_replies_and_never_claims_effect_success() {
    let mut bench = Bench::demo(9);
    let before = bench.data().clone();
    let state = &mut bench.state;
    state.actions.pending_use = Some((9, 2));
    state.actions.message = "Queued".into();
    state.item_use_result(9, 1, Some("old rejection".into()), true);
    state.item_use_result(8, 2, None, true);
    assert_eq!(state.actions.message, "Queued");
    state.item_use_result(9, 2, Some("Target unavailable".into()), true);
    assert_eq!(
        state.actions.message,
        "Item use rejected: Target unavailable"
    );
    // Only the refusal is on its way to the chat; progress stays here.
    assert_eq!(state.refused, ["Item use rejected: Target unavailable"]);
    state.actions.pending_use = Some((9, 3));
    state.item_use_result(9, 3, None, true);
    assert_eq!(
        state.actions.message,
        "Item-use packet submitted; waiting for server result"
    );
    state.item_use_result(9, 2, Some("late duplicate".into()), true);
    assert!(state.actions.message.contains("submitted"));
    assert_eq!(state.refused.len(), 1);
    state.actions.pending_use = Some((9, 4));
    state.next_use_id = 4;
    state.cancel_actions();
    state.item_use_result(9, 4, None, true);
    assert_eq!(state.actions.message, "");
    assert_eq!(state.next_use_id, 4);
    assert_eq!(bench.data(), &before);
}

#[test]
fn a_refusal_the_program_already_said_stays_out_of_the_chat() {
    // The server's own line already told the player (the cast refusal
    // the item's click effect gets), so the Actions window keeps the
    // reason and nothing more goes to the chat.
    let mut bench = Bench::demo(9);
    let state = &mut bench.state;
    state.actions.pending_use = Some((9, 2));
    state.item_use_result(9, 2, Some("Too distracted".into()), false);
    assert_eq!(state.actions.message, "Item use rejected: Too distracted");
    assert_eq!(state.refused, Vec::<String>::new());
    assert_eq!(state.actions.pending_use, None);
}

#[test]
fn plain_stack_click_waits_for_quantity_before_posting_a_move() {
    let mut bench = Bench::demo(7);
    let before = bench.data().clone();
    let available = before.items()[&InventorySlot(251)].stack_count.unwrap();
    let Bench { state, online } = &mut bench;
    state.demo = false;
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let sender = Outbox::new(Some(tx));
    state.left_click_slot(InventorySlot(251), false, false, online, &sender);
    assert_eq!(state.picked(), Some((available, available)));
    assert_eq!(online.world().inventory(), &before);
    assert!(rx.try_recv().is_err());
    state.clear_amount();
    state.type_digit(2);
    state.split_action(SplitAction::Confirm, online, &sender);
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Move(request),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected the confirmed quantity move");
    };
    assert_eq!(
        (request.from, request.to),
        (InventorySlot(251), InventorySlot::CURSOR)
    );
    assert_eq!(
        request.quantity,
        MoveQuantity::Count(NonZeroU32::new(2).unwrap())
    );
    assert_eq!(
        online.world().inventory().items()[&InventorySlot::CURSOR].stack_count,
        Some(2)
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn stack_pickup_accepts_the_received_count_in_a_pack_bag_or_open_bank() {
    for slot in [InventorySlot(23), InventorySlot(251), InventorySlot(2000)] {
        let mut bench = Bench::demo(7);
        let mut items: Vec<_> = bench
            .data()
            .items()
            .values()
            .filter(|item| item.slot != slot)
            .cloned()
            .collect();
        let mut stack = bench.data().items()[&InventorySlot(251)].clone();
        stack.slot = slot;
        stack.stack_count = Some(13);
        items.push(stack);
        bench.tell(InventoryUpdate::Snapshot(items));
        bench.state.demo_banker = slot.is_personal_bank().then_some("Preview banker");
        bench
            .state
            .left_click_slot(slot, false, false, &mut bench.online, &Outbox::new(None));
        assert_eq!(bench.state.picked(), Some((13, 13)));
        assert!(!bench.data().items().contains_key(&InventorySlot::CURSOR));
        bench.split(SplitAction::Confirm);
        assert_eq!(
            bench.data().items()[&InventorySlot::CURSOR].stack_count,
            Some(13)
        );
        assert!(!bench.data().items().contains_key(&slot));
    }
}

#[test]
fn stack_pickup_never_splits_an_existing_trade_offer() {
    let mut bench = Bench::demo(7);
    let mut item = bench.data().items()[&InventorySlot(251)].clone();
    let offered = InventorySlot(3000);
    item.slot = offered;
    bench.tell(InventoryUpdate::Snapshot(vec![item]));
    let before = bench.data().clone();
    for (whole, one) in [(false, false), (true, false), (false, true), (true, true)] {
        bench
            .state
            .left_click_slot(offered, whole, one, &mut bench.online, &Outbox::new(None));
        bench.settle();
        assert!(bench.state.picked().is_none());
        assert_eq!(bench.data(), &before);
        assert_eq!(bench.state.refused, Vec::<String>::new());
    }
}

#[test]
fn stack_modifiers_post_whole_or_one_without_a_quantity_picker() {
    for (whole, one) in [(true, false), (false, true), (true, true)] {
        let mut bench = Bench::demo(7);
        let available = bench.data().items()[&InventorySlot(251)]
            .stack_count
            .unwrap();
        let Bench { state, online } = &mut bench;
        state.demo = false;
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let sender = Outbox::new(Some(tx));
        state.left_click_slot(InventorySlot(251), whole, one, online, &sender);
        assert_eq!(state.picked(), None);
        let ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(request),
            ..
        }) = rx.try_recv().unwrap()
        else {
            panic!("expected a modifier's move");
        };
        assert_eq!(
            request.quantity,
            if whole {
                MoveQuantity::Whole
            } else {
                MoveQuantity::Count(NonZeroU32::MIN)
            }
        );
        assert_eq!(
            online.world().inventory().items()[&InventorySlot::CURSOR].stack_count,
            Some(if whole { available } else { 1 })
        );
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn stack_modifiers_preserve_cursor_placement_and_single_items() {
    for (whole, one) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut bench = Bench::demo(7);
        bench.hold_rations();
        bench.state.left_click_slot(
            InventorySlot(251),
            whole,
            one,
            &mut bench.online,
            &Outbox::new(None),
        );
        bench.settle();
        assert_eq!(bench.state.picked(), None);
        assert_eq!(
            bench.data().items()[&InventorySlot(251)].stack_count,
            Some(20)
        );
        assert_eq!(
            bench.data().items()[&InventorySlot::CURSOR].stack_count,
            Some(3)
        );
        let mut single = bench
            .data()
            .items()
            .values()
            .find(|item| item.bag_slots == 0 && item.stack_count.is_none())
            .unwrap()
            .clone();
        single.slot = InventorySlot(23);
        bench.tell(InventoryUpdate::Snapshot(vec![single.clone()]));
        bench.state.left_click_slot(
            InventorySlot(23),
            whole,
            one,
            &mut bench.online,
            &Outbox::new(None),
        );
        bench.settle();
        assert_eq!(bench.state.picked(), None);
        assert_eq!(
            bench.data().items()[&InventorySlot::CURSOR].details,
            single.details
        );
        assert!(!bench.data().items().contains_key(&InventorySlot(23)));
    }
}

#[test]
fn quantity_picker_moves_selected_count_and_rejects_stale_selections() {
    let mut bench = Bench::demo(7);
    bench.select_split(251);
    bench.split(SplitAction::Minimum);
    bench.split(SplitAction::More);
    bench.split(SplitAction::More);
    bench.split(SplitAction::Confirm);
    assert_eq!(
        bench.data().items()[&InventorySlot::CURSOR].stack_count,
        Some(3)
    );
    assert_eq!(
        bench.data().items()[&InventorySlot(251)].stack_count,
        Some(17)
    );
    assert!(bench.state.actions.split.is_none());
    bench.click(251, false);
    bench.select_split(251);
    bench.split(SplitAction::Maximum);
    assert_eq!(bench.state.actions.split.as_ref().unwrap().amount, 20);
    bench.split(SplitAction::More);
    assert_eq!(bench.state.actions.split.as_ref().unwrap().amount, 20);
    bench.split(SplitAction::Minimum);
    bench.split(SplitAction::Less);
    assert_eq!(bench.state.actions.split.as_ref().unwrap().amount, 1);
    bench.tell(InventoryUpdate::Invalidated);
    let before = bench.data().clone();
    bench.split(SplitAction::Confirm);
    assert_eq!(bench.data(), &before);
    assert!(bench.state.actions.split.is_none());
}

/// Enter in the quantity window takes the number typed though earlier moves
/// settled and other items changed while it was open, and nothing once the
/// stack itself is another.
#[test]
fn quantity_picker_stays_with_its_own_stack() {
    for (update, taken) in [
        (InventoryUpdate::Settled, true),
        (InventoryUpdate::Remove(InventorySlot(23)), true),
        (
            InventoryUpdate::Consume {
                slot: InventorySlot(251),
                charge: false,
            },
            false,
        ),
    ] {
        let mut bench = Bench::demo(7);
        bench.select_split(251);
        bench.state.clear_amount();
        bench.state.type_digit(5);
        bench.tell(update);
        bench.split(SplitAction::Confirm);
        let cursor = bench.data().items().get(&InventorySlot::CURSOR);
        assert_eq!(cursor.and_then(|item| item.stack_count), taken.then_some(5));
        assert_eq!(
            bench.state.refused.is_empty(),
            taken,
            "a press that does nothing says why"
        );
    }
}

#[test]
fn coins_accepted_after_their_place_holds_fewer_are_chosen_again() {
    use eq_client_core::{Coins, WorldEvent};
    let mut bench = Bench::demo(7);
    let purse = |gold| {
        WorldEvent::Coins(Coins {
            gold,
            ..Coins::default()
        })
    };
    testing::news(&mut bench.online, [purse(40)]);
    bench.state.select_coins(CoinPlace::Purse, Coin::Gold, 40);
    bench.state.slide_amount(1.0);
    // A purchase spends some of the gold while the window is open.
    testing::news(&mut bench.online, [purse(25)]);
    bench.split(SplitAction::Confirm);
    assert!(bench.state.take_coins().is_none());
    assert_eq!(
        bench.state.refused,
        ["The coins changed; choose them again"]
    );
    assert!(bench.state.picked().is_none());
    // What the purse still holds can be taken.
    bench.state.select_coins(CoinPlace::Purse, Coin::Gold, 25);
    bench.split(SplitAction::Confirm);
    let taken = bench.state.take_coins().unwrap();
    assert_eq!((taken.coin, taken.amount), (Coin::Gold, 25));
}

#[test]
fn the_quantity_windows_slider_and_number_set_the_amount() {
    let mut bench = Bench::demo(7);
    bench.select_split(251);
    let state = &mut bench.state;
    assert_eq!(state.picked(), Some((20, 20)));
    assert_eq!(state.amount_along(), Some(1.0));
    // The slider runs from one at its left end to all at its right.
    state.slide_amount(0.0);
    assert_eq!(state.amount_along(), Some(0.0));
    state.slide_amount(1.0);
    assert_eq!(state.picked(), Some((20, 20)));
    state.slide_amount(0.5);
    assert_eq!(state.picked(), Some((11, 20)));
    state.slide_amount(-3.0);
    assert_eq!(state.picked(), Some((1, 20)));
    state.slide_amount(9.0);
    assert_eq!(state.amount_along(), Some(1.0));
    // Typing goes on from the number's end; Backspace takes the last
    // digit, and a number over the stack is all of it.
    state.erase_digit();
    state.erase_digit();
    assert_eq!(state.picked(), Some((0, 20)));
    state.type_digit(1);
    state.type_digit(5);
    assert_eq!(state.picked(), Some((15, 20)));
    state.type_digit(4);
    assert_eq!(state.picked(), Some((20, 20)));
    // Accepting a number typed away takes nothing.
    state.erase_digit();
    state.erase_digit();
    let before = bench.data().clone();
    bench.split(SplitAction::Confirm);
    assert_eq!(bench.data(), &before);
    assert!(bench.state.picked().is_none());
    bench.select_split(251);
    bench.state.cancel_split();
    assert!(bench.state.picked().is_none());
}

#[test]
fn automatic_storage_merges_then_places_remainder_and_stops() {
    let mut bench = Bench::demo(7);
    bench.hold_rations();
    bench.state.actions.auto_store = true;
    bench.store();
    assert_eq!(
        bench.data().items()[&InventorySlot::CURSOR].stack_count,
        Some(3)
    );
    bench.store();
    assert!(!bench.data().items().contains_key(&InventorySlot::CURSOR));
    assert_eq!(
        bench.data().items()[&InventorySlot(24)].stack_count,
        Some(3)
    );
    bench.store();
    assert!(!bench.state.actions.auto_store);
}

#[test]
fn automatic_storage_projects_remainder_without_feedback_and_stops_on_rejection() {
    let mut bench = Bench::demo(7);
    bench.hold_rations();
    let original = bench.data().clone();
    let Bench { state, online } = &mut bench;
    state.demo = false;
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = crate::outbox::Outbox::new(Some(tx));
    state.actions.auto_store = true;
    state.store_cursor(online, &sender);
    state.store_cursor(online, &sender);
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Move(first),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("first move")
    };
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Move(second),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("remainder move")
    };
    assert_eq!(
        second.sequence.unwrap().after,
        Some(first.sequence.unwrap().id)
    );
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    for request in [first, second] {
        testing::news(
            online,
            [eq_client_core::WorldEvent::InventoryAnswer(Admitted {
                session_id: 7,
                event: InventoryAnswer::Action {
                    revision: request.revision,
                    sequence: request.sequence,
                    update: None,
                    error: Some("Rejected".into()),
                },
            })],
        );
        state.action_result(
            7,
            request.revision,
            Some("Rejected".into()),
            true,
            online.world().inventory(),
        );
    }
    state.store_cursor(online, &sender);
    assert!(!state.actions.auto_store);
    assert!(rx.try_recv().is_err());
    assert_eq!(online.world().inventory(), &original);
}

#[test]
fn clicking_matching_stack_merges_the_cursor_back_into_it() {
    let mut bench = Bench::demo(7);
    bench.click(251, true);
    assert_eq!(
        bench.data().items()[&InventorySlot::CURSOR].stack_count,
        Some(1)
    );
    bench.click(251, false);
    assert!(!bench.data().items().contains_key(&InventorySlot::CURSOR));
    assert_eq!(
        bench.data().items()[&InventorySlot(251)].stack_count,
        Some(20)
    );
}

#[test]
fn merging_fills_destination_and_leaves_excess_on_cursor() {
    let mut bench = Bench::demo(7);
    bench.hold_rations();
    bench.click(251, false);
    assert_eq!(
        bench.data().items()[&InventorySlot::CURSOR].stack_count,
        Some(3)
    );
    assert_eq!(
        bench.data().items()[&InventorySlot(251)].stack_count,
        Some(20)
    );
    assert!(bench.state.actions.message.contains("on the cursor"));
    let before = bench.data().clone();
    bench.click(251, false);
    assert_eq!(bench.data(), &before);
    assert!(bench.state.actions.message.contains("full"));
}

#[test]
fn demo_moves_filled_bags_splits_stacks_and_equips_using_the_shared_validator() {
    let mut bench = Bench::demo(7);
    bench.click(22, false);
    bench.click(24, false);
    assert!(bench.data().items().contains_key(&InventorySlot(271)));
    assert!(!bench.data().items().contains_key(&InventorySlot(251)));
    bench.click(271, true);
    bench.click(25, false);
    assert_eq!(
        bench.data().items()[&InventorySlot(271)].stack_count,
        Some(19)
    );
    assert_eq!(
        bench.data().items()[&InventorySlot(25)].stack_count,
        Some(1)
    );
    bench.click(13, false);
    bench.click(22, false);
    assert!(!bench.data().items().contains_key(&InventorySlot(13)));
    bench.click(22, false);
    bench.click(13, false);
    assert_eq!(
        bench.data().items()[&InventorySlot(13)].details.name,
        "Preview sword"
    );
    assert!(bench.state.actions.pending.is_none());
}

#[test]
fn updates_preserve_the_real_cursor_and_view_only_slots_never_move() {
    let mut bench = Bench::demo(7);
    bench.click(251, false);
    bench.tell(InventoryUpdate::Set(vec![
        crate::preview::items()[0].clone(),
    ]));
    assert!(bench.data().items().contains_key(&InventorySlot::CURSOR));
    bench.click(24, false);
    assert!(bench.data().items().contains_key(&InventorySlot(24)));
    let before = bench.data().clone();
    bench.click(2000, false);
    assert_eq!(bench.data(), &before);
}

#[test]
fn queue_failure_preserves_projection_and_refused_chain_never_replays() {
    let mut bench = Bench::demo(7);
    let before = bench.data().clone();
    let Bench { state, online } = &mut bench;
    state.demo = false;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let sender = crate::outbox::Outbox::new(Some(tx));
    assert!(state.click_slot(InventorySlot(251), false, online, &sender));
    let picked = online.world().inventory().clone();
    assert!(picked.predicted());
    assert!(!state.click_slot(InventorySlot(24), false, online, &sender));
    assert_eq!(online.world().inventory(), &picked);
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Move(first),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("pick up")
    };
    assert!(state.click_slot(InventorySlot(25), false, online, &sender));
    let ClientCommand::Inventory(Stamped {
        command: InventoryCommand::Move(second),
        ..
    }) = rx.try_recv().unwrap()
    else {
        panic!("place")
    };
    assert_eq!(
        (second.from, second.to),
        (InventorySlot::CURSOR, InventorySlot(25))
    );
    for request in [first, second] {
        testing::news(
            online,
            [eq_client_core::WorldEvent::InventoryAnswer(Admitted {
                session_id: 7,
                event: InventoryAnswer::Action {
                    revision: request.revision,
                    sequence: request.sequence,
                    update: None,
                    error: Some("Rejected".into()),
                },
            })],
        );
        state.action_result(
            7,
            request.revision,
            Some("Rejected".into()),
            true,
            online.world().inventory(),
        );
    }
    assert_eq!(online.world().inventory(), &before);
    assert!(!online.world().inventory_moves_pending());
    assert_eq!(state.actions.message, "Rejected");
    testing::connect(online, false);
    assert!(!state.click_slot(InventorySlot(251), false, online, &sender));
    assert!(rx.try_recv().is_err());
}

#[test]
fn banking_tracks_nearby_service_and_projects_only_valid_queued_moves() {
    let mut bench = Bench::demo(7);
    bench.state.demo = false;
    let before = bench.data().clone();
    let Bench { state, online } = &mut bench;
    testing::spawn_entry(
        online,
        9,
        eq_client_core::SpawnState {
            body_type: None,
            class: Some(40),
            spawn_id: 9,
            name: "Synthetic banker".into(),
            kind: eq_client_core::SpawnKind::Npc,
            race: 1,
            gender: 0,
            position: eq_client_core::WorldPosition::default(),
            velocity: [0.0; 3],
            forward: 0.0,
            walk_speed: 0.0,
            run_speed: 0.0,
            size: 6.0,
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
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = crate::outbox::Outbox::new(Some(tx));
    state.follow_bank(online.world());
    assert!(state.bank_open(online.world()));
    // The bank's window names the banker in reach.
    assert_eq!(state.banker(online.world()), "Synthetic banker");
    state.click_slot(InventorySlot(2000), false, online, &sender);
    assert!(
        matches!(rx.try_recv().unwrap(), ClientCommand::Inventory(Stamped { command: InventoryCommand::Move(request), .. })
        if request.from == InventorySlot(2000) && request.to == InventorySlot::CURSOR)
    );
    assert_eq!(online.world().inventory().revision(), before.revision() + 1);
    assert!(
        online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot::CURSOR)
    );
    assert!(
        !online
            .world()
            .inventory()
            .items()
            .contains_key(&InventorySlot(2000))
    );
    state.tab = super::super::Tab::Bank;
    testing::place_axis(online, |position| position.x = 21.0);
    state.follow_bank(online.world());
    assert!(!state.bank_open(online.world()));
    assert_eq!(state.banker(online.world()), "");
    assert_eq!(state.tab, super::super::Tab::Inventory);
    // Closing the bank never discards a move already submitted to the worker.
    assert!(state.actions.pending.is_some());
    testing::place_axis(online, |position| position.x = 0.0);
    state.follow_bank(online.world());
    assert!(state.bank_open(online.world()));
    testing::connect(online, false);
    state.follow_bank(online.world());
    assert!(!state.bank_open(online.world()));
    testing::connect(online, true);
    testing::news(online, [eq_client_core::WorldEvent::Despawn(9)]);
    state.follow_bank(online.world());
    assert!(!state.bank_open(online.world()));
}

use eq_client_core::{ItemDetails, inventory::InventoryItem};

/// The demo's items with `cursor` on the cursor, for a real session.
fn with_cursor(cursor: InventoryItem, keep: impl Fn(&InventoryItem) -> bool) -> Bench {
    let mut bench = Bench::demo(7);
    let mut items: Vec<_> = crate::preview::items()
        .into_iter()
        .filter(|item| item.slot != InventorySlot::CURSOR && keep(item))
        .collect();
    items.push(InventoryItem {
        slot: InventorySlot::CURSOR,
        ..cursor
    });
    bench.tell(InventoryUpdate::Snapshot(items));
    bench.state.demo = false;
    bench
}

fn preview(id: u32) -> InventoryItem {
    crate::preview::items()
        .into_iter()
        .find(|item| item.details.id == id)
        .unwrap()
}

fn auto_move(bench: &mut Bench) -> (anyhow::Result<bool>, Vec<(InventorySlot, InventorySlot)>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = Outbox::new(Some(tx));
    let Bench { state, online } = bench;
    let result = state.auto_inventory(online, &sender);
    let moves = rx
        .try_iter()
        .filter_map(|command| match command {
            ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Move(request),
                ..
            }) => Some((request.from, request.to)),
            _ => None,
        })
        .collect();
    (result, moves)
}

/// `/autoinventory` with this much platinum in the purse and on the
/// cursor, and no item there: the coin moves it sent.
fn coins_put_away(purse: u32, cursor: u32) -> Vec<eq_client_core::money::CoinTransfer> {
    let mut bench = Bench::demo(7);
    bench.state.demo = false;
    let platinum = |platinum| eq_client_core::Coins {
        platinum,
        ..eq_client_core::Coins::default()
    };
    testing::news(
        &mut bench.online,
        [
            eq_client_core::WorldEvent::Coins(platinum(purse)),
            eq_client_core::WorldEvent::CoinsElsewhere {
                cursor: platinum(cursor),
                bank: eq_client_core::Coins::default(),
                given: eq_client_core::Coins::default(),
                offered: eq_client_core::Coins::default(),
            },
        ],
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sender = Outbox::new(Some(tx));
    let Bench { state, online } = &mut bench;
    assert!(state.auto_inventory(online, &sender).unwrap());
    rx.try_iter()
        .filter_map(|command| match command {
            ClientCommand::Coins(Stamped {
                command: CoinCommand::Move { transfer, .. },
                ..
            }) => Some(transfer),
            _ => None,
        })
        .collect()
}

#[test]
fn autoinventory_puts_the_cursors_coins_in_the_purse_unless_past_a_billion() {
    use eq_client_core::money::{Coin, CoinPlace, CoinTransfer};
    assert_eq!(
        coins_put_away(999_999_990, 10),
        [CoinTransfer {
            from: CoinPlace::Cursor,
            to: CoinPlace::Purse,
            coin: Coin::Platinum,
            into: Coin::Platinum,
            amount: 10,
        }]
    );
    // One past the billion is silent, and nothing goes.
    assert_eq!(coins_put_away(999_999_991, 10), []);
    // No coins and no item: nothing to do.
    assert_eq!(coins_put_away(5, 0), []);
}

#[test]
fn autoinventory_wears_what_fits_then_takes_the_first_general_slot() {
    // The sword's own worn slot is empty: it goes there.
    let mut bench = with_cursor(preview(1), |item| item.details.id != 1);
    let (result, moves) = auto_move(&mut bench);
    assert!(result.unwrap());
    assert_eq!(moves, [(InventorySlot::CURSOR, InventorySlot(13))]);
    // The lantern can't be worn: the first empty general slot, past the
    // two bags.
    let mut bench = with_cursor(preview(5), |_| true);
    let (result, moves) = auto_move(&mut bench);
    assert!(result.unwrap());
    assert_eq!(moves, [(InventorySlot::CURSOR, InventorySlot(24))]);
}

#[test]
fn autoinventory_keeps_weight_and_known_strength_through_a_zone_with_an_unresolved_worn_effect() {
    use eq_client_core::{
        BaseAttributes, EquipmentRules, GameDialect, ItemBonuses, SpeedInputState,
        SpeedInputUnavailable, WorldEvent,
    };
    use eq_network_game::items::WornEffect;

    let mut bench = Bench::demo(1);
    bench.state.demo = false;
    testing::generation(&mut bench.online, GameDialect::Titanium);
    let mut sword = preview(1);
    sword.slot = InventorySlot::CURSOR;
    sword.details.weight_tenths = 37;
    sword.details.bonuses = Some(ItemBonuses {
        strength: 5,
        ..ItemBonuses::default()
    });
    sword.details.equipment = Some(EquipmentRules {
        worn: Some(WornEffect {
            spell_id: 42,
            effect_type: 2,
            level: 0,
            level2: 0,
        }),
        ..EquipmentRules::default()
    });
    sword.details.classes = u32::MAX;
    sword.details.races = u32::MAX;
    let names = crate::spellbook::SpellNames::default();
    let load = |bench: &Bench| crate::speed::load(bench.online.world(), &names);
    for (admission, strength) in [(2, 80), (3, 90)] {
        let mut player = test_player();
        player.base_attributes = Some(BaseAttributes {
            strength,
            ..BaseAttributes::default()
        });
        testing::admit(&mut bench.online, admission, player);
        testing::empty_carried_coins(&mut bench.online);
        testing::news(&mut bench.online, [WorldEvent::BuffSnapshot(Vec::new())]);
        if admission == 2 {
            bench.tell(InventoryUpdate::Snapshot(vec![sword.clone()]));
            assert_eq!(load(&bench), Some((3, Some(80))));
            let (result, moves) = auto_move(&mut bench);
            assert!(result.unwrap());
            assert_eq!(moves, [(InventorySlot::CURSOR, InventorySlot(13))]);
            assert_eq!(load(&bench), Some((3, Some(80))));
            sword.slot = InventorySlot(13);
        }
        // The new equipment is received. Movement still needs the missing effect.
        bench.tell(InventoryUpdate::Snapshot(vec![sword.clone()]));
        assert!(matches!(
            crate::speed::inputs(bench.online.world(), &names, false),
            SpeedInputState::Unavailable(SpeedInputUnavailable::Effects)
        ));
        assert_eq!(
            load(&bench),
            Some((3, Some(if admission == 2 { 85 } else { 95 })))
        );
    }
}

#[test]
fn autoinventory_with_no_room_sends_nothing_and_an_empty_cursor_is_nothing_to_do() {
    let mut bench = with_cursor(preview(5), |item| !item.slot.is_carried());
    let mut fillers: Vec<_> = (22..=29)
        .map(|slot| InventoryItem {
            slot: InventorySlot(slot),
            details: ItemDetails {
                id: 100 + u32::try_from(slot).unwrap(),
                ..preview(5).details
            },
            ..preview(5)
        })
        .collect();
    fillers.push(InventoryItem {
        slot: InventorySlot::CURSOR,
        ..preview(5)
    });
    bench.tell(InventoryUpdate::Snapshot(fillers));
    let (result, moves) = auto_move(&mut bench);
    assert!(!result.unwrap());
    assert_eq!(moves, []);
    let mut empty = Bench::demo(7);
    empty.state.demo = false;
    let (result, moves) = auto_move(&mut empty);
    assert!(result.unwrap());
    assert_eq!(moves, []);
}

fn test_player() -> eq_client_core::PlayerState {
    eq_client_core::PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id: 1,
        race: 1,
        gender: 0,
        level: 60,
        position: eq_client_core::WorldPosition::default(),
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 0.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

fn carried_merge_bench(reduction: u8) -> (Bench, Vec<InventoryItem>) {
    let mut bench = Bench::demo(7);
    bench.state.demo = false;
    testing::generation(&mut bench.online, eq_client_core::GameDialect::Titanium);
    let mut player = test_player();
    player.base_attributes = Some(eq_client_core::BaseAttributes {
        strength: 80,
        ..eq_client_core::BaseAttributes::default()
    });
    testing::admit(&mut bench.online, 8, player);
    testing::empty_carried_coins(&mut bench.online);
    testing::news(
        &mut bench.online,
        [eq_client_core::WorldEvent::BuffSnapshot(Vec::new())],
    );
    let mut held = preview(1);
    held.slot = InventorySlot::CURSOR;
    held.details.id = 9901;
    held.details.name = "Synthetic merge stack".into();
    held.details.weight_tenths = 100;
    held.details.slots = 0;
    held.details.bonuses = Some(eq_client_core::ItemBonuses::default());
    held.details.equipment = Some(eq_client_core::EquipmentRules::default());
    held.stack_count = Some(2);
    held.rules.stack_size = 20;
    let mut bag = held.clone();
    bag.slot = InventorySlot(22);
    bag.details.id = 9902;
    bag.details.name = "Synthetic reduction bag".into();
    bag.details.weight_tenths = 10;
    bag.stack_count = None;
    bag.bag_slots = 2;
    bag.rules.bag_size = 10;
    bag.rules.bag_weight_reduction = reduction;
    let mut stacked = held.clone();
    stacked.slot = InventorySlot(251);
    stacked.stack_count = Some(3);
    let before = vec![bag, held, stacked];
    bench.tell(InventoryUpdate::Snapshot(before.clone()));
    (bench, before)
}

#[test]
fn autoinventory_bag_stack_merge_keeps_display_load_through_submission_and_rollback() {
    use eq_client_core::{SpeedInputUnavailable, WorldEvent};
    for reduction in [0, 50, 100] {
        let (mut bench, before) = carried_merge_bench(reduction);
        let names = crate::spellbook::SpellNames::default();
        let before_weight = u16::from(210 - reduction) / 10;
        let after_weight = u16::from(110 - reduction) / 10;
        assert_eq!(
            crate::speed::load(bench.online.world(), &names),
            Some((before_weight, Some(80)))
        );
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let sender = Outbox::new(Some(tx));
        let original = bench.online.world().worker_inventory().clone();
        assert!(
            bench
                .state
                .auto_inventory(&mut bench.online, &sender)
                .unwrap()
        );
        let ClientCommand::Inventory(sent) = rx.try_recv().unwrap() else {
            panic!("expected inventory request")
        };
        let InventoryCommand::Move(request) = sent.command else {
            panic!("expected move")
        };
        assert_eq!(
            (request.from, request.to),
            (InventorySlot::CURSOR, InventorySlot(251))
        );
        assert_eq!(bench.online.world().worker_inventory(), &original);
        assert_eq!(
            crate::speed::load(bench.online.world(), &names),
            Some((after_weight, Some(80)))
        );
        let forecast = crate::speed::display_load(bench.online.world(), &names).unwrap();
        assert!(forecast.forecasted);
        assert_eq!(forecast.capacity, Some(80));
        // Production queue result: only the worker prediction, not a receipt.
        let update = InventoryUpdate::Prediction(
            bench
                .online
                .world()
                .inventory()
                .items()
                .values()
                .cloned()
                .collect(),
        );
        testing::news(
            &mut bench.online,
            [WorldEvent::InventoryAnswer(Admitted {
                session_id: sent.stamp.session_id,
                event: InventoryAnswer::Action {
                    revision: request.revision,
                    sequence: request.sequence,
                    update: Some(update),
                    error: None,
                },
            })],
        );
        assert_eq!(
            bench.online.world().movement_weight(),
            Err(SpeedInputUnavailable::Prediction)
        );
        assert_eq!(
            crate::speed::load(bench.online.world(), &names),
            Some((after_weight, Some(80)))
        );
        assert!(
            crate::speed::display_load(bench.online.world(), &names)
                .unwrap()
                .forecasted
        );
        let received = bench.online.world().worker_inventory().items()[&InventorySlot(251)].clone();
        bench.tell(InventoryUpdate::Set(vec![received]));
        assert_eq!(
            crate::speed::load(bench.online.world(), &names),
            Some((after_weight, Some(80)))
        );
        bench.tell(InventoryUpdate::Snapshot(before));
        assert_eq!(
            crate::speed::load(bench.online.world(), &names),
            Some((before_weight, Some(80)))
        );
        assert!(
            rx.try_recv().is_err(),
            "display reads do not send more moves"
        );
    }
}

#[test]
fn failed_send_and_refused_bag_merge_do_not_create_a_display_forecast() {
    for refused_after_queue in [false, true] {
        let (mut bench, before) = carried_merge_bench(50);
        let names = crate::spellbook::SpellNames::default();
        if refused_after_queue {
            let (tx, rx) = std::sync::mpsc::sync_channel(4);
            assert!(
                bench
                    .state
                    .auto_inventory(&mut bench.online, &Outbox::new(Some(tx)))
                    .unwrap()
            );
            let ClientCommand::Inventory(sent) = rx.try_recv().unwrap() else {
                panic!("expected inventory request")
            };
            let InventoryCommand::Move(request) = sent.command else {
                panic!("expected move")
            };
            testing::news(
                &mut bench.online,
                [eq_client_core::WorldEvent::InventoryAnswer(Admitted {
                    session_id: sent.stamp.session_id,
                    event: InventoryAnswer::Action {
                        revision: request.revision,
                        sequence: request.sequence,
                        update: None,
                        error: Some("Synthetic refusal".into()),
                    },
                })],
            );
        } else {
            assert!(
                bench
                    .state
                    .auto_inventory(&mut bench.online, &Outbox::new(None))
                    .is_err()
            );
        }
        assert_eq!(
            bench
                .online
                .world()
                .inventory()
                .items()
                .values()
                .cloned()
                .collect::<Vec<_>>(),
            {
                let mut expected = before;
                expected.sort_by_key(|item| item.slot);
                expected
            }
        );
        let load = crate::speed::display_load(bench.online.world(), &names).unwrap();
        assert_eq!(
            (load.weight, load.capacity, load.forecasted),
            (16, Some(80), false)
        );
    }
}

#[test]
fn load_forecast_keeps_admission_coin_stale_and_capacity_uncertainty_separate() {
    let (mut bench, before) = carried_merge_bench(50);
    let names = crate::spellbook::SpellNames::default();
    let mut player = test_player();
    // Fresh admission has no borrowed inventory or coin knowledge.
    testing::admit(&mut bench.online, 9, player.clone());
    assert_eq!(
        crate::speed::display_load(bench.online.world(), &names),
        None
    );
    bench.tell(InventoryUpdate::Snapshot(before.clone()));
    assert_eq!(
        crate::speed::display_load(bench.online.world(), &names),
        None
    );
    testing::empty_carried_coins(&mut bench.online);
    testing::news(
        &mut bench.online,
        [eq_client_core::WorldEvent::BuffSnapshot(Vec::new())],
    );
    let load = crate::speed::display_load(bench.online.world(), &names).unwrap();
    assert_eq!(
        (load.weight, load.capacity, load.forecasted),
        (16, None, false)
    );
    bench.tell(InventoryUpdate::Invalidated);
    assert_eq!(
        crate::speed::display_load(bench.online.world(), &names),
        None
    );
    player.base_attributes = Some(eq_client_core::BaseAttributes {
        strength: 95,
        ..eq_client_core::BaseAttributes::default()
    });
    testing::admit(&mut bench.online, 10, player);
    testing::empty_carried_coins(&mut bench.online);
    testing::news(
        &mut bench.online,
        [eq_client_core::WorldEvent::BuffSnapshot(Vec::new())],
    );
    bench.tell(InventoryUpdate::Snapshot(before));
    assert_eq!(
        crate::speed::load(bench.online.world(), &names),
        Some((16, Some(95)))
    );
}
