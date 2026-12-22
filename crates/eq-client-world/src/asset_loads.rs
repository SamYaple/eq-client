//! Bounded, deduplicated archive work. Each cache owns a queue and cancels its
//! generation on admission reset; only its caller installs completed GPU data.
use eq_client_state::background::Background;
use std::{
    collections::{HashSet, VecDeque},
    hash::Hash,
};

/// A lookup distinguishes a pending read from a known missing installed asset.
pub enum Asset<T> {
    /// The read has not finished.
    Pending,
    /// The installation has no such asset.
    Missing,
    /// The asset, read.
    Ready(T),
}

const CAPACITY: usize = 64;

struct Request<K, V> {
    key: K,
    load: Box<dyn FnOnce() -> Option<V> + Send + Sync>,
}

/// At most `WIDTH` decodes running side by side, one unless its owner says,
/// and a bounded waiting queue, scoped to its cache owner.
pub struct Loads<K, V, const WIDTH: usize = 1> {
    generation: u64,
    active: [Background<(K, Option<V>)>; WIDTH],
    waiting: VecDeque<Request<K, V>>,
    pending: HashSet<K>,
}

impl<K, V, const WIDTH: usize> Default for Loads<K, V, WIDTH> {
    fn default() -> Self {
        Self {
            generation: 0,
            active: std::array::from_fn(|_| Background::default()),
            waiting: VecDeque::new(),
            pending: HashSet::new(),
        }
    }
}

impl<K: Clone + Eq + Hash + Send + 'static, V: Send + 'static, const WIDTH: usize>
    Loads<K, V, WIDTH>
{
    /// Identifies this cache lifetime, including failed archive-open attempts.
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether this key's result is still to come.
    pub fn pending(&self, key: &K) -> bool {
        self.pending.contains(key)
    }

    /// Enqueues once per key. False means capacity was reached; callers may
    /// retry next frame and must not remember that as a missing asset.
    pub fn request(
        &mut self,
        key: K,
        load: impl FnOnce() -> Option<V> + Send + Sync + 'static,
    ) -> bool {
        if self.pending.contains(&key) {
            return true;
        }
        if self.pending.len() >= CAPACITY {
            return false;
        }
        self.pending.insert(key.clone());
        self.waiting.push_back(Request {
            key,
            load: Box::new(load),
        });
        self.start();
        true
    }

    /// Takes one finished result, whichever came first of those running, then
    /// starts the next read. Callers take one per frame while the game shows.
    pub fn poll(&mut self) -> Option<(K, Option<V>)> {
        let generation = Some(self.generation);
        let result = self.active.iter_mut().find_map(|job| job.poll(generation));
        if let Some((key, _)) = &result {
            self.pending.remove(key);
        }
        self.start();
        result
    }

    fn start(&mut self) {
        for job in &mut self.active {
            if !job.pending(Some(self.generation))
                && let Some(request) = self.waiting.pop_front()
            {
                job.start(self.generation, move || (request.key, (request.load)()));
            }
        }
    }

    /// Abandons old results without waiting for a filesystem read to finish.
    pub fn clear(&mut self) {
        self.active.iter_mut().for_each(Background::clear);
        self.waiting.clear();
        self.pending.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };

    fn next<K, V, const WIDTH: usize>(loads: &mut Loads<K, V, WIDTH>) -> (K, Option<V>)
    where
        K: Clone + Eq + Hash + Send + 'static,
        V: Send + 'static,
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(value) = loads.poll() {
                return value;
            }
            assert!(Instant::now() < deadline, "asset job did not finish");
            std::thread::yield_now();
        }
    }

    #[test]
    fn requests_are_deduplicated_and_capacity_is_bounded() {
        let (release, wait) = mpsc::channel();
        let wait = Mutex::new(wait);
        let count = Arc::new(AtomicUsize::new(0));
        let mut loads = Loads::<_, _>::default();
        let runs = count.clone();
        assert!(loads.request(0, move || {
            runs.fetch_add(1, Ordering::SeqCst);
            wait.lock().unwrap().recv().ok()
        }));
        assert!(loads.request(0, || panic!("duplicate read")));
        for key in 1..CAPACITY {
            assert!(loads.request(key, move || Some(key)));
        }
        assert!(!loads.request(CAPACITY, || Some(CAPACITY)));
        assert!(loads.poll().is_none());
        release.send(0).unwrap();
        assert_eq!(next(&mut loads), (0, Some(0)));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(loads.request(CAPACITY, || Some(CAPACITY)));
        for key in 1..=CAPACITY {
            assert_eq!(next(&mut loads), (key, Some(key)));
        }
    }

    #[test]
    fn reset_discards_an_in_flight_result_and_its_waiting_work() {
        let (release, wait) = mpsc::channel();
        let (started, start) = mpsc::channel();
        let wait = Mutex::new(wait);
        let mut loads = Loads::<_, _>::default();
        loads.request("old", move || {
            started.send(()).unwrap();
            wait.lock().unwrap().recv().ok()
        });
        start.recv_timeout(Duration::from_secs(5)).unwrap();
        loads.request("waiting", || panic!("obsolete queued work"));
        loads.clear();
        release.send(1).unwrap();
        loads.request("new", || Some(2));
        assert_eq!(next(&mut loads), ("new", Some(2)));
        assert!(loads.poll().is_none());
    }

    #[test]
    fn a_wide_owner_reads_side_by_side_and_no_more_than_its_width() {
        let mut loads = Loads::<_, _, 2>::default();
        let (started, start) = mpsc::channel();
        let release: Vec<_> = (0..3)
            .map(|key| {
                let (release, wait) = mpsc::channel::<()>();
                let (started, wait) = (started.clone(), Mutex::new(wait));
                assert!(loads.request(key, move || {
                    started.send(key).unwrap();
                    wait.lock().unwrap().recv().ok()
                }));
                release
            })
            .collect();
        let wait = Duration::from_secs(5);
        let mut first = [
            start.recv_timeout(wait).unwrap(),
            start.recv_timeout(wait).unwrap(),
        ];
        first.sort_unstable();
        assert_eq!(first, [0, 1]);
        assert!(loads.poll().is_none() && start.try_recv().is_err());
        // The second finishes first, and its place goes to the one waiting.
        release[1].send(()).unwrap();
        assert_eq!(next(&mut loads), (1, Some(())));
        assert_eq!(start.recv_timeout(wait).unwrap(), 2);
        assert!(loads.pending(&0) && !loads.pending(&1) && loads.pending(&2));
        release[0].send(()).unwrap();
        release[2].send(()).unwrap();
        let mut rest = [next(&mut loads).0, next(&mut loads).0];
        rest.sort_unstable();
        assert_eq!(rest, [0, 2]);
    }
}
