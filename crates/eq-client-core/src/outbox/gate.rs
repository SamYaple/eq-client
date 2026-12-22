//! Whether the session can take a command now: one rule for every way a
//! command leaves, whoever makes it.
use super::Refusal;
use crate::buffs::BuffCommand;
use crate::chat::ChatCommand;
use crate::exchange::TradeCommand;
use crate::food::FoodCommand;
use crate::inventory::{InventoryCommand, InventorySlot};
use crate::items::ItemCommand;
use crate::loot::LootCommand;
use crate::merchant::MerchantCommand;
use crate::money::{CoinCommand, CoinPlace};
use crate::movement::MotionCommand;
use crate::poisons::PoisonCommand;
use crate::settings::SettingCommand;
use crate::stamp::{Stamp, Stamped};
use crate::tradeskills::ContainerCommand;
use crate::world::ClientWorld;
use crate::{CastCommand, ClientCommand, SpellbookCommand, StepCommand};

/// What the front end has ready for a command, which the world doesn't know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ready {
    /// The zone's spell data is complete, so a cast can be followed.
    pub spell_data: bool,
    /// A drop from the cursor is reserved and not settled yet.
    pub cursor_drop_pending: bool,
}

/// Refuses a command the session cannot take now, with the first reason that
/// holds.
///
/// # Errors
/// The reason the command can't go.
pub fn check(world: &ClientWorld, command: &ClientCommand, ready: Ready) -> Result<(), Refusal> {
    if let ClientCommand::Chat(Stamped {
        stamp: Stamp { session_id, .. },
        command: ChatCommand::InAdmission { .. },
    }) = command
        && Some(*session_id) != world.session_id()
    {
        return Err(Refusal::Away);
    }
    // The world server's commands need no zone; every other one needs a
    // player in the world and what the admission offers.
    if let Some(capability) = command.capability() {
        if world.session_id().is_none() {
            return Err(Refusal::NotAdmitted);
        }
        let preference = matches!(
            command,
            ClientCommand::Motion(Stamped {
                command: MotionCommand::Options { .. },
                ..
            }) | ClientCommand::Spellbook(Stamped {
                command: SpellbookCommand::SetOptions { .. },
                ..
            }) | ClientCommand::Casting(Stamped {
                command: CastCommand::SetOptions { .. },
                ..
            }) | ClientCommand::Setting(Stamped {
                command: SettingCommand::ListPolls { .. },
                ..
            })
        );
        if preference && command.session_id() != world.session_id() {
            return Err(Refusal::Away);
        }
        if world.is_dead() && !preference {
            return Err(Refusal::Dead);
        }
        if world.is_unconscious()
            && matches!(
                command,
                ClientCommand::Step(Stamped {
                    command: StepCommand::Move(_)
                        | StepCommand::Ground { .. }
                        | StepCommand::Turn { .. },
                    ..
                }) | ClientCommand::Posture(_)
            )
        {
            return Err(Refusal::Unconscious);
        }
        if !(world.in_world() || preference && world.connected()) {
            return Err(Refusal::Away);
        }
        if !world.can(capability) {
            return Err(Refusal::Unavailable(capability));
        }
        if matches!(
            command,
            ClientCommand::Casting(Stamped {
                command: CastCommand::Spell { .. },
                ..
            }) | ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Use(_),
                ..
            }) | ClientCommand::Buff(Stamped {
                command: BuffCommand::Cancel(_),
                ..
            })
        ) && !ready.spell_data
        {
            return Err(Refusal::SpellData);
        }
    }
    if ready.cursor_drop_pending && consumes_cursor(command) {
        return Err(Refusal::CursorDropPending);
    }
    Ok(())
}

/// Whether a command takes, moves or uses what the cursor holds, or puts
/// something there.
fn consumes_cursor(command: &ClientCommand) -> bool {
    match command {
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Move(request),
            ..
        }) => {
            request.from == InventorySlot::CURSOR
                || request.to == InventorySlot::CURSOR
                || request.from.is_in_cursor_bag()
                || request.to.is_in_cursor_bag()
        }
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Drop(_) | InventoryCommand::Destroy(_),
            ..
        })
        | ClientCommand::Trade(Stamped {
            command: TradeCommand::Offer { .. },
            ..
        })
        | ClientCommand::Coins(Stamped {
            command: CoinCommand::Destroy { .. },
            ..
        })
        | ClientCommand::Spellbook(Stamped {
            command: SpellbookCommand::Scribe { .. },
            ..
        })
        | ClientCommand::Item(Stamped {
            command: ItemCommand::PickUp { .. },
            ..
        })
        | ClientCommand::Looting(Stamped {
            command: LootCommand::Take { .. },
            ..
        })
        | ClientCommand::Container(Stamped {
            command: ContainerCommand::Combine { .. },
            ..
        }) => true,
        ClientCommand::Coins(Stamped {
            command: CoinCommand::Move { transfer, .. },
            ..
        }) => transfer.from == CoinPlace::Cursor || transfer.to == CoinPlace::Cursor,
        ClientCommand::Inventory(Stamped {
            command: InventoryCommand::Use(request),
            ..
        }) => request.slot == InventorySlot::CURSOR,
        ClientCommand::Food(Stamped {
            command: FoodCommand::Consume { slot, .. },
            ..
        })
        | ClientCommand::Poison(Stamped {
            command: PoisonCommand::Apply { slot, .. },
            ..
        }) => *slot == InventorySlot::CURSOR || slot.is_in_cursor_bag(),
        ClientCommand::Merchant(Stamped {
            command: MerchantCommand::Sell { slot, .. },
            ..
        }) => {
            let slot = InventorySlot(*slot);
            slot == InventorySlot::CURSOR || slot.is_in_cursor_bag()
        }
        _ => false,
    }
}
