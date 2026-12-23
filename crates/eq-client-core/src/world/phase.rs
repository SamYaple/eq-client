//! Why the world can't take a piece of news now, and what it leaves of an
//! update for the session's gap file. A gate that turns news away says why
//! with these, at the gate ([`Changes::ignore`]).
use super::{Changes, ClientWorld, Ignored, zone::EntryStage};
use crate::{WorldUpdate, gaps::Kind};

impl ClientWorld {
    /// Why news that needs a connection can't be taken now; none while
    /// connected.
    pub(super) fn unlinked(&self) -> Option<Ignored> {
        if self.connected {
            None
        } else if self.transfers.pending() {
            Some(Ignored::ZoneChange)
        } else {
            Some(Ignored::NotConnected)
        }
    }

    /// Why news that needs the player in the world can't be taken now; none
    /// while [`ClientWorld::in_world`].
    pub(super) fn out_of_phase(&self) -> Option<Ignored> {
        if self.transfers.pending() {
            Some(Ignored::ZoneChange)
        } else if let Some(why) = self.unlinked() {
            Some(why)
        } else if self.session_id.is_none() {
            Some(Ignored::NotAdmitted)
        } else if self.dying.dead() {
            Some(Ignored::Dead)
        } else {
            None
        }
    }

    /// Why news the session may tell with the zone entry can't be taken now.
    /// The session tells an admission's first state after the entry and
    /// before the connection, so none from the entry on, until the link or
    /// the zone is left; a dead player's world still takes it.
    pub(super) fn out_of_zone_entry(&self) -> Option<Ignored> {
        if self.transfers.pending() {
            Some(Ignored::ZoneChange)
        } else if self.zone.entry_stage == EntryStage::Receiving {
            None
        } else if let Some(why) = self.unlinked() {
            Some(why)
        } else {
            self.session_id.is_none().then_some(Ignored::NotAdmitted)
        }
    }

    /// Why news of this admission can't be taken now: it is not the current
    /// one, or as [`ClientWorld::out_of_phase`].
    pub(super) fn out_of_admission(&self, session_id: u64) -> Option<Ignored> {
        self.not_current(session_id).or_else(|| self.out_of_phase())
    }

    /// Why a reply that names this admission no longer applies; none while
    /// [`ClientWorld::accepts_reply`].
    pub(super) fn out_of_reply(&self, session_id: u64) -> Option<Ignored> {
        self.not_current(session_id).or_else(|| self.unlinked())
    }

    fn not_current(&self, session_id: u64) -> Option<Ignored> {
        match self.session_id {
            None => Some(Ignored::NotAdmitted),
            Some(current) => (current != session_id).then_some(Ignored::Earlier),
        }
    }

    /// Why news of a spawn that is not the player is not taken.
    pub(super) const fn about_another(&self) -> Ignored {
        if self.player.is_some() {
            Ignored::AboutAnother
        } else {
            Ignored::NotAdmitted
        }
    }

    /// What `update` leaves for the session's gap file once applied: news
    /// this client does not show yet, or news the world lost, by its kind's
    /// name and never by what it holds. Nothing for an update that was used
    /// or that loses nothing.
    #[must_use]
    pub fn left(&self, update: &WorldUpdate, changes: &Changes) -> Option<(&'static str, Kind)> {
        if let Some(name) = changes.unshown {
            return Some((name, Kind::Unshown));
        }
        let WorldUpdate::Game(event) = update else {
            return None;
        };
        let reason = changes.ignored?.lost()?;
        let name = crate::gaps::variant_name(event).unwrap_or("unnamed news");
        Some((
            name,
            Kind::Dropped {
                reason: reason.to_owned(),
            },
        ))
    }
}
