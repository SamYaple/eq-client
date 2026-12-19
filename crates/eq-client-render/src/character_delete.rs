//! Character deletion ([`eq_client_state::character_delete`]), and the
//! question the player is asked before it goes.
use eq_client_core::deletion::Request;

/// The question that confirms the deletion `request` names.
pub(super) fn question(request: &Request) -> crate::confirm::Question {
    crate::confirm::Question::DeleteCharacter {
        scope: request.scope(),
        request_id: request.request_id(),
    }
}
