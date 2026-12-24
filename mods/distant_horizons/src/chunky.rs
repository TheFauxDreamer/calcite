//! `AbstractChunkyAccessor`: while Chunky generates, DH turns its own world generation off through `generatorPlan`'s
//! API value, and a timeout thread turns it back on once Chunky has been quiet for two seconds. DH listens through
//! `ChunkyAPI.onGenerationProgress`, which Calcite's Chunky port sends as the `chunky:generation_progress` signal.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use calcite_mod_api::{LogLevel, Remote};

/// What Calcite's Chunky port signals for each `GenerationProgressEvent`; its first argument is the world.
pub const GENERATION_PROGRESS: &str = "chunky:generation_progress";
pub const RUNNING: &str = "Chunky running. Disabling DH world gen...";
pub const STOPPED: &str = "Chunky no longer running. Re-enabling DH world gen...";
/// `ThreadUtil.makeSingleDaemonThreadPool("Chunky Timeout Handler")`'s one thread.
pub const TIMEOUT_THREAD: &str = "DH-Chunky Timeout Handler Thread[0]";
/// `TIME_BETWEEN_RUNNING_CHECKS_MS`.
const CHECK_EVERY: Duration = Duration::from_millis(1000);
/// `CHUNKY_MIN_INACTIVE_TIME_MS`.
const INACTIVE_MILLIS: i64 = 2000;

/// The thread Chunky's generation runs on, where DH's listener logs: `Chunky-<world> Thread`.
pub fn generation_thread(world: &str) -> String {
    format!("Chunky-{world} Thread")
}

/// The accessor's state.
#[derive(Default)]
pub struct Watch {
    /// `chunkyApiEventBound`: DH binds its listener at the first chunk update (`tryRunFirstTimeSetup`).
    pub bound: bool,
    timeout: Arc<Timeout>,
}

#[derive(Default)]
struct Timeout {
    /// `lastChunkyRunMsRef`.
    last_run: AtomicI64,
    /// `timeoutThreadRunningRef`.
    running: AtomicBool,
    /// The thread found Chunky quiet: the API value is to be cleared, its listeners fired, on the server thread.
    finished: AtomicBool,
}

impl Watch {
    /// `onGenEvent`'s bookkeeping: the time of this event, and the timeout thread started unless it runs.
    pub fn generated(&self, now: i64, remote: &Arc<dyn Remote>) {
        self.timeout.last_run.store(now, Ordering::SeqCst);
        if self.timeout.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let timeout = Arc::clone(&self.timeout);
        let remote = Arc::clone(remote);
        let started = std::thread::Builder::new().name(TIMEOUT_THREAD.to_owned()).spawn(move || {
            loop {
                std::thread::sleep(CHECK_EVERY);
                if crate::now_millis() - timeout.last_run.load(Ordering::SeqCst) >= INACTIVE_MILLIS {
                    break;
                }
            }
            remote.log(TIMEOUT_THREAD, LogLevel::Info, STOPPED);
            timeout.finished.store(true, Ordering::SeqCst);
            timeout.running.store(false, Ordering::SeqCst);
        });
        if started.is_err() {
            self.timeout.running.store(false, Ordering::SeqCst);
        }
    }

    /// Whether the timeout thread has finished since last asked: then the API value goes.
    pub fn take_finished(&self) -> bool {
        self.timeout.finished.swap(false, Ordering::SeqCst)
    }
}
