//! What the player asked for that still waits for its answer: one record for
//! every feature, so what holds the next request back is one question with
//! one answer, for a window, a script or a rule here.
//!
//! A front end records a request as it leaves for the session
//! ([`ClientWorld::asked`]). The session's news moves it on or ends it, and
//! it ends with what it was made of: a corpse no longer open has no item on
//! its way. Nothing here says the server accepted anything.
use super::{ClientWorld, Goods, Purchase};
use crate::{
    WorldEvent, WorldUpdate,
    loot::{LootRequest, LootRequestStatus},
    merchant::{MerchantAnswer, MerchantUpdate},
    stamp::{Admitted, Stamp},
};
use eq_network_game::waits::{WaitState, WaitedRequest};
use std::time::{Duration, Instant};

/// How long an item the server granted may take to reach the inventory
/// before the next one is asked for all the same. Servers send it right
/// after the grant, so this only runs out for one that never comes.
const ITEM_ARRIVES_WITHIN: Duration = Duration::from_secs(2);

/// Something the player asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    /// To open a corpse.
    OpenCorpse {
        /// The corpse.
        corpse_id: u16,
    },
    /// An item on the corpse they have open.
    TakeLoot {
        /// The corpse.
        corpse_id: u16,
        /// The player, as the request named them.
        own_id: u16,
        /// The item's place on the corpse, from 0.
        place: u16,
        /// Whether the server is to put it away by itself.
        auto: bool,
    },
    /// To trade with a merchant. The server need not answer: one out of its
    /// reach says nothing.
    OpenShop {
        /// The merchant.
        merchant_id: u16,
    },
    /// A purchase from the open merchant, or a sale to them.
    Trade {
        /// The merchant.
        merchant_id: u16,
        /// What is bought or sold.
        goods: Goods,
        /// How many.
        quantity: u32,
    },
    /// Something bought with points.
    Purchase {
        /// What.
        purchase: Purchase,
        /// The revision of the last result there was as it was made, which
        /// answers an earlier one.
        after: Option<u64>,
    },
}

/// The kinds of request. Each has at most one waiting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Asked {
    /// [`Request::OpenCorpse`].
    Corpse,
    /// [`Request::TakeLoot`].
    Loot,
    /// [`Request::OpenShop`].
    Shop,
    /// [`Request::Trade`].
    Trade,
    /// [`Request::Purchase`].
    Purchase,
}

impl Request {
    /// Which kind it is.
    #[must_use]
    pub const fn kind(self) -> Asked {
        match self {
            Self::OpenCorpse { .. } => Asked::Corpse,
            Self::TakeLoot { .. } => Asked::Loot,
            Self::OpenShop { .. } => Asked::Shop,
            Self::Trade { .. } => Asked::Trade,
            Self::Purchase { .. } => Asked::Purchase,
        }
    }

    /// The loot request the session answers by. Nothing waits on any other,
    /// such as a corpse's close.
    const fn of_loot(request: LootRequest) -> Option<Self> {
        match request {
            LootRequest::Open { corpse_id } => Some(Self::OpenCorpse { corpse_id }),
            LootRequest::Item {
                corpse_id,
                own_id,
                place,
                auto,
            } => Some(Self::TakeLoot {
                corpse_id,
                own_id,
                place,
                auto,
            }),
            _ => None,
        }
    }
}

/// How far a waiting request has got.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    /// It left for the session, which can still refuse it here.
    Queued,
    /// The session sent it: only the server's word ends it now.
    Submitted,
    /// The server granted the item asked for, which is not in the inventory
    /// yet. `EQEmu` answers first and only then finds the item its place,
    /// on the cursor when the packs are full, and it closes the corpse on
    /// a player who asks for the next item with one there.
    Arriving,
    /// The session gave up waiting. What became of it is unknown, and an
    /// answer can still come.
    Unanswered,
}

/// What news from the session did to the merchant trade that waited.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeNews {
    /// It was answered, and nothing waits any more.
    Answered,
    /// The session waits no more. The trade holds nothing back, though the
    /// session refuses the same one for a while: nobody knows whether it
    /// happened, and an answer still counts.
    Unanswered,
    /// The server stayed silent, which is how it refuses: no more is said of
    /// the trade.
    GivenUp,
}

/// One request that waits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Waiting {
    /// What was asked.
    pub request: Request,
    /// The admission it was made in, and when.
    pub stamp: Stamp,
    /// How far it has got.
    pub stage: Stage,
}

/// What the inventory holds once the item asked for on a corpse is in it,
/// wherever the server puts it and on however many stacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Arrival {
    item_id: u32,
    units: u64,
    /// When the server takes the next item request, once this one was sent:
    /// it ends the loot for one sooner.
    next_from: Option<Instant>,
    /// When it is waited for no more, once granted.
    until: Option<Instant>,
}

/// Every request that waits, at most one of a kind.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Requests {
    waiting: Vec<Waiting>,
    /// The arrival that ends the [`Request::TakeLoot`] that waits, when the
    /// corpse listed the item it asks for.
    arrival: Option<Arrival>,
}

impl Requests {
    /// The request of this kind that waits.
    #[must_use]
    pub fn get(&self, kind: Asked) -> Option<&Waiting> {
        self.waiting
            .iter()
            .find(|waiting| waiting.request.kind() == kind)
    }

    /// Every request that waits, in the order asked.
    pub fn iter(&self) -> impl Iterator<Item = &Waiting> {
        self.waiting.iter()
    }

    /// Records a request that left; one of its kind that still waited gives
    /// way to it.
    fn ask(&mut self, request: Request, stamp: Stamp) {
        self.end(request.kind());
        self.waiting.push(Waiting {
            request,
            stamp,
            stage: Stage::Queued,
        });
    }

    /// The request of this kind is over.
    pub(super) fn end(&mut self, kind: Asked) {
        self.waiting
            .retain(|waiting| waiting.request.kind() != kind);
    }

    /// The item asked for from this place on the corpse is refused, or is
    /// all the server will say of it.
    pub(super) fn loot_answered(&mut self, place: u16) {
        self.waiting.retain(
            |waiting| !matches!(waiting.request, Request::TakeLoot { place: asked, .. } if asked == place),
        );
    }

    /// The server granted the item asked for from this place on the corpse.
    /// It is over once the item arrives, and now if nobody knows what to
    /// look for.
    pub(super) fn loot_granted(&mut self, place: u16, now: Instant) {
        let Some(arrival) = self.arrival.as_mut() else {
            self.loot_answered(place);
            return;
        };
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| {
            matches!(waiting.request, Request::TakeLoot { place: asked, .. } if asked == place)
        }) {
            waiting.stage = Stage::Arriving;
            arrival.until = Some(now + ITEM_ARRIVES_WITHIN);
        }
    }

    /// The arrival a granted item waits for.
    fn arriving(&self) -> Option<Arrival> {
        self.get(Asked::Loot)
            .filter(|waiting| waiting.stage == Stage::Arriving)
            .and(self.arrival)
    }

    fn waiting_mut(&mut self, kind: Asked) -> Option<&mut Waiting> {
        self.waiting
            .iter_mut()
            .find(|waiting| waiting.request.kind() == kind)
    }

    /// The queued request the session's local result is about: this exact
    /// one, made at this moment. None for an older one, a duplicate result
    /// or a request the session already sent.
    fn queued(
        &mut self,
        request: Request,
        session_id: u64,
        created: Option<Instant>,
    ) -> Option<&mut Waiting> {
        self.waiting.iter_mut().find(|waiting| {
            waiting.stage == Stage::Queued
                && waiting.request == request
                && waiting.stamp.session_id == session_id
                && Some(waiting.stamp.created) == created
        })
    }
}

/// How many units an item counts for: a stack each of its own.
fn units(item: &crate::inventory::InventoryItem) -> u64 {
    u64::from(item.stack_count.unwrap_or(1).max(1))
}

impl ClientWorld {
    /// What the player asked for that still waits for its answer.
    #[must_use]
    pub const fn requests(&self) -> &Requests {
        &self.requests
    }

    /// A request of the player's left for the session, made at `stamp`.
    /// Asking to open a corpse opens it here, unanswered.
    pub fn asked(&mut self, stamp: Stamp, request: Request) {
        if let Request::OpenCorpse { corpse_id } = request {
            self.open_loot(corpse_id);
        }
        if let Request::TakeLoot { place, .. } = request {
            self.requests.arrival =
                self.loot()
                    .and_then(|loot| loot.items.get(&place))
                    .map(|item| Arrival {
                        item_id: item.details.id,
                        units: self.units_held(item.details.id) + units(item),
                        next_from: None,
                        until: None,
                    });
        }
        self.requests.ask(request, stamp);
    }

    /// How many of an item the inventory holds, over all its stacks.
    fn units_held(&self, item_id: u32) -> u64 {
        self.inventory()
            .items()
            .values()
            .filter(|item| item.details.id == item_id)
            .map(units)
            .sum()
    }

    /// Ends the wait for a granted item that is in the inventory, or that has
    /// not come in time, once the server takes the next request.
    pub(super) fn settle_looted_item(&mut self, now: Instant) {
        if let Some(arrival) = self.requests.arriving()
            && arrival.next_from.is_none_or(|from| from <= now)
            && (arrival.until.is_some_and(|until| until <= now)
                || self.units_held(arrival.item_id) >= arrival.units)
        {
            self.requests.end(Asked::Loot);
        }
    }

    /// Whether a purchase or sale holds the next one back. One the session
    /// waits for no more does not.
    #[must_use]
    pub fn trade_pending(&self) -> bool {
        self.requests
            .get(Asked::Trade)
            .is_some_and(|waiting| waiting.stage != Stage::Unanswered)
    }

    /// The merchant asked to trade who has not answered yet. A merchant out
    /// of the server's reach never does, so this holds until some shop opens
    /// or the admission ends.
    #[must_use]
    pub fn opening_shop(&self) -> Option<u16> {
        match self.requests.get(Asked::Shop)?.request {
            Request::OpenShop { merchant_id } => Some(merchant_id),
            _ => None,
        }
    }

    /// Whether something of the player's is under way that the server settles
    /// before another starts: a corpse, a shop, a purchase or a sale, a trade
    /// with someone, a container, training or a moving item.
    ///
    /// A shop only asked for is not among them. A merchant out of reach never
    /// answers ([`Self::opening_shop`]). Nor is a purchase with points, which
    /// holds back only the next one.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.loot().is_some()
            || self.merchant().is_some()
            || self.trade_pending()
            || self.exchange().is_some()
            || self.container().is_some()
            || self.pending_container_open().is_some()
            || self.combining().is_some()
            || self.training().is_some()
            || self.inventory_moves_pending()
    }

    /// Lets go of the requests whose subject is gone.
    pub(super) fn void_requests(&mut self) {
        let corpse = self.zone.trade.loot.as_ref().map(|loot| loot.corpse_id);
        let shop = self.merchant().map(|open| open.merchant_id);
        let (session, in_world, ended) = (self.session_id, self.in_world(), self.ended);
        self.requests.waiting.retain(|waiting| {
            let admitted = session == Some(waiting.stamp.session_id);
            match waiting.request {
                Request::OpenCorpse { corpse_id } | Request::TakeLoot { corpse_id, .. } => {
                    corpse == Some(corpse_id)
                }
                Request::OpenShop { merchant_id } => {
                    admitted && !ended && shop != Some(merchant_id)
                }
                Request::Trade { merchant_id, .. } => {
                    admitted && in_world && shop == Some(merchant_id)
                }
                Request::Purchase { .. } => admitted,
            }
        });
    }

    /// Follows this news for the shop asked for and the trade that waits.
    ///
    /// A stock refresh or an answer that is not this trade's never releases
    /// it, and an uncertain outcome never asks again.
    pub(super) fn follow_trade(&mut self, update: &WorldUpdate) -> Option<TradeNews> {
        // Whichever shop the server opens or refuses settles the asking.
        if let WorldUpdate::Game(WorldEvent::Merchant(MerchantUpdate::Opened { .. })) = update {
            self.requests.end(Asked::Shop);
        }
        let waiting = self.requests.waiting_mut(Asked::Trade)?;
        let Request::Trade {
            merchant_id,
            goods,
            quantity: asked,
        } = waiting.request
        else {
            return None;
        };
        let answered = match update {
            WorldUpdate::Game(WorldEvent::RequestWait(Admitted { session_id, event })) => {
                // An earlier trade's silence says nothing of one made since.
                let over = *session_id == waiting.stamp.session_id
                    && event.request == WaitedRequest::MerchantTrade
                    && event.state == WaitState::Settled
                    && waiting.stage == Stage::Unanswered;
                return over.then(|| {
                    self.requests.end(Asked::Trade);
                    TradeNews::GivenUp
                });
            }
            WorldUpdate::Game(WorldEvent::MerchantAnswer(Admitted { session_id, event }))
                if *session_id == waiting.stamp.session_id =>
            {
                match event {
                    MerchantAnswer::Refused { .. } => true,
                    MerchantAnswer::SaleHeldForSkillReply { merchant_id: held } => {
                        *held == merchant_id && matches!(goods, Goods::Carried(_))
                    }
                    MerchantAnswer::Unanswered { .. } => {
                        waiting.stage = Stage::Unanswered;
                        return Some(TradeNews::Unanswered);
                    }
                }
            }
            WorldUpdate::Game(WorldEvent::Merchant(update)) => match update {
                MerchantUpdate::Closed => true,
                // An echo of nothing refuses some trade without saying which.
                // The session knows, and answers when it is this one.
                MerchantUpdate::Bought { slot, quantity, .. } => {
                    goods == Goods::Ware(*slot) && (1..=asked).contains(quantity)
                }
                MerchantUpdate::Sold { slot, quantity, .. } => {
                    goods == Goods::Carried(*slot) && (1..=asked).contains(quantity)
                }
                _ => false,
            },
            _ => false,
        };
        answered.then(|| {
            self.requests.end(Asked::Trade);
            TradeNews::Answered
        })
    }

    /// The session's local result for a loot request: sent, or refused with
    /// nothing sent. Gives why the refused one was refused, once; a refused
    /// opening closes the corpse it opened.
    pub(super) fn loot_disposed(
        &mut self,
        request: LootRequest,
        (session_id, created): (u64, Option<Instant>),
        status: &LootRequestStatus,
        now: Instant,
    ) -> Option<String> {
        let Some(request) = Request::of_loot(request) else {
            // Nothing waits on a close, which has no creation time: its
            // refusal is only said. It cannot close, reopen or release a
            // corpse or a request.
            return match status {
                LootRequestStatus::Refused(reason) if created.is_none() => Some(reason.clone()),
                _ => None,
            };
        };
        let pace = self.rules().and_then(|rules| rules.loot_item_pace.value);
        let waiting = self.requests.queued(request, session_id, created)?;
        match status {
            LootRequestStatus::Sent => {
                waiting.stage = Stage::Submitted;
                if let (Request::TakeLoot { .. }, Some(arrival)) =
                    (request, self.requests.arrival.as_mut())
                {
                    arrival.next_from = pace.map(|pace| now + pace);
                }
                None
            }
            LootRequestStatus::Refused(reason) => {
                self.requests.end(request.kind());
                if matches!(request, Request::OpenCorpse { .. }) {
                    self.close_loot();
                }
                Some(reason.clone())
            }
            _ => None,
        }
    }
}
