//! `PregenManager`: `/dh pregen`, a spiral of detail 6 sections around a point, each read from disk unless it is
//! already fully generated, as the generation queue does it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use calcite_mod_api::PlayerId;

use crate::pos;

/// One run of `/dh pregen start`.
pub struct Pregen {
    pub dimension: String,
    origin: i64,
    pub total: usize,
    pub next: AtomicUsize,
    pub cancelled: AtomicBool,
    pub source: Option<PlayerId>,
    timing: Mutex<Timing>,
}

struct Timing {
    last_finish: Instant,
    /// `RollingAverage(1000)` and `RollingAverage(50)` of the time between finished sections, in milliseconds.
    long: Vec<f64>,
    short: Vec<f64>,
    last_log: Option<Instant>,
}

fn average(values: &[f64]) -> f64 {
    if values.is_empty() { 0.0 } else { values.iter().sum::<f64>() / values.len() as f64 }
}

impl Pregen {
    pub fn new(dimension: String, (block_x, block_z): (i32, i32), chunk_radius: i32, source: Option<PlayerId>) -> Pregen {
        // `DhSectionPos.convertToDetailLevel` from the block to detail 6.
        let origin = pos::encode(6, block_x.div_euclid(64), block_z.div_euclid(64));
        let side = (f64::from(chunk_radius) / 4.0 * 2.0).ceil();
        Pregen {
            dimension,
            origin,
            total: (side * side) as usize,
            next: AtomicUsize::new(0),
            cancelled: AtomicBool::new(false),
            source,
            timing: Mutex::new(Timing { last_finish: Instant::now(), long: Vec::new(), short: Vec::new(), last_log: None }),
        }
    }

    /// `sectionPosOnSpiral`.
    pub fn section(&self, index: usize) -> i64 {
        if index == 0 {
            return self.origin;
        }
        let mut index = index as i64 - 1;
        let ring = ((index as f64 / 4.0).floor() + 1.0).sqrt().round() as i64;
        index -= ring * 8 * (ring - 1) / 2;
        let mut x = -ring + 1 + (index % (ring * 4)).min(ring * 2 - 1);
        let mut z = ring - (index % (ring * 4) - ring * 2 + 1).max(0);
        if index >= ring * 4 {
            x = -x;
            z = -z;
        }
        pos::encode(pos::detail(self.origin), pos::x(self.origin) + x as i32, pos::z(self.origin) + z as i32)
    }

    /// A section left the pending set.
    pub fn finished(&self) {
        let mut timing = self.timing.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let since = timing.last_finish.elapsed().as_secs_f64() * 1000.0;
        timing.last_finish = Instant::now();
        let Timing { long, short, .. } = &mut *timing;
        for (list, size) in [(long, 1000), (short, 50)] {
            list.push(since);
            if list.len() > size {
                list.remove(0);
            }
        }
    }

    /// Whether `generationProgressDisplayIntervalInSeconds` has passed since the last progress line.
    pub fn due_to_log(&self, interval_seconds: i64) -> bool {
        let mut timing = self.timing.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = timing.last_log.is_none_or(|last| last.elapsed().as_secs_f64() >= interval_seconds as f64);
        if due {
            timing.last_log = Some(Instant::now());
        }
        due
    }

    /// `getStatusString`.
    pub fn status(&self) -> String {
        let mut timing = self.timing.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let next = self.next.load(Ordering::Relaxed);
        let radius = (next as f64).sqrt() / 2.0 * 4.0;
        let ratio = next as f64 / self.total.max(1) as f64;
        let to_generate = ((self.total as f64).sqrt() / 2.0 * 4.0 * 10.0).ceil() / 10.0;
        let interval = average(&timing.long);
        let rate = if interval > 0.0 { (1000.0 / interval * 16.0) as i64 } else { 0 };
        let eta_ms = interval * self.total.saturating_sub(next) as f64;
        let short = average(&timing.short);
        if interval > 0.0 && !(0.5..=2.0).contains(&(short / interval)) {
            timing.long.clear();
        }
        format!("Generated radius: {} / {} chunks ({rate} cps, {}%), ETA: {}", decimals(radius, 3), decimals(to_generate, 1), decimals(ratio * 100.0, 3), eta(eta_ms))
    }
}

/// `DecimalFormat("#.###")`-style: at most `places` decimals, no trailing zeros.
fn decimals(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text }
}

/// `FormatUtil.formatEta`: Java's `Duration.toString` without `PT`, units spaced, fractions dropped, lower case.
fn eta(milliseconds: f64) -> String {
    let total = milliseconds.max(0.0) as u64 / 1000;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 {
        parts.push(format!("{minutes}m"));
    }
    if seconds > 0 || parts.is_empty() {
        parts.push(format!("{seconds}s"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spiral_starts_at_the_origin_and_rings_out() {
        let pregen = Pregen::new("minecraft:overworld".to_owned(), (0, 0), 32, None);
        assert_eq!(pregen.total, 256);
        assert_eq!(pregen.section(0), pos::encode(6, 0, 0));
        let first_ring: std::collections::HashSet<i64> = (1..=8).map(|index| pregen.section(index)).collect();
        assert_eq!(first_ring.len(), 8);
        assert!(first_ring.iter().all(|&section| pos::x(section).abs() <= 1 && pos::z(section).abs() <= 1));
    }

    #[test]
    fn etas_read_as_dh_writes_them() {
        assert_eq!(eta(3_723_400.0), "1h 2m 3s");
        assert_eq!(eta(0.0), "0s");
    }
}
