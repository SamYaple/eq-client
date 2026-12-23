//! Item moves for the tests of what waits for them.
use crate::online::{OnlineState, testing};
use crate::outbox::Outbox;
use eq_client_core::{
    ClientCommand, WorldEvent,
    inventory::{
        InventoryActor, InventoryAnswer, InventoryCommand, InventoryMove, InventorySlot,
        MoveQuantity,
    },
    stamp::{Admitted, Stamp, Stamped},
};
use std::sync::mpsc::Receiver;

const ACTOR: InventoryActor = InventoryActor {
    bank_access: false,
    class: Some(1),
    deity: None,
    dual_wield: None,
    race: 1,
    level: 60,
    trade_slots: 0,
    trade_no_drop: false,
    world_container: false,
};

/// Sends a move, `count` of a stack or the whole of it, whose result is
/// still to come.
pub(crate) fn send(
    online: &mut OnlineState,
    (outbox, sent): (&Outbox, &Receiver<ClientCommand>),
    (from, to): (InventorySlot, InventorySlot),
    count: Option<u32>,
) -> Stamped<InventoryMove> {
    let request = Stamp::now(online.world().session_id().unwrap()).on(InventoryMove {
        revision: online.world().inventory().revision(),
        sequence: None,
        from,
        to,
        quantity: count
            .and_then(std::num::NonZeroU32::new)
            .map_or(MoveQuantity::Whole, MoveQuantity::Count),
    });
    online.queue_inventory_move(request, ACTOR, outbox).unwrap();
    assert!(online.world().inventory_moves_pending());
    let ClientCommand::Inventory(Stamped {
        stamp,
        command: InventoryCommand::Move(request),
    }) = sent.try_recv().unwrap()
    else {
        panic!("a move expected");
    };
    stamp.on(request)
}

/// The session's result of a move: done as asked, or refused.
pub(crate) fn answer(
    online: &mut OnlineState,
    request: &Stamped<InventoryMove>,
    refusal: Option<&str>,
) {
    let update = refusal.is_none().then(|| {
        online
            .world()
            .worker_inventory()
            .plan_move(&request.command, ACTOR)
            .unwrap()
    });
    testing::news(
        online,
        [WorldEvent::InventoryAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: InventoryAnswer::Action {
                revision: request.command.revision,
                sequence: request.command.sequence,
                update,
                error: refusal.map(str::to_owned),
            },
        })],
    );
}
