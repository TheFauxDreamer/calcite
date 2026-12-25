//! One `DhServerLevel` on a thread of its own: `ChunkUpdateQueueManager` turning chunks into LODs,
//! `DelayedDataSourceSaveCache`, `FullDataUpdaterV2`, `FullDataUpdatePropagatorV2`, the beacon beam cache, and
//! `FullDataSourceRequestHandler` answering requests from the level's database.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender as Channel, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use calcite_mod_api::{ChunkSnapshot, LogLevel, PlayerId, Remote, SavedChunk, SavedChunks};

use crate::blocks::Palette;
use crate::chunk::{Adjacent, Beam, DhChunk, active_beacons};
use crate::config::Config;
use crate::dto::{Compression, Dto, FORMAT_V1, ReadError};
use crate::protocol::{CHANNEL, Message, Payload, BeaconBeam, Refusal, SessionConfig};
use crate::repo::{self, Repo};
use crate::sender::{Limiter, Sender, next_buffer_id};
use crate::source::{self, DataSource, LEAF_DETAIL, ROOT_DETAIL, WorldCompression};
use crate::{light, pos};

/// `ChunkUpdateQueueManager.UPDATE_DEBOUNCE_NANOS`.
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(250);
/// `MAX_UPDATING_CHUNK_COUNT_PER_THREAD_AND_PLAYER`: the queues hold this many chunks for each thread and each player
/// (and one more for the server), so they cannot pile up when chunks come faster than DH builds them.
const MAX_QUEUED_PER_THREAD_AND_PLAYER: usize = 1000;
/// `MIN_MS_BETWEEN_OVERLOADED_LOG_MESSAGE`, across every level's queue.
const OVERLOAD_WARNING_EVERY: Duration = Duration::from_secs(30);
static LAST_OVERLOAD_WARNING: Mutex<Option<Instant>> = Mutex::new(None);
/// `MinecraftTextFormat.ORANGE` and `CLEAR_FORMATTING`, which DH logs as they are.
const ORANGE: &str = "\u{a7}6";
const CLEAR_FORMATTING: &str = "\u{a7}r";
/// How long `queuedChunkWrapperByChunkPos` keeps a chunk after it was last read.
const NEIGHBOUR_EXPIRY: Duration = Duration::from_secs(10);
/// `DelayedDataSourceSaveCache` and `DelayedBeaconSaveCache`'s delay, and `CLEANUP_CHECK_TIME_IN_MS`.
const SAVE_DELAY: Duration = Duration::from_millis(1000);
/// The pause after the cleanup takes timed-out entries, before it saves them.
const SAVE_PAUSE: Duration = Duration::from_millis(100);
/// `PROPAGATE_QUEUE_THREAD_DELAY_IN_MS`.
const PROPAGATE_DELAY: Duration = Duration::from_millis(250);
/// `NUMBER_OF_PARENT_UPDATE_TASKS_PER_THREAD`.
const PARENT_TASKS_PER_THREAD: usize = 10;
/// `HIGHEST_DOWNSAMPLE_DETAIL_LEVEL`.
const HIGHEST_DOWNSAMPLE_DETAIL: u8 = 6 + 6;

/// What closing a level's world generation queue logs (`WorldGenerationQueue.close`).
pub const CLOSING_GENERATION: [&str; 6] = [
    "Closing world gen queue",
    "Closing WorldGenerationQueue...",
    "Shutting down world generator thread pool...",
    "World generator thread pool shutdown with [0] incomplete tasks.",
    "Closing [DhChunkGenerator]",
    "Finished closing WorldGenerationQueue",
];

/// What a level needs to know of a player: where they are, and their session.
#[derive(Debug, Clone)]
pub struct PlayerView {
    pub level: String,
    pub position: [f64; 3],
    /// The session as constrained by the client's config, once it sent one (`isReady`).
    pub session: Option<SessionConfig>,
}

/// The players, as the server thread last saw them.
pub type Players = Arc<Mutex<HashMap<PlayerId, PlayerView>>>;

/// What the server thread hands a level.
pub enum Job {
    /// A chunk loaded or saved: `ServerApi.serverChunkLoadEvent` and `serverChunkSaveEvent`.
    Chunk(ChunkSnapshot),
    /// `FullDataSourceRequestMessage`.
    Request { player: PlayerId, request: i32, section: i64, client_timestamp: Option<i64> },
    /// `CancelMessage`.
    Cancel { player: PlayerId, request: i32 },
    /// The player left: their limiters go.
    Left(PlayerId),
    /// `/dh pregen start` in this level.
    Pregen(Arc<crate::pregen::Pregen>),
}

/// What every level shares.
pub struct Shared {
    pub palette: Palette,
    /// The config as `/dh config` leaves it.
    pub config: std::sync::RwLock<Config>,
    pub remote: Arc<dyn Remote>,
    pub sender: Arc<Sender>,
    pub players: Players,
    pub threads: usize,
    /// `PregenManager.pregenFuture`: the one pregen the world runs at a time.
    pub pregen: Mutex<Option<Arc<crate::pregen::Pregen>>>,
}

/// What a level is made with.
pub struct LevelSetup {
    pub dimension: String,
    pub level_key: String,
    pub database: PathBuf,
    pub has_sky_light: bool,
    /// The level's lowest block y and height.
    pub bounds: (i32, i32),
    /// Its saved chunks, for LODs of chunks nobody has loaded since DH came.
    pub saved: Option<Arc<dyn SavedChunks>>,
}

impl Shared {
    pub fn config(&self) -> Config {
        self.config.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

/// A running level.
pub struct LevelHandle {
    jobs: Channel<Job>,
    thread: Option<JoinHandle<()>>,
}

impl LevelHandle {
    /// Opens the level's database, `ran` hearing each update script it runs, and starts the level's thread.
    pub fn start(shared: Arc<Shared>, setup: LevelSetup, ran: &mut dyn FnMut(&str)) -> std::io::Result<LevelHandle> {
        let (jobs, receiver) = channel();
        if let Some(folder) = setup.database.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let repo = Repo::open(&setup.database, ran).map_err(std::io::Error::other)?;
        let thread = std::thread::Builder::new().name(format!("DH Level [{}]", setup.dimension)).spawn(move || {
            let dimension = setup.dimension.clone();
            let mut worker = Worker::new(shared, setup, repo);
            worker.run(&receiver, &dimension);
        })?;
        Ok(LevelHandle { jobs, thread: Some(thread) })
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// `close`: the thread stops; LODs still waiting in the save caches are dropped, as DH drops them.
    pub fn close(mut self) {
        let (closed, _) = channel();
        self.jobs = closed;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// `ChunkUpdateData`.
struct Queued {
    chunk: DhChunk,
    first_queued: Instant,
}

/// A container of `DelayedDataSourceSaveCache`.
struct Pending {
    source: DataSource,
    written: Instant,
}

/// Generation requests waiting for their section to be fully generated (`DataSourceRequestGroup`).
struct Waiting {
    player: PlayerId,
    request: i32,
}

#[derive(Default)]
struct Limiters {
    generation: Limiter,
    sync: Limiter,
}

struct Worker {
    shared: Arc<Shared>,
    level_key: String,
    repo: Repo,
    max_sky_light: u8,
    min_y: i32,
    height: i32,
    saved: Option<Arc<dyn SavedChunks>>,
    /// The chunk file errors DH has logged, once each.
    logged: HashSet<String>,
    pre_update: Vec<Queued>,
    update: Vec<Queued>,
    /// `ChunkUpdateQueueManager`'s thread, named for the level.
    queue_thread: String,
    neighbours: HashMap<(i32, i32), (DhChunk, Instant)>,
    saves: HashMap<i64, Pending>,
    /// `updatedChunkPosSetBySectionPos` and `updatedChunkHashesByChunkPos`.
    updated_chunks: HashMap<i64, HashSet<(i32, i32)>>,
    chunk_hashes: HashMap<(i32, i32), i32>,
    /// `DelayedBeaconSaveCache`: each section's chunks and their active beams.
    beacons: HashMap<i64, (HashMap<(i32, i32), HashMap<[i32; 3], Beam>>, Instant)>,
    last_cleanup: Instant,
    last_propagation: Instant,
    limiters: Arc<Mutex<HashMap<PlayerId, Limiters>>>,
    waiting: HashMap<i64, Vec<Waiting>>,
    /// The running pregen and its pending sections, with when each went pending.
    pregen: Option<(Arc<crate::pregen::Pregen>, Vec<(i64, Instant)>)>,
}

impl Worker {
    fn new(shared: Arc<Shared>, setup: LevelSetup, repo: Repo) -> Worker {
        Worker {
            shared,
            level_key: setup.level_key,
            repo,
            max_sky_light: if setup.has_sky_light { 15 } else { 0 },
            min_y: setup.bounds.0,
            height: setup.bounds.1,
            saved: setup.saved,
            logged: HashSet::new(),
            pre_update: Vec::new(),
            update: Vec::new(),
            queue_thread: format!("DH-Chunk Update Queue [{}] Thread[0]", setup.dimension),
            neighbours: HashMap::new(),
            saves: HashMap::new(),
            updated_chunks: HashMap::new(),
            chunk_hashes: HashMap::new(),
            beacons: HashMap::new(),
            last_cleanup: Instant::now(),
            last_propagation: Instant::now(),
            limiters: Arc::default(),
            waiting: HashMap::new(),
            pregen: None,
        }
    }

    fn palette(&self) -> &Palette {
        &self.shared.palette
    }

    fn compression(&self) -> Compression {
        self.shared.config().data_compression
    }

    fn world_compression(&self) -> WorldCompression {
        self.shared.config().world_compression
    }

    fn log(&self, level: LogLevel, message: &str) {
        self.shared.remote.log("DH Level", level, message);
    }

    fn run(&mut self, jobs: &Receiver<Job>, dimension: &str) {
        let started = Instant::now();
        let mut generating = false;
        let thread = format!("DH-Request Module Ticker [{dimension}] Thread[0]");
        loop {
            // `LodRequestModule`'s ticker, from half a second in: the world generation queue follows the generator plan.
            if started.elapsed() >= Duration::from_millis(500) {
                let wanted = self.shared.config().plan().generation_enabled();
                if wanted != generating {
                    generating = wanted;
                    let lines: Vec<String> = if wanted {
                        vec!["Creating world gen queue".to_owned(), "Created world gen queue".to_owned(), format!("Set world gen queue for level [{dimension}].")]
                    } else {
                        CLOSING_GENERATION.iter().map(|line| (*line).to_owned()).collect()
                    };
                    for line in lines {
                        self.shared.remote.log(&thread, LogLevel::Info, &line);
                    }
                }
            }
            match jobs.recv_timeout(Duration::from_millis(10)) {
                Ok(job) => self.handle(job),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(job) = jobs.try_recv() {
                self.handle(job);
            }
            self.process_pre_updates();
            self.dispatch_updates();
            self.drive_pregen();
            if self.last_cleanup.elapsed() >= SAVE_DELAY {
                self.last_cleanup = Instant::now();
                self.clean_up_saves();
            }
            if self.last_propagation.elapsed() >= PROPAGATE_DELAY {
                self.last_propagation = Instant::now();
                self.run_parent_updates();
                self.run_child_updates();
            }
        }
    }

    fn handle(&mut self, job: Job) {
        match job {
            Job::Chunk(snapshot) => self.queue_chunk(snapshot),
            Job::Request { player, request, section, client_timestamp } => self.request(player, request, section, client_timestamp),
            Job::Cancel { player, request } => self.cancel(player, request),
            Job::Pregen(pregen) => self.pregen = Some((pregen, Vec::new())),
            Job::Left(player) => {
                lock(&self.limiters).remove(&player);
                for waiting in self.waiting.values_mut() {
                    waiting.retain(|waiting| waiting.player != player);
                }
            }
        }
    }

    /// `PregenState.fillPendingQueue`: sections from the spiral while fewer than the thread count are pending. One that
    /// is fully generated is done at once; one that is not goes through the generation queue, or, with generation off,
    /// waits for the two-minute expiry DH's missing queue leaves it to.
    fn drive_pregen(&mut self) {
        let Some((pregen, mut pending)) = self.pregen.take() else {
            return;
        };
        let say = |shared: &Shared, text: &str| {
            if let Some(player) = pregen.source {
                shared.remote.send_message(player, &calcite_mod_api::Text::literal(text), true);
            }
        };
        if pregen.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            say(&self.shared, "Pregen is cancelled");
            *lock(&self.shared.pregen) = None;
            return;
        }
        pending.retain(|&(section, since)| {
            if since.elapsed() < Duration::from_secs(120) {
                return true;
            }
            self.shared.remote.log("DH-Pregen", LogLevel::Warn, &format!("Generation for section {} has expired!", pos::describe(section)));
            pregen.finished();
            false
        });
        let config = self.shared.config();
        while pending.len() < config.threads {
            let index = pregen.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if index > pregen.total {
                say(&self.shared, "Pregen is complete");
                *lock(&self.shared.pregen) = None;
                return;
            }
            if pregen.due_to_log(config.generation_log_interval) {
                self.shared.remote.log("DH-Pregen", LogLevel::Info, &pregen.status());
            }
            let section = pregen.section(index);
            let generated = self.get(section).is_some_and(|source| fully_generated(&source));
            if generated {
                pregen.finished();
            } else if config.plan().generation_enabled() {
                self.retrieve(section);
                pregen.finished();
            } else {
                pending.push((section, Instant::now()));
            }
        }
        self.pregen = Some((pregen, pending));
    }

    /// `SharedApi.applyChunkUpdate`: a chunk already queued is not queued again; DH reads its live chunk when it gets
    /// to it, so the newer copy replaces the queued one.
    /// `ChunkUpdateQueueManager.maxSize` on a dedicated server: per thread, and per player and the server.
    fn max_queued(&self) -> usize {
        let players = lock(&self.shared.players).len();
        MAX_QUEUED_PER_THREAD_AND_PLAYER * self.shared.config().threads.max(1) * (1 + players)
    }

    fn queued(&self) -> usize {
        self.pre_update.len() + self.update.len()
    }

    /// `addItemToQueue`, before it adds: with no slot left, the chunk queued furthest from the centre goes, which on a
    /// dedicated server stays at chunk 0, 0.
    fn make_room(&mut self, update: bool) {
        if self.queued() < self.max_queued() {
            return;
        }
        let queue = if update { &mut self.update } else { &mut self.pre_update };
        if let Some(index) = queue.iter().enumerate().max_by_key(|(_, queued)| centre_distance(&queued.chunk)).map(|(index, _)| index) {
            let dropped = queue.remove(index);
            self.neighbours.remove(&(dropped.chunk.x, dropped.chunk.z));
        }
    }

    /// `sendOverloadMessage`, after adding, when no slot is left: at most every 30 seconds, and a dedicated server always
    /// logs it.
    fn warn_if_full(&self, thread: &str) {
        let max = self.max_queued();
        if self.queued() < max {
            return;
        }
        let mut last = lock(&LAST_OVERLOAD_WARNING);
        if last.is_some_and(|last| last.elapsed() < OVERLOAD_WARNING_EVERY) {
            return;
        }
        *last = Some(Instant::now());
        let message = format!(
            "{ORANGE}Distant Horizons overloaded, too many chunks queued for LOD processing. {CLEAR_FORMATTING}\nThis may result in holes in your LODs. \nFix: move through the world slower, decrease your vanilla render distance, slow down your world pre-generator (IE Chunky), or increase the Distant Horizons' CPU thread counts. \nMax queue count [{max}] ([{MAX_QUEUED_PER_THREAD_AND_PLAYER}] per thread+players)."
        );
        self.shared.remote.log(thread, LogLevel::Warn, &message);
    }

    fn queue_chunk(&mut self, snapshot: ChunkSnapshot) {
        // `addItemToPreUpdateQueue`, which the server thread calls as the chunk loads or saves.
        self.make_room(false);
        self.queue_chunk_now(snapshot);
        self.warn_if_full("Server thread");
    }

    fn queue_chunk_now(&mut self, snapshot: ChunkSnapshot) {
        let at = (snapshot.x(), snapshot.z());
        if let Some(queued) = self.pre_update.iter_mut().chain(self.update.iter_mut()).find(|queued| (queued.chunk.x, queued.chunk.z) == at) {
            let mut fresh = DhChunk::new(snapshot);
            if queued.chunk.has_height_maps() {
                fresh.create_height_maps(&self.shared.palette);
            }
            self.neighbours.insert(at, (fresh.copy(), Instant::now()));
            queued.chunk = fresh;
            return;
        }
        let chunk = DhChunk::new(snapshot);
        self.neighbours.insert(at, (chunk.copy(), Instant::now()));
        self.pre_update.push(Queued { chunk, first_queued: Instant::now() });
    }

    /// `processQueuedChunkPreUpdate`, closest to the centre first: height maps, then the chunk goes on only if its hash
    /// changed.
    fn process_pre_updates(&mut self) {
        // Furthest first, so the closest comes off the end; the ones still waiting count against the queue's room.
        self.pre_update.sort_by_key(|queued| std::cmp::Reverse(centre_distance(&queued.chunk)));
        while let Some(mut queued) = self.pre_update.pop() {
            let palette = &self.shared.palette;
            queued.chunk.create_height_maps(palette);
            if !self.shared.config().disable_unchanged_chunk_check {
                let old = self.repo.chunk_hash(queued.chunk.x, queued.chunk.z).ok().flatten().unwrap_or(0);
                if old == queued.chunk.block_biome_hash(palette) {
                    continue;
                }
            }
            let thread = self.queue_thread.clone();
            self.make_room(true);
            self.update.push(queued);
            self.warn_if_full(&thread);
        }
    }

    /// `tryDispatchReadyChunkUpdate`, again and again: the update closest to the centre goes once it is past its
    /// debounce, and until it is, none behind it does.
    fn dispatch_updates(&mut self) {
        let now = Instant::now();
        self.neighbours.retain(|_, (_, read)| now.duration_since(*read) < NEIGHBOUR_EXPIRY);
        while let Some(index) = self.update.iter().enumerate().min_by_key(|(_, queued)| centre_distance(&queued.chunk)).map(|(index, _)| index) {
            if now.duration_since(self.update[index].first_queued) < UPDATE_DEBOUNCE {
                break;
            }
            let queued = self.update.remove(index);
            self.process_chunk_update(queued.chunk);
        }
    }

    /// `processChunkUpdate`: DH's block light, the chunk's beacons, then the chunk's LOD.
    fn process_chunk_update(&mut self, chunk: DhChunk) {
        let mut neighbours = Vec::new();
        for offset_x in -1..=1 {
            for offset_z in -1..=1 {
                if (offset_x, offset_z) == (0, 0) {
                    continue;
                }
                if let Some((neighbour, read)) = self.neighbours.get_mut(&(chunk.x + offset_x, chunk.z + offset_z)) {
                    *read = Instant::now();
                    neighbours.push(neighbour.copy());
                }
            }
        }
        let shared = Arc::clone(&self.shared);
        let palette = &shared.palette;
        let mut lit = light::bake_block_light(palette, chunk, neighbours.clone());
        let mut holder = Adjacent::new(lit.clone(), neighbours);
        let beams = active_beacons(palette, &mut holder);
        self.queue_beacons(lit.x, lit.z, beams);
        let hash = lit.block_biome_hash(palette);
        let section = source::from_chunk(palette, &lit, self.world_compression());
        self.updated_chunks.entry(section.pos).or_default().insert((lit.x, lit.z));
        self.chunk_hashes.insert((lit.x, lit.z), hash);
        // `writeToMemoryAndQueueSave`: merged into the section's container.
        let world_compression = self.world_compression();
        let pending = self.saves.entry(section.pos).or_insert_with(|| Pending { source: DataSource::empty(section.pos), written: Instant::now() });
        pending.source.update_from(&section, palette, world_compression);
        pending.written = Instant::now();
    }

    /// `DelayedBeaconSaveCache.queueBeaconBeamUpdatesForChunkPos`.
    fn queue_beacons(&mut self, chunk_x: i32, chunk_z: i32, beams: Vec<Beam>) {
        let section = pos::of_chunk(chunk_x, chunk_z);
        let (chunks, written) = self.beacons.entry(section).or_insert_with(|| (HashMap::new(), Instant::now()));
        let known = chunks.entry((chunk_x, chunk_z)).or_default();
        for beam in beams {
            known.insert(beam.pos, beam);
        }
        *written = Instant::now();
    }

    /// The cleanup pass of `AbstractDelayedSaveCache` over both caches.
    fn clean_up_saves(&mut self) {
        let now = Instant::now();
        let due: Vec<i64> = self.saves.iter().filter(|(_, pending)| now.duration_since(pending.written) >= SAVE_DELAY).map(|(&section, _)| section).collect();
        let beacon_due: Vec<i64> = self.beacons.iter().filter(|(_, (_, written))| now.duration_since(*written) >= SAVE_DELAY).map(|(&section, _)| section).collect();
        if due.is_empty() && beacon_due.is_empty() {
            return;
        }
        let saves: Vec<Pending> = due.iter().filter_map(|section| self.saves.remove(section)).collect();
        let beacons: Vec<_> = beacon_due.iter().filter_map(|section| self.beacons.remove(section)).collect();
        std::thread::sleep(SAVE_PAUSE);
        for pending in saves {
            self.save_section(pending.source);
        }
        for (chunks, _) in beacons {
            for ((chunk_x, chunk_z), beams) in chunks {
                let (min_x, min_z) = (chunk_x * 16, chunk_z * 16);
                self.update_beams_between((min_x, min_x + 15), (min_z, min_z + 15), beams.into_values().collect());
            }
        }
    }

    /// `updateBeaconBeamsBetweenBlockPos`.
    fn update_beams_between(&self, x: (i32, i32), z: (i32, i32), active: Vec<Beam>) {
        let Ok(existing) = self.repo.beams_between(x, z) else {
            return;
        };
        let active: HashMap<[i32; 3], Beam> = active.into_iter().map(|beam| (beam.pos, beam)).collect();
        let existing: HashMap<[i32; 3], Beam> = existing.into_iter().map(|beam| (beam.pos, beam)).collect();
        for at in active.keys().chain(existing.keys()).copied().collect::<HashSet<_>>() {
            if !(x.0..=x.1).contains(&at[0]) || !(z.0..=z.1).contains(&at[2]) {
                continue;
            }
            match (active.get(&at), existing.get(&at)) {
                (Some(beam), None) => {
                    let _ = self.repo.save_beam(beam);
                }
                (Some(beam), Some(old)) if beam.color != old.color => {
                    let _ = self.repo.save_beam(beam);
                }
                (None, Some(_)) => {
                    let _ = self.repo.delete_beam(at);
                }
                _ => {}
            }
        }
    }

    /// `onDataSourceSaveAsync`: the section into the database, the players who follow it, then its chunks' hashes.
    fn save_section(&mut self, mut section: DataSource) {
        self.update_data_source(&section);
        if self.shared.config().real_time_updates {
            self.send_partial_updates(&mut section);
        }
        if !self.shared.config().disable_unchanged_chunk_check
            && let Some(chunks) = self.updated_chunks.remove(&section.pos)
        {
            let hashes: Vec<((i32, i32), i32)> = chunks.into_iter().filter_map(|at| self.chunk_hashes.remove(&at).map(|hash| (at, hash))).collect();
            let _ = self.repo.in_transaction(|repo| hashes.iter().try_for_each(|&((x, z), hash)| repo.save_chunk_hash(x, z, hash)));
        }
        self.wake_waiting(section.pos);
    }

    /// `FullDataProvider.get`: the stored section, an empty one if there is none, or nothing for data DH cannot use.
    fn get(&self, section: i64) -> Option<DataSource> {
        let dto = match self.repo.get(section) {
            Ok(Some(dto)) => dto,
            Ok(None) => return Some(DataSource::empty(section)),
            Err(error) => {
                self.log(LogLevel::Warn, &format!("File read Error for pos [{}], this error message will only be logged once, error: [{error}].", pos::describe(section)));
                return None;
            }
        };
        match dto.to_source(self.palette()) {
            Ok(mut source) => {
                if dto.format == FORMAT_V1
                    && let Ok(updated) = Dto::of(&mut source, self.palette(), self.compression())
                {
                    let _ = self.repo.save(&updated);
                }
                Some(source)
            }
            Err(ReadError::Corrupted(message)) => {
                self.log(LogLevel::Warn, &format!("Corrupted data found at [{}]. Data at will be deleted so it can be re-generated to prevent issues. Future errors with this same message won't be logged. Error: [{message}].", pos::describe(section)));
                let _ = self.repo.delete(section);
                None
            }
            Err(ReadError::Format(message)) => {
                self.log(LogLevel::Warn, &format!("Incorrectly formatted data for: [{}], this error message will only be logged once, error: [{message}].", pos::describe(section)));
                None
            }
            Err(ReadError::Io(message)) => {
                self.log(LogLevel::Warn, &format!("File read Error for pos [{}], this error message will only be logged once, error: [{message}].", pos::describe(section)));
                None
            }
        }
    }

    /// `FullDataUpdaterV2.updateDataSource`: merges `input` into the stored section and saves it if anything changed.
    fn update_data_source(&self, input: &DataSource) {
        let Some(mut recipient) = self.get(input.pos) else {
            return;
        };
        if !recipient.update_from(input, self.palette(), self.world_compression()) {
            return;
        }
        if recipient.detail() == pos::SECTION_BLOCK_DETAIL_LEVEL {
            recipient.bake_sky_light(self.palette(), self.max_sky_light);
        }
        match Dto::of(&mut recipient, self.palette(), self.compression()) {
            Ok(dto) => {
                if let Err(error) = self.repo.save(&dto) {
                    self.log(LogLevel::Error, &format!("Error updating pos [{}], error: {error}", pos::describe(input.pos)));
                }
            }
            Err(error) => self.log(LogLevel::Warn, &format!("Unable to create DTO, error: [{error}].")),
        }
    }

    /// `runParentUpdates`: children marked to apply to their parent, nearest the origin first, merged into it.
    fn run_parent_updates(&self) {
        let limit = PARENT_TASKS_PER_THREAD * self.shared.threads;
        let Ok(children) = self.repo.parents_to_update((0, 0), limit) else {
            return;
        };
        let mut by_parent: Vec<(i64, Vec<i64>)> = Vec::new();
        for child in children {
            let parent = pos::parent(child);
            match by_parent.iter_mut().find(|(known, _)| *known == parent) {
                Some((_, list)) => list.push(child),
                None => by_parent.push((parent, vec![child])),
            }
        }
        for (parent_pos, children) in by_parent {
            let Some(mut parent) = self.get(parent_pos) else {
                continue;
            };
            let mut updated = false;
            for child in children {
                if let Some(child_source) = self.get(child) {
                    updated |= parent.update_from(&child_source, self.palette(), self.world_compression());
                }
                let _ = self.repo.set_apply_to_parent(child, false);
            }
            if updated {
                parent.apply_to_parent = Some(parent.detail() < ROOT_DETAIL);
                parent.regenerate_leaf = Some(false);
                parent.apply_to_children = None;
                self.update_data_source(&parent);
            }
        }
    }

    /// `runChildUpdates`: parents marked to apply to their children, down to detail 12.
    fn run_child_updates(&self) {
        let limit = PARENT_TASKS_PER_THREAD * self.shared.threads;
        let Ok(parents) = self.repo.children_to_update((0, 0), limit) else {
            return;
        };
        for parent_pos in parents {
            if pos::detail(parent_pos) >= HIGHEST_DOWNSAMPLE_DETAIL {
                let _ = self.repo.set_apply_to_children(parent_pos, false);
                continue;
            }
            let Some(parent) = self.get(parent_pos) else {
                continue;
            };
            for index in 0..4 {
                let child_pos = pos::child(parent_pos, index);
                if let Some(mut child) = self.get(child_pos)
                    && child.update_from(&parent, self.palette(), self.world_compression())
                {
                    let leaf = pos::detail(child_pos) <= LEAF_DETAIL;
                    child.apply_to_children = Some(!leaf);
                    child.regenerate_leaf = Some(leaf);
                    child.apply_to_parent = None;
                    self.update_data_source(&child);
                }
                let _ = self.repo.set_apply_to_children(parent_pos, false);
            }
        }
    }

    /// The section's beacon beams, as `BeaconBeamDTO`s go on the wire.
    fn beams(&self, section: i64) -> Vec<BeaconBeam> {
        self.repo.beams_for_section(section).unwrap_or_default().iter().map(|beam| BeaconBeam { pos: beam.pos, color: beam.argb() }).collect()
    }

    /// `new FullDataPayload`: a buffer id and the encoded section.
    fn payload(&self, source: &mut DataSource) -> Option<(i32, Arc<Vec<u8>>, Vec<BeaconBeam>)> {
        let dto = Dto::of(source, self.palette(), self.compression()).ok()?;
        Some((next_buffer_id(), Arc::new(dto.encode()), self.beams(source.pos)))
    }

    /// The real-time updates of `AbstractDhServerLevel.updateDataSourcesAsync`.
    fn send_partial_updates(&self, section: &mut DataSource) {
        let Some((buffer_id, bytes, beams)) = self.payload(section) else {
            return;
        };
        let players: Vec<(PlayerId, PlayerView)> = self.shared.players.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().map(|(id, view)| (*id, view.clone())).collect();
        for (player, view) in players {
            let Some(session) = view.session.as_ref() else {
                continue;
            };
            if view.level != self.level_key || !session.real_time_updates {
                continue;
            }
            let distance = pos::chebyshev_distance(section.pos, view.position[0] as i32, view.position[2] as i32) / 16;
            if distance <= session.real_time_update_distance {
                let then = Message::FullDataPartialUpdate { level: self.level_key.clone(), payload: Payload { buffer_id, beacon_beams: beams.clone() } };
                self.shared.sender.send(player, buffer_id, Arc::clone(&bytes), then, None);
            }
        }
    }

    fn refuse(&self, player: PlayerId, request: i32, refusal: Refusal, message: impl Into<String>) {
        let message = Message::Exception { request, refusal, message: message.into() };
        self.shared.remote.send_payload(player, CHANNEL, &message.encode());
    }

    fn respond(&self, player: PlayerId, request: i32, payload: Option<Payload>) {
        self.shared.remote.send_payload(player, CHANNEL, &Message::FullDataSourceResponse { request, payload }.encode());
    }

    /// The `FullDataSourceRequestMessage` handler of `registerNetworkHandlers`.
    fn request(&mut self, player: PlayerId, request: i32, section: i64, client_timestamp: Option<i64>) {
        let view = self.shared.players.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&player).cloned();
        let Some(view) = view else {
            return;
        };
        let config = &self.shared.config();
        let session = view.session.unwrap_or_else(|| config.session());
        let distance = pos::chebyshev_distance(section, view.position[0] as i32, view.position[2] as i32) / 16;
        match client_timestamp {
            None => {
                if distance > config.max_generation_request_distance {
                    return self.refuse(player, request, Refusal::OutOfRange, format!("Distance too large: {distance} > {}", config.max_generation_request_distance));
                }
                if !in_generation_range(section, config) {
                    return self.refuse(player, request, Refusal::OutOfRange, "Section out of allowed bounds");
                }
                if !config.saved_lods_only && !config.plan().surface_generation() && pos::detail(section) > pos::SECTION_BLOCK_DETAIL_LEVEL {
                    return self.refuse(player, request, Refusal::RequiresSplitting, "Only full chunks are supported by the server generator plan");
                }
                self.generation_request(player, request, section, &session);
            }
            Some(timestamp) => {
                if distance > config.max_sync_on_load_distance {
                    return self.refuse(player, request, Refusal::OutOfRange, format!("Distance too large: {distance} > {}", config.max_sync_on_load_distance));
                }
                self.sync_request(player, request, section, timestamp, &session);
            }
        }
    }

    /// `queueLodSyncForRequestMessage`.
    fn sync_request(&mut self, player: PlayerId, request: i32, section: i64, client_timestamp: i64, session: &SessionConfig) {
        if !session.synchronize_on_load {
            return self.refuse(player, request, Refusal::Rejected, "Operation is disabled in config.");
        }
        let limit = self.shared.config().sync_on_load_rate_limit;
        if !lock(&self.limiters).entry(player).or_default().sync.try_acquire(limit) {
            return self.refuse(player, request, Refusal::RateLimited, format!("Sync on login rate limit: {}", session.sync_on_load_rate_limit));
        }
        let server_timestamp = self.repo.timestamp(section).ok().flatten();
        if server_timestamp.is_none_or(|stored| stored <= client_timestamp) {
            self.release(player, false);
            return self.respond(player, request, None);
        }
        let Some(mut source) = self.get(section) else {
            return;
        };
        self.send_section(player, request, &mut source, false);
    }

    /// `queueWorldGenForRequestMessage`, with saved LODs only: generating missing terrain is out of this port's
    /// scope, so a section that is not fully generated waits for players to load its chunks.
    fn generation_request(&mut self, player: PlayerId, request: i32, section: i64, session: &SessionConfig) {
        let config = &self.shared.config();
        if !config.plan().generation_enabled() {
            return self.refuse(player, request, Refusal::Rejected, "Operation is disabled in config.");
        }
        let limit = config.generation_request_rate_limit;
        if !lock(&self.limiters).entry(player).or_default().generation.try_acquire(limit) {
            return self.refuse(player, request, Refusal::RateLimited, format!("Full data request rate limit: {}", session.generation_request_rate_limit));
        }
        let Some(mut source) = self.get(section) else {
            return;
        };
        if self.shared.config().saved_lods_only {
            if source.is_empty {
                source.fill_with_air(self.palette(), self.height, self.world_compression());
            }
            return self.send_section(player, request, &mut source, true);
        }
        if fully_generated(&source) {
            return self.send_section(player, request, &mut source, true);
        }
        if pos::detail(section) > pos::SECTION_BLOCK_DETAIL_LEVEL {
            self.release(player, true);
            return self.refuse(player, request, Refusal::RequiresSplitting, "Section requires splitting");
        }
        self.waiting.entry(section).or_default().push(Waiting { player, request });
        self.retrieve(section);
    }

    /// A world generation task as `DhChunkGenerator` runs it in `PRE_EXISTING_ONLY` mode, which is how Calcite runs
    /// every mode: the section's 4 by 4 chunks as saved, DH's block light and beacons among them, their LODs merged
    /// into the stored section and their hashes kept; then the requests waiting on it are answered with what there is.
    fn retrieve(&mut self, section: i64) {
        let (min_x, min_z) = (pos::min_block_x(section) >> 4, pos::min_block_z(section) >> 4);
        let wide = pos::CHUNKS_WIDE;
        // The event's chunks in `ArrayGridList` order (z, then x): as saved, or, where there is no usable save, the
        // biome steps on an empty proto chunk. Around them, DH's region border: always empty proto chunks given
        // biomes, whatever is saved there, which light passes through and beacon bases never stand on.
        let mut chunks: Vec<DhChunk> = Vec::new();
        let saved = self.saved.clone();
        for chunk_z in min_z - 1..min_z + wide + 1 {
            for chunk_x in min_x - 1..min_x + wide + 1 {
                let inside = (min_x..min_x + wide).contains(&chunk_x) && (min_z..min_z + wide).contains(&chunk_z);
                let read = match (&saved, inside) {
                    (Some(saved), true) => match saved.read(chunk_x, chunk_z) {
                        Ok(Some(stored)) => self.from_saved(stored, chunk_x, chunk_z),
                        Ok(None) => None,
                        Err(error) => {
                            self.log(LogLevel::Warn, &format!("Couldn't load or make chunk [[{chunk_x}, {chunk_z}]]. Error: [{error}]."));
                            None
                        }
                    },
                    _ => None,
                };
                let chunk = read.or_else(|| saved.as_ref().and_then(|saved| saved.biomes_only(chunk_x, chunk_z)).map(DhChunk::new));
                chunks.extend(chunk);
            }
        }
        let event: Vec<usize> = (0..chunks.len()).filter(|&index| (min_x..min_x + wide).contains(&chunks[index].x) && (min_z..min_z + wide).contains(&chunks[index].z)).collect();
        let shared = Arc::clone(&self.shared);
        let palette = &shared.palette;
        for &index in &event {
            chunks[index].create_height_maps(palette);
            light::bake_among(palette, &mut chunks, index);
        }
        // DH bakes every chunk of the region on the same wrappers, and each bake first sets the light sources of the
        // chunks around it to their emission; every chunk has a neighbour baked after it, so its sources end at that.
        for &index in &event {
            let (chunk_x, chunk_z) = (chunks[index].x, chunks[index].z);
            let sources = chunks[index].light_sources().to_vec();
            for [x, y, z] in sources {
                let (rel_x, rel_z) = ((x - chunk_x * 16) as usize, (z - chunk_z * 16) as usize);
                let emission = palette.block(chunks[index].block(palette, rel_x, y, rel_z)).light_emission;
                chunks[index].block_light.set(rel_x, y, rel_z, emission);
            }
        }
        for &index in &event {
            let center = chunks[index].clone();
            let neighbours: Vec<DhChunk> = chunks.iter().enumerate().filter(|(other, _)| *other != index).map(|(_, chunk)| chunk.clone()).collect();
            let beams = active_beacons(palette, &mut Adjacent::new(center, neighbours));
            if !beams.is_empty() {
                self.queue_beacons(chunks[index].x, chunks[index].z, beams);
            }
        }
        let mut chunks: Vec<DhChunk> = event.iter().map(|&index| chunks[index].clone()).collect();
        let world_compression = self.world_compression();
        let mut result = DataSource::empty(section);
        result.apply_to_children = Some(pos::detail(section) > pos::SECTION_BLOCK_DETAIL_LEVEL);
        result.apply_to_parent = Some(pos::detail(section) < ROOT_DETAIL);
        let mut hashes = Vec::new();
        for chunk in &mut chunks {
            result.update_from(&source::from_chunk(palette, chunk, world_compression), palette, world_compression);
            hashes.push(((chunk.x, chunk.z), chunk.block_biome_hash(palette)));
        }
        if !self.shared.config().disable_unchanged_chunk_check {
            let _ = self.repo.in_transaction(|repo| hashes.iter().try_for_each(|&((x, z), hash)| repo.save_chunk_hash(x, z, hash)));
        }
        self.update_data_source(&result);
        // `onWorldGenTaskComplete`: the task is done, so the waiting requests get what the section holds.
        let Some(waiting) = self.waiting.remove(&section) else {
            return;
        };
        let Some(mut source) = self.get(section) else {
            return;
        };
        let Some((buffer_id, bytes, beams)) = self.payload(&mut source) else {
            return;
        };
        for Waiting { player, request } in waiting {
            let then = Message::FullDataSourceResponse { request, payload: Some(Payload { buffer_id, beacon_beams: beams.clone() }) };
            self.shared.sender.send(player, buffer_id, Arc::clone(&bytes), then, Some(self.releaser(player, true)));
        }
    }

    /// `ChunkCompoundTagParser.createFromTag`: a chunk with blocks, in its place; `None` for what DH turns into an empty
    /// proto chunk.
    fn from_saved(&mut self, stored: SavedChunk, chunk_x: i32, chunk_z: i32) -> Option<DhChunk> {
        if stored.stored_pos != (chunk_x, chunk_z) {
            if stored.stored_pos == (0, 0) {
                if self.logged.insert("zero chunk pos".to_owned()) {
                    self.log(
                        LogLevel::Warn,
                        &format!(
                            "Chunk file at [[{chunk_x}, {chunk_z}]] doesn't have a chunk pos. \nThis might happen if the world was created using an external program. \nDH will attempt to parse the chunk anyway and won't log this message again.\nIf issues arise please try optimizing your world to fix this issue. \nWorld optimization can be done from the singleplayer world selection screen. "
                        ),
                    );
                }
            } else {
                let (stored_x, stored_z) = stored.stored_pos;
                self.log(
                    LogLevel::Error,
                    &format!(
                        "Chunk file at [[{chunk_x}, {chunk_z}]] is in the wrong location. \nPlease try optimizing your world to fix this issue. \nWorld optimization can be done from the singleplayer world selection screen. \n(Expected pos: [[{chunk_x}, {chunk_z}]], actual [[{stored_x}, {stored_z}]]) "
                    ),
                );
                return None;
            }
        }
        if !stored.has_block_states {
            return None;
        }
        let mut chunk = DhChunk::new(stored.chunk);
        let palette = &self.shared.palette;
        chunk.create_height_maps(palette);
        let has_blocks = (0..16).any(|x| (0..16).any(|z| chunk.light_blocking_height(x, z).max(chunk.solid_height(x, z)) != self.min_y));
        has_blocks.then_some(chunk)
    }

    /// A saved section may now answer the generation requests waiting on it (`onWorldGenTaskComplete`).
    fn wake_waiting(&mut self, section: i64) {
        let Some(waiting) = self.waiting.remove(&section) else {
            return;
        };
        let Some(mut source) = self.get(section) else {
            self.waiting.insert(section, waiting);
            return;
        };
        if !fully_generated(&source) {
            self.waiting.insert(section, waiting);
            return;
        }
        let Some((buffer_id, bytes, beams)) = self.payload(&mut source) else {
            return;
        };
        for Waiting { player, request } in waiting {
            let then = Message::FullDataSourceResponse { request, payload: Some(Payload { buffer_id, beacon_beams: beams.clone() }) };
            self.shared.sender.send(player, buffer_id, Arc::clone(&bytes), then, Some(self.releaser(player, true)));
        }
    }

    /// The payload, sent in splits, then the response; the limiter's permit comes back when the sending is queued.
    fn send_section(&mut self, player: PlayerId, request: i32, source: &mut DataSource, generation: bool) {
        let Some((buffer_id, bytes, beams)) = self.payload(source) else {
            return;
        };
        let then = Message::FullDataSourceResponse { request, payload: Some(Payload { buffer_id, beacon_beams: beams }) };
        self.shared.sender.send(player, buffer_id, bytes, then, Some(self.releaser(player, generation)));
    }

    fn release(&mut self, player: PlayerId, generation: bool) {
        release(&self.limiters, player, generation);
    }

    /// Gives the permit back once the sender has sent the response.
    fn releaser(&self, player: PlayerId, generation: bool) -> crate::sender::Done {
        let limiters = Arc::clone(&self.limiters);
        Box::new(move || release(&limiters, player, generation))
    }

    /// `cancelRequest`: a generation request still waiting is dropped.
    fn cancel(&mut self, player: PlayerId, request: i32) {
        let mut released = false;
        for waiting in self.waiting.values_mut() {
            let before = waiting.len();
            waiting.retain(|waiting| (waiting.player, waiting.request) != (player, request));
            released |= waiting.len() != before;
        }
        self.waiting.retain(|_, waiting| !waiting.is_empty());
        if released {
            self.release(player, true);
        }
    }
}

/// `ChunkPosQueue.squaredDistanceToCenter`, the centre at chunk 0, 0 on a dedicated server.
fn centre_distance(chunk: &DhChunk) -> i64 {
    i64::from(chunk.x) * i64::from(chunk.x) + i64::from(chunk.z) * i64::from(chunk.z)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn release(limiters: &Mutex<HashMap<PlayerId, Limiters>>, player: PlayerId, generation: bool) {
    if let Some(limiters) = lock(limiters).get_mut(&player) {
        if generation { limiters.generation.release() } else { limiters.sync.release() }
    }
}

/// `WorldGenUtil.isPosInWorldGenRange`.
fn in_generation_range(section: i64, config: &Config) -> bool {
    if config.generation_max_chunk_radius <= 0 {
        return true;
    }
    let (center_x, center_z) = (config.generation_center_chunk_x * 16 + 8, config.generation_center_chunk_z * 16 + 8);
    pos::chebyshev_distance(section, center_x, center_z) <= config.generation_max_chunk_radius.saturating_mul(16)
}

/// `generationStepsAreFullyGenerated` without regeneration: no column empty or only down-sampled.
fn fully_generated(source: &DataSource) -> bool {
    !source.gen_steps.iter().any(|&value| value == source::step::EMPTY || value == source::step::DOWN_SAMPLED)
}

/// When this level's database file lives in `folder`.
pub fn database_in(folder: &std::path::Path) -> PathBuf {
    folder.join(repo::FILE)
}
