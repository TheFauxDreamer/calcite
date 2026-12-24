//! `FullDataPayloadSender` with `SharedBandwidthLimit`, and the request limiters of `ServerPlayerState.RateLimiterSet`.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use calcite_mod_api::{PlayerId, Remote};

use crate::protocol::{CHANNEL, Message};

/// `FullDataPayloadSender.TICK_RATE`.
const TICK_RATE: i32 = 20;
/// `FULL_DATA_SPLIT_SIZE_IN_BYTES`.
const SPLIT_SIZE: usize = 1_048_000;

/// `FullDataPayload.lastBufferId`: one count for the whole server.
static LAST_BUFFER_ID: AtomicI32 = AtomicI32::new(0);

pub fn next_buffer_id() -> i32 {
    LAST_BUFFER_ID.fetch_add(1, Ordering::Relaxed)
}

/// A payload on its way: its buffer, sent in splits, then the message that names it.
struct Transfer {
    buffer_id: i32,
    bytes: Arc<Vec<u8>>,
    sent: usize,
    then: Message,
    /// What runs once the message is sent: the request's limiter permit comes back.
    done: Option<Done>,
}

/// A callback for a finished transfer.
pub type Done = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct PlayerQueue {
    transfers: VecDeque<Transfer>,
    /// `getPlayerBandwidthLimit` from the session, in KB/s; 0 is none.
    limit: i32,
}

/// Every player's transfers, sent by one thread at `TICK_RATE`.
pub struct Sender {
    players: Mutex<HashMap<PlayerId, PlayerQueue>>,
    global_limit: AtomicI32,
    remote: Arc<dyn Remote>,
}

impl Sender {
    pub fn start(remote: Arc<dyn Remote>, global_limit: i32) -> Arc<Sender> {
        let sender = Arc::new(Sender { players: Mutex::default(), global_limit: AtomicI32::new(global_limit), remote });
        let ticking = Arc::downgrade(&sender);
        std::thread::Builder::new()
            .name("FullDataPayloadSender".to_owned())
            .spawn(move || {
                let mut next = Instant::now();
                loop {
                    next += Duration::from_millis((1000 / TICK_RATE) as u64);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                    let Some(sender) = ticking.upgrade() else {
                        return;
                    };
                    sender.tick();
                }
            })
            .expect("the payload sender thread starts");
        sender
    }

    /// `globalBandwidthLimit` changed.
    pub fn set_global_limit(&self, limit: i32) {
        self.global_limit.store(limit, Ordering::Relaxed);
    }

    /// A player's session began: its sender ticks from now on.
    pub fn add_player(&self, player: PlayerId, limit: i32) {
        self.lock().entry(player).or_default().limit = limit;
    }

    pub fn set_limit(&self, player: PlayerId, limit: i32) {
        if let Some(queue) = self.lock().get_mut(&player) {
            queue.limit = limit;
        }
    }

    pub fn remove_player(&self, player: PlayerId) {
        self.lock().remove(&player);
    }

    /// `sendInChunks`.
    pub fn send(&self, player: PlayerId, buffer_id: i32, bytes: Arc<Vec<u8>>, then: Message, done: Option<Done>) {
        if let Some(queue) = self.lock().get_mut(&player) {
            queue.transfers.push_back(Transfer { buffer_id, bytes, sent: 0, then, done });
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PlayerId, PlayerQueue>> {
        self.players.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// One `tick` of every player's sender.
    fn tick(&self) {
        let mut players = self.lock();
        let global = match self.global_limit.load(Ordering::Relaxed) {
            0 => i32::MAX,
            limit => limit,
        };
        let share = global / (players.len().max(1) as i32);
        for (&player, queue) in players.iter_mut() {
            let rate = queue.limit.min(share);
            let mut budget = if rate > 0 { (i64::from(rate) * 1000 / i64::from(TICK_RATE) + 1) as usize } else { usize::MAX };
            while budget > 0 {
                let Some(transfer) = queue.transfers.front_mut() else {
                    break;
                };
                let size = budget.min(SPLIT_SIZE).min(transfer.bytes.len() - transfer.sent);
                let first = transfer.sent == 0;
                let split = Message::FullDataSplit { buffer_id: transfer.buffer_id, bytes: transfer.bytes[transfer.sent..transfer.sent + size].to_vec(), first };
                self.remote.send_payload(player, CHANNEL, &split.encode());
                transfer.sent += size;
                budget -= size;
                if transfer.sent == transfer.bytes.len() {
                    let finished = queue.transfers.pop_front().expect("the front transfer");
                    self.remote.send_payload(player, CHANNEL, &finished.then.encode());
                    if let Some(done) = finished.done {
                        done();
                    }
                }
            }
        }
    }
}

/// Guava's `RateLimiter` as `SmoothBursty` with a second of burst, created unlimited and given its rate before each
/// try, as `SupplierBasedRateLimiter` does.
pub struct RateLimiter {
    started: Instant,
    rate: f64,
    max_permits: f64,
    stored: f64,
    next_free: f64,
}

impl Default for RateLimiter {
    fn default() -> RateLimiter {
        RateLimiter { started: Instant::now(), rate: f64::INFINITY, max_permits: f64::INFINITY, stored: 0.0, next_free: 0.0 }
    }
}

impl RateLimiter {
    fn now_micros(&self) -> f64 {
        self.started.elapsed().as_micros() as f64
    }

    fn interval(&self) -> f64 {
        1_000_000.0 / self.rate
    }

    fn resync(&mut self, now: f64) {
        if now > self.next_free {
            let fresh = if self.rate.is_infinite() { f64::INFINITY } else { (now - self.next_free) / self.interval() };
            self.stored = self.max_permits.min(self.stored + fresh);
            self.next_free = now;
        }
    }

    fn set_rate(&mut self, rate: f64) {
        let now = self.now_micros();
        self.resync(now);
        let old_max = self.max_permits;
        self.rate = rate;
        self.max_permits = rate;
        self.stored = if old_max.is_infinite() {
            self.max_permits
        } else if old_max == 0.0 {
            0.0
        } else {
            self.stored * self.max_permits / old_max
        };
    }

    /// `tryAcquire(1)` without waiting.
    pub fn try_acquire(&mut self, rate: i32) -> bool {
        self.set_rate(f64::from(rate));
        let now = self.now_micros();
        if self.next_free > now {
            return false;
        }
        self.resync(now);
        let spent = self.stored.min(1.0);
        let fresh = 1.0 - spent;
        self.next_free += fresh * self.interval();
        self.stored -= spent;
        true
    }
}

/// `SupplierBasedRateAndConcurrencyLimiter`: at most `limit` requests in flight and `limit` a second.
#[derive(Default)]
pub struct Limiter {
    rate: RateLimiter,
    pending: i32,
}

impl Limiter {
    pub fn try_acquire(&mut self, limit: i32) -> bool {
        self.pending += 1;
        if self.pending > limit {
            self.pending -= 1;
            return false;
        }
        if !self.rate.try_acquire(limit) {
            self.pending -= 1;
            return false;
        }
        true
    }

    pub fn release(&mut self) {
        self.pending -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limiter_allows_a_burst_then_holds() {
        let mut limiter = Limiter::default();
        for _ in 0..3 {
            assert!(limiter.try_acquire(3));
        }
        assert!(!limiter.try_acquire(3));
        limiter.release();
        assert!(limiter.try_acquire(3));
    }
}
