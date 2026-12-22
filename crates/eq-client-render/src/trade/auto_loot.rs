//! Opt-in corpse opening; transfers keep the ordinary reply-driven Loot All path.
use super::TradeState;
use crate::{
    online::OnlineState,
    outbox::{Outbox, Stamp},
};
use eq_client_core::{SpawnKind, world::ClientWorld};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Local automation policy, not a server permission or an ownership claim.
const REACH: f32 = 20.0;
const LIFETIME: Duration = Duration::from_secs(30);
const LIMIT: usize = 16;

#[derive(Default)]
pub(super) struct AutoLoot {
    candidates: VecDeque<Candidate>,
    pub(super) active: Option<(u64, u16)>,
}

struct Candidate {
    session_id: u64,
    corpse_id: u16,
    revision: u64,
    seen: Instant,
}

impl TradeState {
    /// Only newly received deaths naming this player as killer enter the queue.
    pub(crate) fn killed(&mut self, world: &ClientWorld, ids: &[u16], now: Instant) {
        let Some(session_id) = world.session_id() else {
            return;
        };
        if !world.loot_continuation().automatic() {
            return;
        }
        for &corpse_id in ids {
            let Some(spawn) = world.spawn(corpse_id) else {
                continue;
            };
            if self.automatic.candidates.len() == LIMIT {
                self.automatic.candidates.pop_front();
            }
            self.automatic.candidates.push_back(Candidate {
                session_id,
                corpse_id,
                revision: spawn.revision,
                seen: now,
            });
        }
    }

    pub(super) fn follow_automatic(&mut self, world: &ClientWorld, enabled: bool, now: Instant) {
        if !enabled || !world.in_world() || world.is_dead() {
            self.automatic.candidates.clear();
            if self.automatic.active.take().is_some() {
                self.loot_all = false;
            }
            return;
        }
        self.automatic.candidates.retain(|candidate| {
            candidate.session_id == world.session_id().unwrap_or_default()
                && now.saturating_duration_since(candidate.seen) < LIFETIME
                && world.spawn(candidate.corpse_id).is_some_and(|spawn| {
                    spawn.revision == candidate.revision && spawn.state.kind == SpawnKind::NpcCorpse
                })
        });
        if self.automatic.active.is_some_and(|(session, id)| {
            world.session_id() != Some(session)
                || world.loot().is_none_or(|loot| loot.corpse_id != id)
        }) {
            self.automatic.active = None;
        }
    }

    pub(super) fn open_automatic(
        &mut self,
        online: &mut OnlineState,
        outbox: &Outbox,
        stamp: Stamp,
        chat: &mut crate::chat::ChatState,
    ) {
        let world = online.world();
        if world.loot().is_some()
            || world.merchant().is_some()
            || world.exchange().is_some()
            || world.is_stunned()
            || world.is_dead()
            || crate::spellbook::action_pending(world)
            || super::holds_corpses_shut(world)
            || world.inventory().predicted()
            || world.inventory().stale()
            || !world.inventory().received()
            || !world.can(eq_client_core::Capability::Looting)
            || !world.loot_continuation().automatic()
        {
            return;
        }
        let Some(player) = world.player() else { return };
        let Some(index) = self.automatic.candidates.iter().position(|candidate| {
            candidate.session_id == stamp.session_id
                && world.spawn(candidate.corpse_id).is_some_and(|spawn| {
                    spawn.revision == candidate.revision
                        && spawn.state.kind == SpawnKind::NpcCorpse
                        && eq_client_core::entities::within(
                            player.position,
                            spawn.state.position,
                            REACH,
                        )
                })
        }) else {
            return;
        };
        if !super::loot_clicks::cursor_empty(world) {
            let corpse_id = self.automatic.candidates[index].corpse_id;
            self.wait_for_cursor((stamp.session_id, corpse_id), chat);
            return;
        }
        // One attempt per death. A local/server refusal never starts a retry loop.
        let candidate = self
            .automatic
            .candidates
            .remove(index)
            .expect("selected candidate");
        let corpse_id = candidate.corpse_id;
        if self.open_loot(online, outbox, stamp, corpse_id).is_err() {
            return;
        }
        self.loot_all = true;
        self.automatic.active = Some((stamp.session_id, corpse_id));
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chat::ChatState, online::testing};
    use eq_client_core::ClientCommand;
    use eq_client_core::WorldEvent;
    use eq_client_core::loot::LootCommand;
    use eq_client_core::stamp::Stamped;

    fn fixture() -> (
        OnlineState,
        TradeState,
        Outbox,
        std::sync::mpsc::Receiver<ClientCommand>,
        Stamp,
    ) {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 4, testing::player(7));
        testing::news(
            &mut online,
            [WorldEvent::Inventory(
                eq_client_core::inventory::InventoryUpdate::Snapshot(Vec::new()),
            )],
        );
        let mut npc = testing::pet(9, 0);
        npc.pet_owner = None;
        testing::spawns(&mut online, vec![npc]);
        testing::news(
            &mut online,
            [WorldEvent::Death(eq_client_core::Death {
                spawn_id: 9,
                killer_id: 7,
                corpse_id: 9,
                bind_zone_id: 0,
                corpse_name: None,
            })],
        );
        let mut state = TradeState::default();
        state.killed(online.world(), &[9], Instant::now());
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let outbox = Outbox::new(Some(tx));
        let stamp = outbox.peek(online.world()).unwrap();
        (online, state, outbox, rx, stamp)
    }

    #[test]
    fn opening_is_once_and_disabling_stops_automatic_items() {
        let (mut online, mut state, outbox, rx, stamp) = fixture();
        state.follow_automatic(online.world(), true, Instant::now());
        state.open_automatic(&mut online, &outbox, stamp, &mut ChatState::default());
        assert!(matches!(
            rx.try_recv().unwrap(),
            ClientCommand::Looting(Stamped {
                command: LootCommand::Open { corpse_id: 9, .. },
                ..
            })
        ));
        assert!(state.loot_all);
        assert!(online.world().loot().is_some());
        state.follow_automatic(online.world(), false, Instant::now());
        assert!(!state.loot_all);
        assert!(online.world().loot().is_some());
        state.open_automatic(&mut online, &outbox, stamp, &mut ChatState::default());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn an_item_on_the_cursor_is_said_once_and_the_corpse_opens_after_it() {
        use eq_client_core::inventory::{InventorySlot, InventoryUpdate};
        let (mut online, mut state, outbox, rx, stamp) = fixture();
        let mut chat = ChatState::default();
        let mut held = crate::preview::items().remove(0);
        held.slot = InventorySlot::CURSOR;
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![held]));
        for _ in 0..3 {
            state.open_automatic(&mut online, &outbox, stamp, &mut chat);
        }
        assert!(rx.try_recv().is_err());
        let said: Vec<_> = chat
            .history
            .lines(eq_client_core::chat::ChatTab::System)
            .iter()
            .map(|(_, line)| line.message.text.clone())
            .collect();
        assert_eq!(said, [super::super::CURSOR_FULL]);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(Vec::new()));
        state.open_automatic(&mut online, &outbox, stamp, &mut chat);
        assert!(matches!(
            rx.try_recv().unwrap(),
            ClientCommand::Looting(Stamped {
                command: LootCommand::Open { corpse_id: 9 },
                ..
            })
        ));
    }

    #[test]
    fn replaced_expired_far_and_old_admission_corpses_are_not_opened() {
        for case in 0..4 {
            let (mut online, mut state, outbox, rx, stamp) = fixture();
            match case {
                0 => {
                    let mut replacement = testing::pet(9, 0);
                    replacement.kind = SpawnKind::NpcCorpse;
                    testing::spawns(&mut online, vec![replacement]);
                }
                1 => {
                    state.automatic.candidates[0].seen =
                        Instant::now().checked_sub(LIFETIME).unwrap();
                }
                2 => {
                    let mut far = testing::player(7);
                    far.position.x = REACH + 1.0;
                    testing::news(
                        &mut online,
                        [WorldEvent::Position {
                            spawn_id: 7,
                            position: far.position,
                            velocity: [0.0; 3],
                            forward: 0.0,
                            turn: 0.0,
                        }],
                    );
                }
                _ => testing::admit(&mut online, 5, testing::player(7)),
            }
            state.follow_automatic(online.world(), true, Instant::now());
            state.open_automatic(&mut online, &outbox, stamp, &mut ChatState::default());
            assert!(rx.try_recv().is_err(), "case {case}");
        }
    }

    #[test]
    fn loot_casting_automatic_open_keeps_the_candidate_until_casting_finishes() {
        for enabled in [false, true] {
            let (mut online, mut state, outbox, rx, stamp) = fixture();
            testing::casting_options(&mut online, enabled);
            testing::spell(
                &mut online,
                eq_client_core::SpellUpdate::Began {
                    caster_id: 7,
                    spell_id: 42,
                    duration_ms: 10000,
                },
            );
            state.follow_automatic(online.world(), true, Instant::now());
            state.open_automatic(&mut online, &outbox, stamp, &mut ChatState::default());
            assert!(rx.try_recv().is_err());
            assert_eq!(state.automatic.candidates.len(), 1);
            assert!(state.automatic.active.is_none());
            testing::spell(
                &mut online,
                eq_client_core::SpellUpdate::Interrupted {
                    caster_id: 7,
                    message_id: 0,
                    caster_name: None,
                },
            );
            state.open_automatic(&mut online, &outbox, stamp, &mut ChatState::default());
            assert!(matches!(
                rx.try_recv().unwrap(),
                ClientCommand::Looting(Stamped {
                    command: LootCommand::Open { corpse_id: 9 },
                    ..
                })
            ));
            assert!(rx.try_recv().is_err());
            assert!(state.automatic.candidates.is_empty());
        }
    }
}
