//! Producer-bound receive observations, independent of the gameplay relay.
use eq_client_core::{TransportFreshness, locks::lock};
use eq_network::client::ReceiveClock;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct State {
    run_id: Option<u64>,
    latest: Option<TransportFreshness>,
    retired: bool,
}

/// Every clone belongs to one SessionWorker; it is never reused for a new run.
#[derive(Clone, Default)]
pub(super) struct ReceiveBridge(Arc<Mutex<State>>);

impl ReceiveBridge {
    pub(super) fn observer(
        &self,
    ) -> Arc<dyn Fn(eq_network::client::TransportFreshness) + Send + Sync> {
        let clock = self.clone();
        Arc::new(move |observed| clock.observe(observed))
    }

    /// The optional SDK observer calls this directly, without gameplay queueing,
    /// logs, IO, fallible callback results or inferred receipt timestamps.
    fn observe(&self, observed: eq_network::client::TransportFreshness) {
        let mut state = lock(&self.0);
        if state.retired || state.run_id.is_some_and(|run| run != observed.run_id) {
            return;
        }
        state.run_id = Some(observed.run_id);
        state.latest = match observed.clock {
            ReceiveClock::Unavailable => None,
            ReceiveClock::Active {
                session_id,
                received_at,
            } => Some(TransportFreshness {
                run_id: observed.run_id,
                session_id,
                received_at,
            }),
        };
    }

    pub(super) fn latest(&self) -> Option<TransportFreshness> {
        lock(&self.0).latest
    }

    /// Permanent for this producer, including late observations after stop.
    pub(super) fn retire(&self) {
        let mut state = lock(&self.0);
        state.retired = true;
        state.latest = None;
    }

    pub(super) fn on_exit(&self) -> Retire {
        Retire(self.clone())
    }
}

pub(super) struct Retire(ReceiveBridge);
impl Drop for Retire {
    fn drop(&mut self) {
        self.0.retire();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_network::client::TransportFreshness as Observation;
    use std::time::{Duration, Instant};

    fn active(run_id: u64, session_id: u64, received_at: Instant) -> Observation {
        Observation {
            run_id,
            clock: ReceiveClock::Active {
                session_id,
                received_at,
            },
        }
    }

    #[test]
    fn exact_observer_values_coalesce_without_crossing_run_or_admission_identity() {
        let clock = ReceiveBridge::default();
        let observe = clock.observer();
        let received = Instant::now();
        assert_eq!(clock.latest(), None);
        observe(Observation {
            run_id: 31,
            clock: ReceiveClock::Unavailable,
        });
        observe(active(31, 7, received));
        observe(active(31, 7, received + Duration::from_millis(125)));
        let current = TransportFreshness {
            run_id: 31,
            session_id: 7,
            received_at: received + Duration::from_millis(125),
        };
        assert_eq!(clock.latest(), Some(current));
        observe(active(32, 7, received + Duration::from_secs(1)));
        observe(Observation {
            run_id: 32,
            clock: ReceiveClock::Unavailable,
        });
        assert_eq!(clock.latest(), Some(current));
        observe(Observation {
            run_id: 31,
            clock: ReceiveClock::Unavailable,
        });
        assert_eq!(
            clock.latest(),
            None,
            "transfer/unavailable clears immediately"
        );
        observe(active(31, 8, received));
        assert_eq!(
            clock.latest().unwrap().received_at,
            received,
            "no invented receive on recovery"
        );
        assert_eq!(clock.latest().unwrap().age_at(Some(7), received), None);
        assert_eq!(
            clock.latest().unwrap().age_at(Some(8), received),
            Some(Duration::ZERO)
        );
        let replacement = ReceiveBridge::default();
        assert_eq!(replacement.latest(), None, "another worker shares no cell");
        replacement.observer()(active(32, 8, received));
        assert_eq!(replacement.latest().unwrap().run_id, 32);
        assert_eq!(clock.latest().unwrap().run_id, 31);
    }

    #[test]
    fn receive_observer_bypasses_paused_gameplay_and_old_connected_news_cannot_restore_it() {
        use super::super::relay;
        use eq_client_core::{WorldUpdate, world::Link};
        use eq_network::client::CancellationToken;
        let (relay, queued, forward) = relay::tests::paused(1, 8);
        let cancel = CancellationToken::default();
        relay
            .send(&cancel, WorldUpdate::Connection(Link::Entering))
            .unwrap();
        relay
            .send(&cancel, WorldUpdate::Connection(Link::Connected))
            .unwrap();
        let clock = ReceiveBridge::default();
        let observe = clock.observer();
        let received = Instant::now();
        observe(active(31, 7, received));
        observe(active(31, 7, received + Duration::from_secs(5)));
        assert_eq!(
            clock.latest().unwrap().received_at,
            received + Duration::from_secs(5)
        );
        assert!(matches!(
            queued.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        clock.retire();
        relay.close(WorldUpdate::Connection(Link::Ended));
        let forwarder = std::thread::spawn(forward);
        for expected in [Link::Entering, Link::Connected, Link::Ended] {
            let update = queued.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(matches!(update, WorldUpdate::Connection(actual) if actual == expected));
            assert_eq!(clock.latest(), None);
        }
        forwarder.join().unwrap();
        assert!(matches!(
            queued.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn worker_exit_guard_retires_on_success_error_and_panic_without_late_revival() {
        for outcome in 0..3 {
            let clock = ReceiveBridge::default();
            let observe = clock.observer();
            let at = Instant::now();
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _exit = clock.on_exit();
                observe(active(31, 7, at));
                assert!(clock.latest().is_some());
                match outcome {
                    0 => Ok(()),
                    1 => Err("synthetic worker error"),
                    _ => panic!("synthetic worker unwind outside the observer"),
                }
            }));
            assert_eq!(ended.is_err(), outcome == 2);
            assert_eq!(clock.latest(), None);
            observe(active(31, 7, at + Duration::from_secs(1)));
            assert_eq!(clock.latest(), None, "retired producer never revives");
        }
    }
}
