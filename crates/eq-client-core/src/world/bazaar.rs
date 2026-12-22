//! Read-only search intentions and received facts for one admission.
use super::{Changes, ClientWorld, Ignored};
use crate::{Capability, ClientCommand, SpawnKind, bazaar, stamp::Stamp};
use bazaar::{BazaarAnswer, BazaarCommand, BazaarCriteria, BazaarEvent, BazaarListing};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const QUERY_FLOOR: Duration = Duration::from_secs(3);
const OTHER_FLOOR: Duration = Duration::from_secs(2);
const WAIT: Duration = Duration::from_secs(10);

/// The only requests this presentation submits; no browse or transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BazaarRequest {
    /// Search for items with explicitly selected criteria.
    Search,
    /// Request the server's trader and item counts.
    Welcome,
}

/// Local request progress, separate from transport or transaction authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BazaarStatus {
    /// No request has been submitted in this admission.
    #[default]
    Idle,
    /// Queued locally; neither delivery nor server acceptance is established.
    Waiting,
    /// A matching kind of received end/count event arrived while waiting.
    Received,
    /// No end arrived during the existing session safety wait. This is not success.
    Expired,
    /// The session explicitly refused the local request.
    Refused,
}

/// Bounded received rows and locally submitted progress. Not serialized or
/// debug-printed: item/seller names belong on screen, not in diagnostics.
#[derive(Default)]
pub struct BazaarSearch {
    status: BazaarStatus,
    request: Option<BazaarRequest>,
    submitted: Option<Instant>,
    rows: Vec<BazaarListing>,
    seller_incarnations: Vec<Option<u64>>,
    counts: Option<(u32, u32)>,
    traders: BTreeMap<u16, u64>,
    refusal: Option<String>,
    limited: bool,
    revision: u64,
}

impl BazaarSearch {
    /// The currently observed local progress; receipt is not an acknowledgement.
    #[must_use]
    pub const fn status(&self) -> BazaarStatus {
        self.status
    }

    /// Which explicit request the status describes.
    #[must_use]
    pub const fn request(&self) -> Option<BazaarRequest> {
        self.request
    }

    /// Received item rows, in server order. Never use them as purchase authority.
    #[must_use]
    pub fn rows(&self) -> &[BazaarListing] {
        &self.rows
    }

    /// Received Welcome counts, not an invented local greeting or trader identity.
    #[must_use]
    pub const fn counts(&self) -> Option<(u32, u32)> {
        self.counts
    }

    /// The explicit local refusal, if one was received for the active admission.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// Whether the defensive received-row bound omitted any rows.
    #[must_use]
    pub const fn limited(&self) -> bool {
        self.limited
    }

    /// Changes whenever displayed facts or progress change.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Why the pace of requests holds this one back, or none.
    fn paced(&self, request: BazaarRequest, now: Instant) -> Option<&'static str> {
        let elapsed = self.submitted.map(|at| now.saturating_duration_since(at));
        if self.status == BazaarStatus::Waiting && elapsed.is_none_or(|d| d < WAIT) {
            return Some("Wait for the last search to finish.");
        }
        let floor = if request == BazaarRequest::Search {
            QUERY_FLOOR
        } else {
            OTHER_FLOOR
        };
        elapsed
            .is_some_and(|d| d < floor)
            .then_some("Wait a moment before searching again.")
    }

    fn start(&mut self, request: BazaarRequest, now: Instant) {
        self.status = BazaarStatus::Waiting;
        self.request = Some(request);
        self.submitted = Some(now);
        self.rows.clear();
        self.seller_incarnations.clear();
        self.counts = None;
        self.refusal = None;
        self.limited = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn tick(&mut self, now: Instant) {
        if self.status == BazaarStatus::Waiting
            && self
                .submitted
                .is_some_and(|at| now.saturating_duration_since(at) >= WAIT)
        {
            self.status = BazaarStatus::Expired;
            self.rows.clear();
            self.seller_incarnations.clear();
            self.counts = None;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn clear(&mut self) {
        let revision = self.revision.wrapping_add(1);
        *self = Self::default();
        self.revision = revision;
    }

    fn receive(&mut self, event: &BazaarEvent, now: Instant, identities: &[Option<u64>]) -> bool {
        self.tick(now);
        if self.status != BazaarStatus::Waiting {
            return false;
        }
        match (event, self.request) {
            (BazaarEvent::Results(rows), Some(BazaarRequest::Search)) => {
                let room = bazaar::MOST_ROWS.saturating_sub(self.rows.len());
                self.limited |= rows.len() > room;
                self.rows.extend(rows.iter().take(room).cloned());
                self.seller_incarnations
                    .extend(identities.iter().take(room).copied());
            }
            (BazaarEvent::SearchDone, Some(BazaarRequest::Search)) => {
                self.status = BazaarStatus::Received;
            }
            (BazaarEvent::Welcome { traders, items }, Some(BazaarRequest::Welcome)) => {
                self.counts = Some((*traders, *items));
                self.status = BazaarStatus::Received;
            }
            _ => return false,
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

impl ClientWorld {
    /// Whether this generation has the read-only search presentation. Session
    /// capability, admission and request readiness remain separate checks.
    #[must_use]
    pub const fn bazaar_ui_supported(&self) -> bool {
        crate::generations::dialect(self.generation).bazaar_search_window
    }

    /// Current-admission read-only Bazaar facts and local progress.
    #[must_use]
    pub const fn bazaar(&self) -> &BazaarSearch {
        &self.bazaar
    }

    /// The received row's seller name only while the exact known player
    /// incarnation seen with it still exists. A reused ID cannot rename a row.
    #[must_use]
    pub fn bazaar_seller_name(&self, row: usize) -> Option<&str> {
        let incarnation = self
            .bazaar
            .seller_incarnations
            .get(row)
            .copied()
            .flatten()?;
        let id = self.bazaar.rows.get(row)?.trader?;
        let spawn = self.spawn(id).filter(|spawn| {
            spawn.incarnation == incarnation && spawn.state.kind == SpawnKind::Player
        })?;
        Some(&spawn.state.name)
    }

    /// Current received trader signs whose exact player incarnation still exists.
    /// Unknown signs and reused spawn IDs never establish a trader identity.
    #[must_use]
    pub fn bazaar_traders(&self) -> Vec<u16> {
        self.bazaar
            .traders
            .iter()
            .filter_map(|(id, incarnation)| {
                self.spawn(*id)
                    .filter(|spawn| {
                        spawn.state.kind == SpawnKind::Player && spawn.incarnation == *incarnation
                    })
                    .map(|_| *id)
            })
            .collect()
    }

    /// Why this zone visit takes no Bazaar request, whatever its pace, in
    /// words for the player; none where it does. An empty Bazaar takes one:
    /// the server answers a search that finds nothing.
    #[must_use]
    pub fn bazaar_unavailable(&self) -> Option<&'static str> {
        if !self.in_world() {
            Some("You are not in a zone.")
        } else if !self.bazaar_ui_supported() || !self.can(Capability::BazaarSearching) {
            Some("Bazaar search is not offered on this server.")
        } else if self.zone_number() != Some(bazaar::ZONE_ID) {
            Some("You can search only in the Bazaar.")
        } else {
            None
        }
    }

    /// Why a request can't go now, or none when it can. The one gate for
    /// painting, input and submission. The session still enforces its own
    /// zone, one-flight and pacing rules.
    #[must_use]
    pub fn bazaar_blocked(&self, request: BazaarRequest, now: Instant) -> Option<&'static str> {
        self.bazaar_unavailable()
            .or_else(|| self.bazaar.paced(request, now))
    }

    /// Why a search for these criteria can't go now, or none when it can.
    #[must_use]
    pub fn bazaar_search_blocked(&self, criteria: &BazaarCriteria, now: Instant) -> Option<String> {
        self.bazaar_blocked(BazaarRequest::Search, now)
            .map(str::to_owned)
            .or_else(|| {
                self.check_bazaar_criteria(criteria)
                    .err()
                    .map(|error| error.to_string())
            })
    }

    /// Submit an explicit read-only action through the normal queue. Local
    /// queue acceptance starts progress; it does not claim delivery or success.
    ///
    /// # Errors
    /// Refuses unavailable/stale/early actions, invalid criteria or queue failure.
    pub fn submit_bazaar(
        &mut self,
        stamp: Stamp,
        command: BazaarCommand,
        send: impl FnOnce(&Self, ClientCommand) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let kind = match &command {
            BazaarCommand::Search { criteria } => {
                self.check_bazaar_criteria(criteria)?;
                BazaarRequest::Search
            }
            BazaarCommand::Welcome => BazaarRequest::Welcome,
            BazaarCommand::Browse { .. } | BazaarCommand::EndBrowse => {
                anyhow::bail!("This window supports read-only searches only")
            }
        };
        anyhow::ensure!(
            self.session_id() == Some(stamp.session_id),
            "The zone visit changed"
        );
        if let Some(why) = self.bazaar_blocked(kind, stamp.created) {
            anyhow::bail!(why);
        }
        send(self, ClientCommand::Bazaar(stamp.on(command)))?;
        self.bazaar.start(kind, stamp.created);
        Ok(())
    }

    fn check_bazaar_criteria(&self, criteria: &BazaarCriteria) -> anyhow::Result<()> {
        bazaar::search(criteria)?;
        anyhow::ensure!(
            criteria.name.len() > 1
                || criteria.trader.is_some()
                || criteria.class.is_some()
                || criteria.race.is_some()
                || criteria.stat.is_some()
                || criteria.slot.is_some()
                || criteria.item_type.is_some(),
            "Type two or more letters of an item's name, or choose a filter."
        );
        if let Some(trader) = criteria.trader {
            anyhow::ensure!(
                self.bazaar_traders().contains(&trader),
                "The selected trader is no longer present"
            );
        }
        Ok(())
    }

    pub(super) fn bazaar_event(&mut self, event: &BazaarEvent, now: Instant, news: &mut Changes) {
        if !self.in_world() || !self.bazaar_ui_supported() || !self.can(Capability::BazaarSearching)
        {
            news.ignore(self.out_of_phase().unwrap_or(Ignored::Unsupported));
            return;
        }
        let identities = match event {
            BazaarEvent::Results(rows) => rows
                .iter()
                .take(bazaar::MOST_ROWS)
                .map(|row| {
                    row.trader
                        .and_then(|id| self.spawn(id))
                        .filter(|spawn| spawn.state.kind == SpawnKind::Player)
                        .map(|spawn| spawn.incarnation)
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        match event {
            BazaarEvent::TraderSign { spawn, on } => {
                if !on {
                    self.bazaar.traders.remove(spawn);
                } else if let Some(incarnation) = self
                    .spawn(*spawn)
                    .filter(|known| known.state.kind == SpawnKind::Player)
                    .map(|s| s.incarnation)
                {
                    self.bazaar.traders.insert(*spawn, incarnation);
                }
                self.bazaar.revision = self.bazaar.revision.wrapping_add(1);
            }
            _ if self.bazaar.receive(event, now, &identities) => {}
            _ => news.ignore(Ignored::Unexpected),
        }
    }

    pub(super) fn bazaar_answer(
        &mut self,
        answer: &crate::stamp::Admitted<BazaarAnswer>,
        news: &mut Changes,
    ) {
        if !self.accepts_reply(answer.session_id) || self.bazaar.status != BazaarStatus::Waiting {
            news.ignore(
                self.out_of_reply(answer.session_id)
                    .unwrap_or(Ignored::Unexpected),
            );
            return;
        }
        let BazaarAnswer::Refused { reason } = &answer.event;
        self.bazaar.status = BazaarStatus::Refused;
        self.bazaar.rows.clear();
        self.bazaar.seller_incarnations.clear();
        self.bazaar.counts = None;
        self.bazaar.refusal = Some(reason.clone());
        self.bazaar.revision = self.bazaar.revision.wrapping_add(1);
    }
}
