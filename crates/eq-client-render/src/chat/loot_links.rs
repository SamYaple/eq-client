//! The Titanium corpse window's `BroadcastButton` edits the active chat draft.
use super::{ChatState, OnlineState, active_link_admission};
use crate::keys::Holder;
use crate::{clicks::Clicks, keys::Typing};
use bevy::prelude::*;

#[derive(Component)]
pub(crate) struct LinkAll;

pub(crate) fn click(
    clicks: Clicks<LinkAll>,
    online: Res<OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    mut chat: ResMut<ChatState>,
    mut typing: ResMut<Typing>,
) {
    if !clicks.any() {
        return;
    }
    // With no loot to link, nothing is said.
    let written = chat.write_line(&mut typing, outbox.scripted(), |chat| {
        append(chat, &online).then_some(()).ok_or(None)
    });
    match written {
        Ok(()) => typing.set(Holder::Quantity, false),
        Err(Some(reason)) => chat.refuse(reason),
        Err(None) => (),
    }
}

fn append(chat: &mut ChatState, online: &OnlineState) -> bool {
    let world = online.world();
    let generation = world.generation();
    if !crate::generations::dialect(generation).loot_item_links {
        return false;
    }
    if active_link_admission(world).is_err() {
        return false;
    }
    let Some(loot) = world.loot().filter(|loot| loot.granted) else {
        return false;
    };
    chat.sync_draft_owner();
    chat.admit_links(online);
    // The native window visits its first 31 places, inserting a separator by
    // slot index. An empty first place therefore still leaves a leading comma.
    for (place, item) in loot.items.range(..31) {
        let Ok(link) = item.titanium_link() else {
            continue;
        };
        let mut staged = chat.draft.clone();
        if *place != 0 {
            staged.insert_text(", ");
        }
        if staged.insert_link(&link, generation).is_err() {
            break;
        }
        chat.draft = staged;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{
        Coins, WorldEvent,
        loot::{LootResponse, LootUpdate},
    };

    #[test]
    fn link_all_inserts_only_available_received_links_in_native_slot_order_and_keeps_custody() {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 5, testing::player(7));
        let mut chat = ChatState::default();
        online.open_loot(9);
        assert!(!append(&mut chat, &online));
        testing::news(
            &mut online,
            [WorldEvent::Loot(LootUpdate::Opened {
                response: LootResponse::Normal,
                coins: Coins::default(),
            })],
        );
        let template = crate::preview::items().remove(0);
        for (place, name, hash) in [
            (30, "Last", Some(3)),
            (1, "First", Some(1)),
            (4, "Incomplete", None),
            (31, "Outside", Some(4)),
        ] {
            let mut item = template.clone();
            item.details.name = name.into();
            item.rules.titanium_link_hash = hash;
            testing::news(
                &mut online,
                [WorldEvent::Loot(LootUpdate::Item {
                    place,
                    item: Box::new(item),
                })],
            );
        }
        let before = online.world().loot().cloned();
        chat.draft.insert_text("Selling");
        assert!(append(&mut chat, &online));
        assert_eq!(chat.draft.text(), "Selling, First, Last");
        assert_eq!(chat.draft.encoded().matches('\u{12}').count(), 4);
        assert_eq!(online.world().loot(), before.as_ref());
        testing::news(&mut online, [WorldEvent::Loot(LootUpdate::Closed)]);
        assert!(!append(&mut chat, &online));
        assert_eq!(chat.draft.text(), "Selling, First, Last");
    }
}
