//! The rank or item the player buys with points, until the server's news says
//! what came of it.
use super::{Asked, ClientWorld, Request};
use crate::purchases::{Action, Update};
use std::time::{Duration, Instant};

/// How long a purchase waits before the player may buy again. The servers
/// answer no alternate advancement training directly, and the session says
/// nothing of its silence, so the wait is this client's own.
const PURCHASE_WAIT: Duration = Duration::from_secs(5);

/// Something bought with points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purchase {
    /// A rank of an alternate advancement ability.
    Advancement {
        /// The rank.
        rank: u32,
        /// What it costs, in ability points.
        cost: u32,
    },
    /// A leadership rank or an adventure merchant's item.
    Points(Action),
}

/// What came of a purchase.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PurchaseEnd {
    /// The server's list of trained ranks has the rank.
    Trained,
    /// The leadership rank and the points left for more arrived.
    Led,
    /// The item and the matching balance of points arrived.
    Delivered,
    /// It was refused, for this reason.
    Refused(String),
    /// Nothing says whether it happened.
    Unknown,
}

impl ClientWorld {
    /// The purchase that waits for its result: the next one waits for it.
    #[must_use]
    pub fn buying(&self) -> Option<Purchase> {
        match self.requests.get(Asked::Purchase)?.request {
            Request::Purchase { purchase, .. } => Some(purchase),
            _ => None,
        }
    }

    /// What came of the purchase that waits, once: the player may buy again.
    /// None while none waits or it still does.
    pub fn take_purchase_end(&mut self, now: Instant) -> Option<(Purchase, PurchaseEnd)> {
        let waiting = self.requests.get(Asked::Purchase)?;
        let Request::Purchase { purchase, after } = waiting.request else {
            return None;
        };
        let answer = match purchase {
            Purchase::Advancement { rank, .. } => self
                .alternate_advancement()
                .selections()
                .filter(|trained| trained.iter().any(|entry| entry.id == rank))
                .map(|_| PurchaseEnd::Trained),
            Purchase::Points(action) => self
                .point_purchases()
                .outcome
                .as_ref()
                .filter(|(revision, _)| Some(*revision) != after)
                .and_then(|(_, result)| points_end(action, result)),
        };
        let silent = now.saturating_duration_since(waiting.stamp.created) >= PURCHASE_WAIT;
        let end = answer.or_else(|| silent.then_some(PurchaseEnd::Unknown))?;
        self.requests.end(Asked::Purchase);
        Some((purchase, end))
    }
}

/// What this result says of the purchase, if it is about it.
fn points_end(action: Action, result: &Update) -> Option<PurchaseEnd> {
    match (action, result) {
        (
            Action::TrainLeadership { ability, rank, .. },
            Update::LeadershipRank {
                ability: received,
                rank: new_rank,
                ..
            },
        ) if ability == *received && rank.checked_add(1) == Some(*new_rank) => {
            Some(PurchaseEnd::Led)
        }
        (Action::BuyAdventure { item, .. }, Update::AdventureReceived(received))
            if item == *received =>
        {
            Some(PurchaseEnd::Delivered)
        }
        (want, Update::Refused(received, reason)) if want == *received => {
            Some(PurchaseEnd::Refused(reason.clone()))
        }
        (want, Update::NoAnswer(received)) if want == *received => Some(PurchaseEnd::Unknown),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
