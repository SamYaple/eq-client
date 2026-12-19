//! The online state, with this crate's zone entry as the scene its
//! background load prepares.

/// What the server has told the client, and the zone scene loading for it.
pub type OnlineState = eq_client_state::online::OnlineState<crate::zone::PreparedEntry>;
