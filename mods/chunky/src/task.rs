//! A generation task (`GenerationTask`): walks the selection's chunks, skips those outside the shape and those already
//! generated, and loads the rest, at most 64 at once (`MaxWorkingCount`) and within the rate limit. On Fabric the walk
//! runs on a thread of its own and blocks for a free slot; here it advances on the server thread every tick, as chunks
//! finish loading, which comes to the same sequence of loads.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::iterator::{Chunk, ChunkIterator};
use crate::rate::RateLimiter;
use crate::region::{self, RegionStatus};
use crate::selection::Selection;
use crate::shape::Shape;

/// `MaxWorkingCount.DEFAULT`.
pub const MAX_WORKING: usize = 64;
/// `GenerationTask.SAMPLE_INTERVAL`: rates are worked out over the last 30 seconds.
const SAMPLE_INTERVAL: u64 = 30_000;
const SAMPLE_SUB_INTERVAL: u64 = SAMPLE_INTERVAL / 30;
/// `GenerationTask.AUTO_SAVE_INTERVAL`: a running task is saved every minute.
const AUTO_SAVE_INTERVAL: u64 = 60_000;

pub fn now_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// `GenerationTask.Progress`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub world: String,
    pub chunk_count: u64,
    pub complete: bool,
    pub percent: f32,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
    pub rate: f64,
    pub chunk: Chunk,
}

impl Progress {
    /// The message `Progress.sendUpdate` sends: its key and arguments.
    pub fn message(&self) -> (&'static str, Vec<String>) {
        let percent = crate::input::fixed(f64::from(self.percent), 2);
        let time = [self.hours.to_string(), format!("{:02}", self.minutes), format!("{:02}", self.seconds)];
        if self.complete {
            ("task_done", vec![self.world.clone(), self.chunk_count.to_string(), percent, time[0].clone(), time[1].clone(), time[2].clone()])
        } else {
            (
                "task_update",
                vec![
                    self.world.clone(),
                    self.chunk_count.to_string(),
                    percent,
                    time[0].clone(),
                    time[1].clone(),
                    time[2].clone(),
                    crate::input::fixed(self.rate, 1),
                    self.chunk.0.to_string(),
                    self.chunk.1.to_string(),
                ],
            )
        }
    }
}

/// What a step of a task wants said or done, which the mod carries out with the server at hand.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Progress for the console (and, when the task is done, its owner): `Progress.sendUpdate`.
    Progress(Progress),
    /// `GenerationTaskUpdateEvent`: the boss bar follows the progress.
    BossBar(Progress),
    /// Load this chunk; with `check`, unless it is loaded in full already (`World.isChunkGenerated` for a chunk the
    /// region files say nothing of).
    Load { chunk: Chunk, check: bool },
}

/// Where a chunk the walk reached stands.
enum Waiting {
    /// Its region's files are being read.
    Region(Chunk),
}

pub struct Task {
    pub selection: Selection,
    pub shape: Shape,
    pub iterator: ChunkIterator,
    pub owner: Option<String>,
    pub stopped: bool,
    pub cancelled: bool,
    pub continued: bool,
    prev_time: u64,
    start_time: u64,
    update_time: u64,
    finished: u64,
    samples: VecDeque<(u64, u64)>,
    pub progress: Progress,
    pub rate: RateLimiter,
    /// Loads asked for, by request, with their rate window.
    pub in_flight: HashMap<u64, (Chunk, u64)>,
    waiting: VecDeque<Waiting>,
    regions: HashMap<Chunk, Option<RegionStatus>>,
    incomplete: HashSet<Chunk>,
    reads: (Sender<(Chunk, RegionStatus)>, Receiver<(Chunk, RegionStatus)>),
    last_save: u64,
    auto_save: (u64, u64),
    pub started: bool,
    /// The walk ended; loads still in flight finish on their own.
    pub ended: bool,
    /// The config's `silent` and `updateInterval`, as of this tick.
    pub silent: bool,
    pub interval: i32,
}

impl Task {
    /// A new task, or with `count` and `time`, one continued from a saved one (`GenerationTask`'s constructors).
    pub fn new(selection: Selection, iterator: ChunkIterator, count: u64, time: u64, cancelled: bool, continued: bool) -> Task {
        let shape = Shape::of(&selection, true);
        let progress = Progress { world: selection.world.clone(), ..Progress::default() };
        let rate = RateLimiter::new(SAMPLE_INTERVAL, selection.rate_limit);
        Task {
            selection,
            shape,
            iterator,
            owner: None,
            stopped: false,
            cancelled,
            continued,
            prev_time: time,
            start_time: 0,
            update_time: 0,
            finished: count,
            samples: VecDeque::new(),
            progress,
            rate,
            in_flight: HashMap::new(),
            waiting: VecDeque::new(),
            regions: HashMap::new(),
            incomplete: HashSet::new(),
            reads: channel(),
            last_save: 0,
            auto_save: (count, time),
            started: false,
            ended: false,
            silent: false,
            interval: 1,
        }
    }

    pub fn count(&self) -> u64 {
        self.finished
    }

    /// `GenerationTask.getTotalTime`.
    pub fn total_time(&self) -> u64 {
        self.prev_time + if self.start_time > 0 { now_millis().saturating_sub(self.start_time) } else { 0 }
    }

    pub fn start(&mut self) {
        self.started = true;
        self.start_time = now_millis();
        self.last_save = self.start_time;
        self.auto_save = (self.finished, self.total_time());
    }

    pub fn stop(&mut self, cancelled: bool) {
        self.stopped = true;
        self.cancelled = cancelled;
    }

    /// Whether autosave is due, with the count and time to save (`GenerationTask.autoSave`).
    pub fn auto_save_due(&mut self) -> Option<(u64, u64)> {
        let now = now_millis();
        if now - self.last_save < AUTO_SAVE_INTERVAL {
            return None;
        }
        self.last_save = now;
        let due = self.auto_save;
        self.auto_save = (self.finished, self.total_time());
        Some(due)
    }

    fn working(&self) -> usize {
        self.in_flight.len() + self.waiting.len()
    }

    /// Advances the walk as far as free slots and the rate limit allow. `generated` is what the server already knows
    /// generated in the world; `loaded` whether a chunk is loaded in full right now; `region_dir` where its region
    /// files are, when Chunky should read them.
    pub fn step(&mut self, generated: &mut HashSet<Chunk>, force_load: bool, region_dir: Option<&std::path::Path>, data_version: i32, out: &mut Vec<Outcome>) {
        while let Ok((region, status)) = self.reads.1.try_recv() {
            for &chunk in &status.generated {
                generated.insert(chunk);
            }
            self.incomplete.extend(status.incomplete.iter().copied());
            self.regions.insert(region, Some(status));
        }
        let mut still = VecDeque::new();
        while let Some(Waiting::Region(chunk)) = self.waiting.pop_front() {
            let region = (chunk.0 >> 5, chunk.1 >> 5);
            if matches!(self.regions.get(&region), Some(Some(_))) {
                if generated.contains(&chunk) {
                    self.update(chunk, false, generated, out);
                } else {
                    out.push(Outcome::Load { chunk, check: !self.incomplete.contains(&chunk) });
                }
            } else {
                still.push_back(Waiting::Region(chunk));
            }
        }
        self.waiting = still;
        if self.stopped || self.ended {
            return;
        }
        loop {
            if self.working() >= MAX_WORKING || self.rate.delay(now_millis(), self.working()) > 0 {
                return;
            }
            let Some(chunk) = self.iterator.next() else {
                self.ended = true;
                return;
            };
            let center = (f64::from((chunk.0 << 4) + 8), f64::from((chunk.1 << 4) + 8));
            if !self.shape.is_bounding(center.0, center.1) || (!force_load && generated.contains(&chunk)) {
                self.update(chunk, false, generated, out);
                continue;
            }
            match (force_load, region_dir) {
                (false, Some(dir)) => {
                    let region = (chunk.0 >> 5, chunk.1 >> 5);
                    if !self.regions.contains_key(&region) {
                        self.regions.insert(region, None);
                        let path = dir.join(format!("r.{}.{}.mca", region.0, region.1));
                        let sender = self.reads.0.clone();
                        std::thread::Builder::new()
                            .name(format!("Chunky Region Reader - {}", self.selection.world))
                            .spawn(move || {
                                let _ = sender.send((region, region::read_status(&path, data_version)));
                            })
                            .ok();
                    }
                    self.waiting.push_back(Waiting::Region(chunk));
                }
                _ => out.push(Outcome::Load { chunk, check: !force_load }),
            }
        }
    }

    /// `GenerationTask.update`: one more chunk done, generated (`loaded`) or skipped.
    pub fn update(&mut self, chunk: Chunk, loaded: bool, generated: &mut HashSet<Chunk>, out: &mut Vec<Outcome>) {
        if self.stopped {
            return;
        }
        self.finished += 1;
        self.progress.chunk_count = self.finished;
        let total = self.iterator.total();
        self.progress.percent = 100.0 * self.finished as f32 / total as f32;
        let now = now_millis();
        if loaded {
            generated.insert(chunk);
            match self.samples.back_mut() {
                Some((time, count)) if now - *time < SAMPLE_SUB_INTERVAL => *count += 1,
                _ => {
                    self.samples.push_back((now, 1));
                    while self.samples.front().is_some_and(|(time, _)| now - time > SAMPLE_INTERVAL) {
                        self.samples.pop_front();
                    }
                }
            }
        }
        let oldest = self.samples.front().map_or(now, |(time, _)| *time);
        let left = total as i64 - self.finished as i64;
        let elapsed = (now - oldest) as f64 / 1000.0;
        if left > 0 && elapsed < 0.1 {
            return;
        }
        let count: u64 = self.samples.iter().map(|(_, count)| count).sum();
        let rate = if self.rate.limit() > 0 { self.rate.rate(now) } else if elapsed > 0.0 { count as f64 / elapsed } else { 0.0 };
        if left > 0 && rate <= 0.0 {
            return;
        }
        self.progress.rate = rate;
        let time = if left == 0 {
            self.progress.complete = true;
            ((self.prev_time + now.saturating_sub(self.start_time)) / 1000) as i64
        } else {
            (left as f64 / rate) as i64
        };
        self.progress.hours = time / 3600;
        self.progress.minutes = (time - self.progress.hours * 3600) / 60;
        self.progress.seconds = time - self.progress.hours * 3600 - self.progress.minutes * 60;
        self.progress.chunk = chunk;
        if self.progress.complete {
            out.push(Outcome::Progress(self.progress.clone()));
            out.push(Outcome::BossBar(self.progress.clone()));
        } else if (now - self.update_time) as f64 / 1000.0 > f64::from(self.interval) {
            if !self.silent {
                out.push(Outcome::Progress(self.progress.clone()));
            }
            out.push(Outcome::BossBar(self.progress.clone()));
            self.update_time = now;
        }
    }
}
