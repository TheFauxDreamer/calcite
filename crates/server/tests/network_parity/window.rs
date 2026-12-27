use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::waits::{AWAIT_LIMIT, POLL, STEP_LIMIT};

const HARNESS_FAILURE: &str = "harness failure: ";

pub enum Wait {
    Listen(Duration),
    Done,
    Overran,
}

pub struct Window {
    started: Instant,
    first: Duration,
    quiet: Duration,
    heard: Mutex<Option<Instant>>,
    awaiting: AtomicUsize,
    chunks_only: bool,
    limit: Duration,
    await_limit: Duration,
}

impl Window {
    pub fn new(first: Duration, quiet: Duration, awaiting: usize) -> Window {
        Window {
            started: Instant::now(),
            first,
            quiet,
            heard: Mutex::new(None),
            awaiting: AtomicUsize::new(awaiting),
            chunks_only: false,
            limit: STEP_LIMIT,
            await_limit: AWAIT_LIMIT,
        }
    }

    /// A window that waits up to `limit`, rather than the usual limits, both for an awaited packet and for quiet.
    pub fn limited(self, limit: Duration) -> Window {
        Window { limit, await_limit: limit, ..self }
    }

    pub fn of_chunks(quiet: Duration) -> Window {
        Window {
            chunks_only: true,
            ..Window::new(quiet, quiet, 0)
        }
    }

    pub fn heard(&self, chunk: bool) {
        if chunk || !self.chunks_only {
            *self.heard.lock().expect("no listener panicked") = Some(Instant::now());
        }
    }

    pub fn arrived(&self) {
        self.awaiting.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn wait(&self, awaiting: bool) -> Wait {
        if self.started.elapsed() >= self.limit {
            return Wait::Overran;
        }
        if awaiting {
            return Wait::Listen(self.await_limit.saturating_sub(self.started.elapsed()));
        }
        let end = match *self.heard.lock().expect("no listener panicked") {
            Some(at) => at + self.quiet,
            None => self.started + self.first,
        };
        let left = end.saturating_duration_since(Instant::now());
        match (left.is_zero(), self.awaiting.load(Ordering::SeqCst)) {
            (true, 0) => Wait::Done,
            (true, _) => Wait::Listen(POLL),
            (false, _) => Wait::Listen(left.min(self.limit.saturating_sub(self.started.elapsed()))),
        }
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn overran(&self, label: &str) -> String {
        let heard = if self.chunks_only { "got new chunks" } else { "heard packets" };
        format!("{HARNESS_FAILURE}step {label:?} {heard} for {} s without going quiet", self.limit.as_secs())
    }
}

pub fn never_came(label: &str) -> String {
    format!("{HARNESS_FAILURE}step {label:?} waited {} s for a packet that never came", AWAIT_LIMIT.as_secs())
}

pub fn never_stepped(label: &str) -> String {
    format!("{HARNESS_FAILURE}step {label:?} never saw two time syncs in a row with the same game time after its tick step, so its stepped ticks never ended")
}

pub fn missed_sync(label: &str) -> String {
    format!("{HARNESS_FAILURE}step {label:?} missed the time sync it was timed to")
}

pub const SENT_AFTER_CLOSE: &str = "harness failure: the scene went on sending after its connection closed";

/// `last` holds the step that couldn't be sent, then the one before it, in which the connection closed.
pub fn sent_after_close(last: &[&str]) -> String {
    let during = last.last().copied().unwrap_or_default();
    format!("{SENT_AFTER_CLOSE} during {during:?}, so the steps after that never ran")
}

pub fn harness_failures(name: &str, side: &str, packets: &[String]) -> Vec<String> {
    packets
        .iter()
        .filter(|entry| entry.starts_with(HARNESS_FAILURE))
        .map(|entry| format!("{name}: {side} {entry}"))
        .collect()
}
