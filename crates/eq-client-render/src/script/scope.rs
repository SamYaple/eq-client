//! An optional caller-authored world identity, checked before every driver turn.
use crate::online::OnlineState;

pub(crate) use eq_client_script::ExpectedWorld;

/// Why a run for `expected` may not go on in the world as it is now.
pub(crate) fn refusal(expected: &ExpectedWorld, online: &OnlineState) -> Option<String> {
    expected.refused_by(online.script_world().as_ref())
}
