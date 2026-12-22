//! Localized notices for a refused bind and for GM actions directed at this player.
use super::{Changes, ClientWorld, Ignored, Notice};
use eq_network_game::{
    binding::{BindAnswer, LINE_COLOUR},
    stamp::Admitted,
};

#[derive(Clone, Copy)]
pub(super) enum GmAction {
    Kick,
    Kill,
}

impl ClientWorld {
    pub(super) const fn shows_bind_and_gm_notices(&self) -> bool {
        crate::generations::dialect(self.generation).shows_bind_and_gm_notices
    }

    pub(super) fn bind_line(&self, answer: &Admitted<BindAnswer>, news: &mut Changes) {
        if !self.in_world() || self.session_id != Some(answer.session_id) {
            news.ignore(
                self.out_of_admission(answer.session_id)
                    .unwrap_or(Ignored::Unexpected),
            );
            return;
        }
        // The session resolved the landing. Both native refusal IDs use the
        // same channel (eqgame.exe 0x4152bd, 0x415f4d).
        let BindAnswer::Refused { string_id } = answer.event;
        news.notices.push(Notice::ServerString {
            id: string_id,
            arguments: Vec::new(),
            message_type: Some(LINE_COLOUR),
        });
    }

    pub(super) fn gm_line(&self, target: &str, action: GmAction, news: &mut Changes) {
        // These records can be broadcast to the zone. Both Titanium handlers
        // compare the received target with the player's own name (0x45ed1a, 0x45ee37).
        if !self.connected || self.session_id.is_none() || self.transfers.pending() {
            news.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
            return;
        }
        if target.is_empty()
            || self
                .player()
                .is_none_or(|p| !p.name.eq_ignore_ascii_case(target))
        {
            return;
        }
        let (id, arguments) = match action {
            GmAction::Kick => (1392, Vec::new()),
            GmAction::Kill => (1391, vec![crate::entities::display_name(target).into()]),
        };
        news.notices.push(Notice::ServerString {
            id,
            arguments,
            message_type: Some(10),
        });
    }
}
