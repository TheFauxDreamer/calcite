//! `RateLimiter`: at most `limit` chunk loads a second, counted over a sliding window of 100 ms slots.

/// One slot's width.
const SLOT_MILLIS: u64 = 100;
const SECOND_NANOS: u64 = 1_000_000_000;
/// How long the original's walk sleeps when over budget.
const BUDGET_POLL_NANOS: u64 = 10_000_000;

pub struct RateLimiter {
    window_millis: u64,
    slot_indexes: Vec<u64>,
    slot_counts: Vec<u64>,
    limit: i32,
    restart: bool,
    window: u64,
    start: u64,
    /// When the next load may go, in nanoseconds on the same clock as `start`'s milliseconds.
    next: u64,
}

impl RateLimiter {
    pub fn new(window_millis: u64, limit: i32) -> RateLimiter {
        let slots = (window_millis / SLOT_MILLIS) as usize + 1;
        RateLimiter {
            window_millis: (slots as u64 - 1) * SLOT_MILLIS,
            slot_indexes: vec![0; slots],
            slot_counts: vec![0; slots],
            limit: limit.max(0),
            restart: true,
            window: 0,
            start: 0,
            next: 0,
        }
    }

    pub fn limit(&self) -> i32 {
        self.limit
    }

    pub fn set_limit(&mut self, limit: i32) {
        let limit = limit.max(0);
        if limit != self.limit {
            self.limit = limit;
            self.restart = true;
        }
    }

    /// The window a load that may go now counts in, after `acquire` let it through.
    pub fn window(&self) -> u64 {
        self.window
    }

    /// `RateLimiter.delay`: how long until another load may go, zero when it may go now (which takes its turn).
    pub fn delay(&mut self, now_millis: u64, working: usize) -> u64 {
        if self.limit <= 0 {
            return 0;
        }
        let now_nanos = now_millis * 1_000_000;
        let interval = SECOND_NANOS.div_ceil(self.limit as u64);
        if self.restart {
            self.restart = false;
            self.window += 1;
            self.slot_counts.fill(0);
            self.start = now_millis;
            self.next = now_nanos + interval;
        }
        let allowance = self.limit as u64 * self.window_millis.min(now_millis - self.start) / 1000;
        if self.count(now_millis, self.slot_indexes.len()) + working as u64 > allowance {
            return interval.min(BUDGET_POLL_NANOS);
        }
        if now_nanos < self.next {
            return self.next - now_nanos;
        }
        self.next = self.next.max(now_nanos.saturating_sub(interval)) + interval;
        0
    }

    /// `RateLimiter.release`: a load that went in `window` is done.
    pub fn release(&mut self, now_millis: u64, window: u64) {
        if window == 0 || window != self.window {
            return;
        }
        let index = now_millis / SLOT_MILLIS;
        let slot = (index % self.slot_indexes.len() as u64) as usize;
        if self.slot_indexes[slot] != index {
            self.slot_indexes[slot] = index;
            self.slot_counts[slot] = 0;
        }
        self.slot_counts[slot] += 1;
    }

    /// `RateLimiter.rate`: loads a second over the window.
    pub fn rate(&self, now_millis: u64) -> f64 {
        let millis = self.window_millis.min(now_millis.saturating_sub(self.start));
        if self.limit > 0 && !self.restart && millis > 0 { 1000.0 * self.count(now_millis, self.slot_indexes.len() - 1) as f64 / millis as f64 } else { 0.0 }
    }

    fn count(&self, now_millis: u64, slots: usize) -> u64 {
        let index = now_millis / SLOT_MILLIS;
        self.slot_indexes.iter().zip(&self.slot_counts).filter(|(slot, _)| **slot + slots as u64 > index).map(|(_, count)| count).sum()
    }
}
