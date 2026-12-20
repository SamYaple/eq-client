//! One replaceable asset job, scoped to the admission that requested it, and
//! the pool route searches run on.
use bevy::tasks::{AsyncComputeTaskPool, Task, TaskPool, block_on, poll_once};

/// Runs route searches on the compute task pool, off the frame.
pub struct ComputePool;

impl eq_client_core::movement::Background for ComputePool {
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) {
        static THREADS: std::sync::Once = std::sync::Once::new();
        let pool = AsyncComputeTaskPool::get_or_init(TaskPool::new);
        THREADS.call_once(|| {
            bevy::log::info!(threads = pool.thread_num(), "Route search pool");
        });
        pool.spawn(async move { job() }).detach();
    }
}

/// At most one background job, tagged with the admission that started it.
pub struct Background<T> {
    task: Option<(u64, Task<T>)>,
}

impl<T> Default for Background<T> {
    fn default() -> Self {
        Self { task: None }
    }
}

impl<T: Send + 'static> Background<T> {
    /// Runs archive work on the task pool, never on the frame thread.
    pub fn start(&mut self, admission: u64, work: impl FnOnce() -> T + Send + 'static) {
        self.task = Some((
            admission,
            AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(async move { work() }),
        ));
    }

    /// Whether this admission's job has yet to hand over its result.
    pub fn pending(&self, admission: Option<u64>) -> bool {
        self.task
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) == admission)
    }

    /// Obsolete results are discarded without waiting for their read to finish.
    pub fn poll(&mut self, admission: Option<u64>) -> Option<T> {
        let (id, task) = self.task.as_mut()?;
        if Some(*id) != admission {
            self.clear();
            return None;
        }
        let result = block_on(poll_once(task))?;
        self.clear();
        Some(result)
    }

    /// Drops the job, whether or not it finished.
    pub fn clear(&mut self) {
        self.task = None;
    }

    /// Stage a completed task for tests of the normal poll and handoff path.
    ///
    /// # Panics
    /// Panics if the dedicated executor cannot run its single ready task.
    #[cfg(any(test, feature = "testing"))]
    pub fn stage_ready(&mut self, admission: u64, result: T) {
        let executor = bevy::tasks::ThreadExecutor::new();
        let task = executor.spawn(std::future::ready(result));
        assert!(executor.ticker().unwrap().try_tick());
        assert!(task.is_finished());
        self.task = Some((admission, task));
    }

    /// A job for this admission that never finishes.
    #[cfg(any(test, feature = "testing"))]
    pub fn keep_pending(&mut self, admission: u64) {
        self.task = Some((
            admission,
            AsyncComputeTaskPool::get_or_init(TaskPool::new).spawn(std::future::pending()),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_blocked_loader_does_not_block_event_consumption() {
        let (release, wait) = mpsc::channel();
        let mut job = Background::default();
        job.start(7, move || wait.recv().unwrap());
        let (events, receiver) = mpsc::sync_channel(1024);
        for batch in 0..16 {
            for n in 0..256 {
                events.try_send(batch * 256 + n).unwrap();
            }
            assert!(job.poll(Some(7)).is_none());
            for n in 0..256 {
                assert_eq!(receiver.try_recv().unwrap(), batch * 256 + n);
            }
        }
        release.send(42).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(result) = job.poll(Some(7)) {
                assert_eq!(result, 42);
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "loader never completed"
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_completed_job_is_delivered_once_and_only_to_its_admission() {
        let mut job = Background::default();
        job.stage_ready(7, 42);
        assert!(job.pending(Some(7)));
        assert_eq!(job.poll(Some(7)), Some(42));
        assert!(!job.pending(Some(7)));
        assert_eq!(job.poll(Some(7)), None);

        job.stage_ready(7, 43);
        assert_eq!(job.poll(Some(8)), None);
        assert_eq!(job.poll(Some(7)), None);
    }

    #[test]
    fn an_old_admission_cannot_install_its_result() {
        let mut job = Background::default();
        job.start(1, || 42);
        assert!(job.pending(Some(1)));
        assert!(!job.pending(Some(2)));
        assert_eq!(job.poll(Some(2)), None);
        assert!(!job.pending(Some(1)));
        assert_eq!(job.poll(Some(1)), None);
    }
}
