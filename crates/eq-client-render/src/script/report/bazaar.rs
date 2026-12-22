//! Received counts and local progress only; no criteria, names, IDs or prices.
use eq_client_core::world::{BazaarRequest, ClientWorld};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) fn state(world: &ClientWorld, now: Instant) -> Value {
    let search = world.bazaar();
    json!({
        "offered": world.bazaar_ui_supported() && world.can(eq_client_core::Capability::BazaarSearching),
        "status": format!("{:?}", search.status()),
        "request": search.request().map(|request|format!("{request:?}")),
        "received_rows": search.rows().len(),
        "received_counts": search.counts(),
        "receive_limited": search.limited(),
        "search_lane_ready": world.bazaar_blocked(BazaarRequest::Search, now).is_none(),
        "search_blocked": world.bazaar_blocked(BazaarRequest::Search, now),
        "welcome_ready": world.bazaar_blocked(BazaarRequest::Welcome, now).is_none(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bazaar_report_is_only_progress_counts_and_lane_readiness() {
        let at = Instant::now();
        let online = crate::bazaar::test_online(at);
        let value = state(online.world(), at);
        let keys = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            keys,
            [
                "offered",
                "status",
                "request",
                "received_rows",
                "received_counts",
                "receive_limited",
                "search_lane_ready",
                "search_blocked",
                "welcome_ready"
            ]
            .into_iter()
            .collect()
        );
        assert_eq!(value["received_rows"], 0);
        assert!(!value.to_string().contains("Synthetic_Seller"));
    }
}
