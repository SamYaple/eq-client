//! A log of the player's own HP, mana and endurance, for telling a server that
//! sends a number up and down from a client that does it: one line for each
//! message that carries them, and one whenever a shown number changes for
//! another reason. Off unless `RUST_LOG` turns `eq_pools` on.
use super::{ClientWorld, WorldUpdate, vitals::ReportedHp};
use eq_network_game::world::WorldEvent;

/// The three as they are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    /// Current and maximum, with what equipped items add.
    hit_points: Option<(u32, u32)>,
    mana: Option<u32>,
    endurance: Option<u32>,
}

/// What a message says of them, as received.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Received {
    HitPoints(ReportedHp),
    Mana(u32),
    ManaAndEndurance(u32, u32),
}

/// Why a line may be due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cause {
    /// A message with the numbers themselves.
    Message(Received),
    /// Another message, by its name.
    Other(&'static str),
    /// Something the client did itself.
    Own(&'static str),
}

impl Cause {
    /// A message is always worth a line, anything else only for what it
    /// changed.
    fn due(self, before: Shown, after: Shown) -> bool {
        matches!(self, Self::Message(_)) || before != after
    }
}

impl ClientWorld {
    pub(super) fn shown_pools(&self) -> Shown {
        Shown {
            hit_points: self.hit_points(),
            mana: self.vitals.mana,
            endurance: self.vitals.endurance,
        }
    }

    /// Why an update may be worth a line. Another spawn's HP is not a message
    /// about the player's.
    fn pool_cause(&self, update: &WorldUpdate) -> Cause {
        let WorldUpdate::Game(event) = update else {
            return Cause::Other("Connection");
        };
        Cause::Message(match event {
            WorldEvent::HitPoints {
                spawn_id,
                current,
                maximum,
                items,
            } if self.is_player(*spawn_id) => Received::HitPoints(ReportedHp {
                current: *current,
                maximum: *maximum,
                items: *items,
            }),
            WorldEvent::Mana(mana) => Received::Mana(*mana),
            WorldEvent::Resources { mana, endurance } => {
                Received::ManaAndEndurance(*mana, *endurance)
            }
            _ => return Cause::Other(crate::gaps::variant_name(event).unwrap_or("Event")),
        })
    }

    pub(super) fn log_update(&self, before: Shown, update: &WorldUpdate) {
        if tracing::enabled!(target: "eq_pools", tracing::Level::DEBUG) {
            self.log_pools(before, self.pool_cause(update));
        }
    }

    pub(super) fn log_pools(&self, before: Shown, cause: Cause) {
        let after = self.shown_pools();
        if !cause.due(before, after) {
            return;
        }
        let item_hit_points = self.vitals.item_hp;
        let posture = self.zone.player_posture;
        match cause {
            Cause::Message(received) => tracing::debug!(
                target: "eq_pools",
                ?received,
                ?before,
                ?after,
                ?item_hit_points,
                ?posture,
                "Own pools message"
            ),
            Cause::Other(reason) | Cause::Own(reason) => tracing::debug!(
                target: "eq_pools",
                reason,
                ?before,
                ?after,
                ?item_hit_points,
                ?posture,
                "Own pools changed"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemHitPoints;

    fn shown(current: u32) -> Shown {
        Shown {
            hit_points: Some((current, 100)),
            ..Shown::default()
        }
    }

    #[test]
    fn a_message_is_always_worth_a_line_and_anything_else_only_for_a_change() {
        let report = Cause::Message(Received::HitPoints(ReportedHp {
            current: 80,
            maximum: 100,
            items: ItemHitPoints::LeftOut,
        }));
        for (cause, same, changed) in [
            (report, true, true),
            (Cause::Other("Inventory"), false, true),
            (Cause::Own("Jump"), false, true),
        ] {
            assert_eq!(cause.due(shown(80), shown(80)), same, "{cause:?}");
            assert_eq!(cause.due(shown(80), shown(75)), changed, "{cause:?}");
        }
    }
}
