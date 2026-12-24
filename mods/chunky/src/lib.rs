//! Chunky 1.5.123 (`chunky`), rewritten for Calcite: pre-generates the chunks of a selection, then trims the rest if
//! asked. The `/chunky` command, its messages in Chunky's own languages, `config/chunky/config.json`, saved tasks in
//! `config/chunky/tasks/`, `tasks.log`, the progress boss bar and pausing while players are on are the original's.
//!
//! Chunks load through the server's own chunk system with a ticket of their own, as Chunky's do on Fabric, so they
//! generate and save exactly as a player's would. Region files are read for chunks generated already, and written
//! directly by a trim, which asks for a restart as the original does.
//!
//! Not here: the `border` commands, which need the ChunkyBorder mod; the API other mods may call.

mod config;
mod hilbert;
mod input;
mod iterator;
mod lang;
mod map;
mod rate;
mod region;
mod selection;
mod shape;
mod task;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use calcite_mod_api::{
    ArgType, BossBar, BossBarColor, ChunkLoaded, CommandContext, CommandResult, Ctx, LevelId, LogLevel, Mod, Node, PlayerId, PlayerInfo, Registrar, SuggestionRequest, Suggested, Text, argument, literal,
};

use config::{Config, Paths};
use iterator::{Chunk, ChunkIterator};
use lang::Lang;
use selection::{Pattern, Selection};
use task::{Outcome, Task};

/// The permission the command needs, with the operator level that stands in for it.
/// The signal for `GenerationProgressEvent`, with [`task::Progress::signal_args`]: what `ChunkyAPI.onGenerationProgress`
/// listeners hear, such as Distant Horizons' Chunky support.
pub const GENERATION_PROGRESS: &str = "chunky:generation_progress";
const COMMAND_PERMISSION: &str = "chunky.command";
const BOSS_BAR_PERMISSION: &str = "chunky.progress.bossbar";
const GAMEMASTERS: u8 = 2;
/// How long a pending action waits for `/chunky confirm`.
const PENDING_MILLIS: u64 = 60_000;
/// `PlayerPauseTask.INTERVAL`.
const PAUSE_CHECK_MILLIS: u64 = 3000;
/// `HelpCommand.helpCommands`, without `border`, which needs ChunkyBorder.
const HELP: [&str; 19] = [
    "start", "pause", "continue", "cancel", "world", "worldborder", "center", "spawn", "radius", "corners", "shape", "pattern", "silent", "quiet", "limit", "trim", "selection",
    "progress", "reload",
];
/// The subcommands, as `Chunky.loadCommands` registers them.
const COMMANDS: [&str; 22] = [
    "cancel", "center", "confirm", "continue", "corners", "debug", "help", "limit", "pattern", "pause", "progress", "quiet", "radius", "reload", "selection", "shape", "silent", "spawn",
    "start", "trim", "worldborder", "world",
];

/// Who ran a command, to answer later. A player sender belongs to one session, as Fabric's wraps one `ServerPlayer`:
/// once that player leaves, what is said to it goes nowhere, even after they rejoin.
#[derive(Debug, Clone, PartialEq)]
enum Sender {
    Player(PlayerId, String, u64),
    Console,
}

impl Sender {
    fn name(&self) -> &str {
        match self {
            Sender::Player(_, name, _) => name,
            Sender::Console => "Server",
        }
    }
}

/// An action waiting for `/chunky confirm` (`PendingAction`).
enum Pending {
    Cancel(Option<String>),
    Start(Vec<Selection>),
    Trim { selection: Selection, inside: bool, filters: Vec<Filter> },
}

/// A trim filter (`InhabitedTimeFilter`, `UnmodifiedFilter`).
#[derive(Debug, Clone, PartialEq)]
enum Filter {
    Inhabited { min: i64, max: i64 },
    Unmodified { amount: f64, unit: char, cutoff: i64 },
}

pub struct Chunky {
    paths: Paths,
    config: Config,
    lang: Lang,
    limit: f64,
    started: bool,
    selection: Selection,
    /// Running generation tasks, by world.
    tasks: Vec<Task>,
    /// Tasks whose walk ended, with loads still in flight.
    finishing: Vec<Task>,
    saved: HashMap<String, HashMap<String, String>>,
    pending: HashMap<String, (Pending, Sender, u64)>,
    /// `RegionCache`: chunks known generated, by world.
    generated: HashMap<String, HashSet<Chunk>>,
    /// Chunk loads in flight, by request, with their world.
    requests: HashMap<u64, String>,
    /// Each world's progress boss bar.
    bars: HashMap<String, u128>,
    debug_errors: bool,
    paused_for_players: HashSet<String>,
    next_pause_check: u64,
    /// How many times each player has left: a sender's session number.
    sessions: HashMap<PlayerId, u64>,
    /// Generation maps being drawn, with who asked and the world: the file written and what it found, or the error.
    maps: Vec<(Sender, String, std::sync::mpsc::Receiver<Result<(String, map::Counts), String>>)>,
    /// Trims running on their own threads.
    trims: Vec<TrimJob>,
}

/// A trim at work (`TrimCommand.Task`), on a thread of its own as on Chunky's scheduler.
struct TrimJob {
    world: String,
    sender: Sender,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Whether `/chunky cancel` sees it: a cancelled trim leaves Chunky's trim tasks at once, and reports when its
    /// region is done.
    listed: bool,
    events: std::sync::mpsc::Receiver<TrimEvent>,
    /// When progress was last printed.
    last_update: u64,
}

enum TrimEvent {
    /// A region checked: how many so far, of how many, and when.
    Region { done: usize, total: usize, at: u64 },
    Done { deleted: usize, millis: u64 },
}

impl Default for Chunky {
    fn default() -> Chunky {
        // Fabric Loader's game folder is `.`, which shows in the paths Chunky prints.
        Chunky::at(PathBuf::from("."))
    }
}

/// What a command answers with: the sender, and while the command runs, its context.
struct Answer<'c> {
    sender: Sender,
    context: Option<&'c mut CommandContext>,
}

impl Chunky {
    /// Keeps its files under `root` instead of the server's folder.
    pub fn at(root: PathBuf) -> Chunky {
        let paths = Paths::under(&root);
        Chunky {
            paths,
            config: Config::default(),
            lang: Lang::new("en"),
            limit: f64::MAX,
            started: false,
            selection: Selection::new(LevelId::OVERWORLD),
            tasks: Vec::new(),
            finishing: Vec::new(),
            saved: HashMap::new(),
            pending: HashMap::new(),
            generated: HashMap::new(),
            requests: HashMap::new(),
            bars: HashMap::new(),
            debug_errors: false,
            paused_for_players: HashSet::new(),
            next_pause_check: 0,
            sessions: HashMap::new(),
            maps: Vec::new(),
            trims: Vec::new(),
        }
    }

    fn text(&self, key: &str, prefixed: bool, args: &[String]) -> String {
        self.lang.translate(key, prefixed, args)
    }

    /// `Sender.sendMessage`: players get `&` codes as colours, everyone else plain text.
    fn say(&self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, key: &str, prefixed: bool, args: &[String]) {
        let message = self.text(key, prefixed, args);
        self.tell(ctx, answer, &message);
    }

    fn tell(&self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, message: &str) {
        match (&answer.sender, answer.context.as_deref_mut()) {
            (Sender::Player(id, _, session), _) => {
                if self.sessions.get(id).copied().unwrap_or(0) == *session {
                    ctx.send_message(*id, &Text::literal(lang::colored(message)));
                }
            }
            (Sender::Console, Some(context)) => context.reply(Text::literal(lang::stripped(message))),
            (Sender::Console, None) => ctx.log(LogLevel::Info, &lang::stripped(message)),
        }
    }

    fn console(&self, ctx: &mut Ctx<'_, Chunky>, key: &str, args: &[String]) {
        ctx.log(LogLevel::Info, &lang::stripped(&self.text(key, true, args)));
    }

    /// `MinecraftServer.getAllLevels`: the overworld, then the others as `createLevels` walks the level stems, a
    /// `HashMap` keyed by identity hashes. That order changes with the mods loaded (the Fabric server with Chunky
    /// alone put the End before the Nether, with the server's other mods after it), so the server's own order stands in.
    fn worlds(ctx: &Ctx<'_, Chunky>) -> Vec<String> {
        ctx.levels().into_iter().map(|level| level.0).collect()
    }

    /// `FabricServer.getWorld`: an identifier, or a dimension's path.
    fn world(ctx: &Ctx<'_, Chunky>, name: &str) -> Option<String> {
        if name.is_empty() {
            return None;
        }
        let worlds = Chunky::worlds(ctx);
        let parsed = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
        let valid = parsed.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/' | b':')) && parsed.matches(':').count() == 1;
        if valid && let Some(found) = worlds.iter().find(|world| **world == parsed) {
            return Some(found.clone());
        }
        worlds.into_iter().find(|world| world.split_once(':').is_some_and(|(_, path)| path == name))
    }

    fn world_names(ctx: &Ctx<'_, Chunky>) -> String {
        input::worlds(&Chunky::worlds(ctx))
    }

    // Tasks and their files.

    fn task(&self, world: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.selection.world == world)
    }

    fn task_mut(&mut self, world: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.selection.world == world)
    }

    /// The running tasks' worlds in the order the original's `ConcurrentHashMap` iterates them.
    fn task_worlds(&self) -> Vec<String> {
        let names: Vec<&str> = self.tasks.iter().map(|task| task.selection.world.as_str()).collect();
        let hashes: Vec<i32> = names.iter().map(|name| calcite_java::string_hash(name)).collect();
        calcite_java::hash_map_order(&hashes).into_iter().map(|index| names[index].to_owned()).collect()
    }

    fn iterator(&self, selection: &Selection, count: u64) -> ChunkIterator {
        ChunkIterator::new(selection, count, &self.paths.dir, &self.paths.dir)
    }

    /// `TaskLoader.loadTask`.
    fn load_task(&self, ctx: &Ctx<'_, Chunky>, world: &str) -> Option<Task> {
        let saved = self.saved.get(world).or_else(|| self.saved.iter().find(|(name, _)| Chunky::world(ctx, name).as_deref() == Some(world)).map(|(_, task)| task))?;
        let get = |key: &str| saved.get(key).map(String::as_str);
        let cancelled = get("cancelled").filter(|text| !text.is_empty()).is_some_and(|text| text.eq_ignore_ascii_case("true"));
        let mut selection = Selection::new(world);
        selection.center_x = get("center-x").and_then(input::double).unwrap_or(0.0);
        selection.center_z = get("center-z").and_then(input::double).unwrap_or(0.0);
        selection.radius_x = get("radius").and_then(input::double).unwrap_or(selection::DEFAULT_RADIUS);
        selection.radius_z = get("radius-z").and_then(input::double).unwrap_or(selection.radius_x);
        selection.pattern = Pattern { kind: get("pattern").unwrap_or("region").to_owned(), value: get("csv").map(str::to_owned) };
        selection.shape = get("shape").unwrap_or("square").to_owned();
        selection.rate_limit = get("rate-limit").and_then(input::integer).unwrap_or(0);
        let chunks = get("chunks").and_then(input::long).unwrap_or(0).max(0) as u64;
        let time = get("time").and_then(input::long).unwrap_or(0).max(0) as u64;
        let iterator = self.iterator(&selection, chunks);
        let mut task = Task::new(selection, iterator, chunks, time, cancelled, true);
        task.owner = get("owner").map(str::to_owned);
        Some(task)
    }

    fn load_tasks(&self, ctx: &Ctx<'_, Chunky>) -> Vec<Task> {
        Chunky::worlds(ctx).iter().filter_map(|world| self.load_task(ctx, world)).collect()
    }

    /// `TaskLoader.saveTask`.
    fn save_task(&mut self, task: &Task, count: u64, time: u64) {
        let world = task.selection.world.clone();
        let mut properties = self.saved.get(&world).cloned().unwrap_or_default();
        properties.insert("world".to_owned(), world.clone());
        if let Some(owner) = &task.owner {
            properties.insert("owner".to_owned(), owner.clone());
        }
        properties.insert("cancelled".to_owned(), task.cancelled.to_string());
        properties.insert("center-x".to_owned(), calcite_java::double_to_string(task.selection.center_x));
        properties.insert("center-z".to_owned(), calcite_java::double_to_string(task.selection.center_z));
        properties.insert("radius".to_owned(), calcite_java::double_to_string(task.selection.radius_x));
        let shape = task.shape.name();
        if shape == "rectangle" || shape == "ellipse" {
            properties.insert("radius-z".to_owned(), calcite_java::double_to_string(task.selection.radius_z));
        }
        let pattern = Pattern::parse(&task.iterator.name());
        properties.insert("pattern".to_owned(), pattern.kind.clone());
        if pattern.kind == "csv"
            && let Some(file) = &pattern.value
        {
            properties.insert("csv".to_owned(), file.clone());
        }
        properties.insert("shape".to_owned(), shape.to_owned());
        properties.insert("rate-limit".to_owned(), task.rate.limit().to_string());
        properties.insert("chunks".to_owned(), count.to_string());
        properties.insert("time".to_owned(), time.to_string());
        config::write_task(&self.paths.tasks(), &world, &properties);
        self.saved.insert(world, properties);
    }

    /// `TaskLogger`'s line for a task.
    fn log_line(event: &str, task: &Task, ended: Option<u64>) -> String {
        let number = |value: f64| if value == value.round_ties_even() && value.is_finite() { (value as i64).to_string() } else { calcite_java::double_to_string(value) };
        let mut line = format!("{event} world={}", task.selection.world);
        if let Some(owner) = &task.owner {
            line.push_str(&format!(" owner={owner}"));
        }
        line.push_str(&format!(" center-x={} center-z={} radius={}", number(task.selection.center_x), number(task.selection.center_z), number(task.selection.radius_x)));
        let shape = &task.selection.shape;
        if shape == "rectangle" || shape == "ellipse" {
            line.push_str(&format!(" radius-z={}", number(task.selection.radius_z)));
        }
        line.push_str(&format!(" shape={shape}"));
        let pattern = Pattern::parse(&task.iterator.name());
        line.push_str(&format!(" pattern={}", pattern.kind));
        if let Some(file) = pattern.value {
            line.push_str(&format!(" csv={file}"));
        }
        if let Some(chunks) = ended {
            let seconds = task.total_time() / 1000;
            line.push_str(&format!(" chunks={chunks} time={}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60));
        }
        line
    }

    /// Starts a task's walk (`GenerationTask.run`'s beginning).
    fn begin(&mut self, ctx: &mut Ctx<'_, Chunky>, mut task: Task) {
        let event = if task.continued { "continued" } else { "started" };
        config::log_task(&self.paths.dir, &Chunky::log_line(event, &task, None));
        if task.selection.pattern.kind == "world" {
            let level = LevelId(task.selection.world.clone());
            let found = ctx.level_dir(&level).and_then(|dir| iterator::world_chunks(&task.selection, &dir.join("region"), &self.paths.dir, self.config.force_load_existing()));
            match found {
                Some((chunks, name)) => {
                    let total = chunks.len() as u64;
                    task.iterator = ChunkIterator::Queue { chunks, total, name };
                }
                None => task.stop(true),
            }
        }
        task.start();
        self.tasks.push(task);
    }

    /// The end of `GenerationTask.run`: the task leaves the running ones, is saved, and its boss bar goes.
    fn end(&mut self, ctx: &mut Ctx<'_, Chunky>, index: usize) {
        let mut task = self.tasks.remove(index);
        let reason = if task.stopped {
            self.console(ctx, "task_stopped", &[task.selection.world.clone()]);
            if task.cancelled { "cancelled" } else { "paused" }
        } else {
            task.cancelled = true;
            "completed"
        };
        let (count, time) = (task.count(), task.total_time());
        self.save_task(&task, count, time);
        if let Some(bar) = self.bars.remove(&task.selection.world) {
            ctx.remove_boss_bar(bar);
        }
        let chunks = if reason == "completed" { task.iterator.total() } else { task.count() };
        config::log_task(&self.paths.dir, &Chunky::log_line(reason, &task, Some(chunks)));
        if !task.in_flight.is_empty() {
            self.finishing.push(task);
        }
    }

    /// Every tick: each task walks on, and what it wants done is done.
    fn tick(&mut self, ctx: &mut Ctx<'_, Chunky>) {
        self.finish_maps(ctx);
        self.follow_trims(ctx);
        let mut index = 0;
        while index < self.tasks.len() {
            let world = self.tasks[index].selection.world.clone();
            let level = LevelId(world.clone());
            let region_dir = ctx.level_dir(&level).map(|dir| dir.join("region")).filter(|dir| dir.exists());
            let force = self.config.force_load_existing();
            let data_version = ctx.data_version();
            let mut outcomes = Vec::new();
            {
                let generated = self.generated.entry(world.clone()).or_default();
                let task = &mut self.tasks[index];
                task.silent = self.config.silent();
                task.interval = self.config.update_interval();
                task.step(generated, force, if force { None } else { region_dir.as_deref() }, data_version, &mut outcomes);
            }
            if let Some((count, time)) = self.tasks[index].auto_save_due() {
                let task = self.tasks.remove(index);
                self.save_task(&task, count, time);
                self.tasks.insert(index, task);
            }
            self.carry_out(ctx, &world, outcomes);
            let Some(task) = self.tasks.get(index) else {
                continue;
            };
            if task.stopped || task.ended {
                self.end(ctx, index);
            } else {
                index += 1;
            }
        }
        self.check_players(ctx);
    }

    /// Carries out what a task asked for.
    fn carry_out(&mut self, ctx: &mut Ctx<'_, Chunky>, world: &str, outcomes: Vec<Outcome>) {
        for outcome in outcomes {
            match outcome {
                Outcome::Load { chunk, check, window } => {
                    let level = LevelId(world.to_owned());
                    if check && ctx.chunk_loaded(&level, chunk.0, chunk.1) {
                        // `isChunkGenerated` says yes: done at once, and counted like any chunk it loaded.
                        if let Some(task) = self.task_or_finishing(world) {
                            task.rate.release(task::now_millis(), window);
                        }
                        self.chunk_done(ctx, world, None, chunk, true);
                        continue;
                    }
                    if let Some(request) = ctx.load_chunk(&level, chunk.0, chunk.1) {
                        self.requests.insert(request, world.to_owned());
                        if let Some(task) = self.task_or_finishing(world) {
                            task.in_flight.insert(request, (chunk, window));
                        }
                    }
                }
                Outcome::Progress(progress) => {
                    let (key, args) = progress.message();
                    self.console(ctx, key, &args);
                    if progress.complete
                        && let Some(owner) = self.task_or_finishing(world).and_then(|task| task.owner.clone())
                        && let Some(player) = ctx.player_by_name(&owner)
                    {
                        let message = self.text(key, true, &args);
                        ctx.send_message(player.id, &Text::literal(lang::colored(&message)));
                    }
                }
                Outcome::BossBar(progress) => self.boss_bar(ctx, world, &progress),
                Outcome::Generated(progress) => ctx.signal(GENERATION_PROGRESS, progress.signal_args()),
            }
        }
    }

    fn task_or_finishing(&mut self, world: &str) -> Option<&mut Task> {
        if let Some(index) = self.tasks.iter().position(|task| task.selection.world == world) {
            return self.tasks.get_mut(index);
        }
        self.finishing.iter_mut().find(|task| task.selection.world == world)
    }

    /// A chunk the task asked for is done: `update`, from the future's `whenComplete`.
    fn chunk_done(&mut self, ctx: &mut Ctx<'_, Chunky>, world: &str, request: Option<u64>, chunk: Chunk, loaded: bool) {
        let mut outcomes = Vec::new();
        {
            let generated = self.generated.entry(world.to_owned()).or_default();
            let task = if let Some(task) = self.tasks.iter_mut().find(|task| task.selection.world == world) {
                Some(task)
            } else {
                self.finishing.iter_mut().find(|task| task.selection.world == world)
            };
            let Some(task) = task else {
                return;
            };
            if let Some(request) = request
                && let Some((_, window)) = task.in_flight.remove(&request)
            {
                task.rate.release(task::now_millis(), window);
            }
            task.update(chunk, loaded, generated, &mut outcomes);
        }
        self.finishing.retain(|task| !task.in_flight.is_empty() && !task.progress.complete);
        self.carry_out(ctx, world, outcomes);
    }

    /// Prints the trims' progress on the console, and answers for those that are done.
    fn follow_trims(&mut self, ctx: &mut Ctx<'_, Chunky>) {
        let mut index = 0;
        while index < self.trims.len() {
            let mut done = None;
            while let Ok(event) = self.trims[index].events.try_recv() {
                match event {
                    TrimEvent::Region { done, total, at } => {
                        let job = &self.trims[index];
                        let cancelled = job.cancelled.load(std::sync::atomic::Ordering::Relaxed);
                        let due = (at.saturating_sub(job.last_update)) as f64 / 1000.0 > f64::from(self.config.update_interval()) || done == total;
                        if !cancelled && !self.config.silent() && due {
                            let percent = input::fixed(f64::from(100.0 * done as f32 / total as f32), 2);
                            self.console(ctx, "task_trim_update", &[job.world.clone(), done.to_string(), percent]);
                            self.trims[index].last_update = at;
                        }
                    }
                    TrimEvent::Done { deleted, millis } => done = Some((deleted, millis)),
                }
            }
            let Some((deleted, millis)) = done else {
                index += 1;
                continue;
            };
            let job = self.trims.remove(index);
            let mut answer = Answer { sender: job.sender, context: None };
            let seconds = input::fixed(f64::from(millis as f32 / 1000.0), 3);
            self.say(ctx, &mut answer, "task_trim", true, &[deleted.to_string(), job.world, seconds]);
        }
    }

    /// Answers for the generation maps that are done, as `DebugCommand`'s task does once it has written one.
    fn finish_maps(&mut self, ctx: &mut Ctx<'_, Chunky>) {
        let mut index = 0;
        while index < self.maps.len() {
            let drawn = match self.maps[index].2.try_recv() {
                Ok(drawn) => drawn,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    index += 1;
                    continue;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Interrupted".to_owned()),
            };
            let (sender, world, _) = self.maps.remove(index);
            let mut answer = Answer { sender, context: None };
            match drawn {
                Ok((path, found)) => {
                    let missing = format!("{}{}", if found.exact { "" } else { "~" }, input::number(found.counts[map::MISSING] as f64));
                    let count = |status: usize| input::number(found.counts[status] as f64);
                    let args = [world, path, count(map::FULL), count(map::UNFINISHED), count(map::INCOMPLETE), count(map::INVALID), missing];
                    self.say(ctx, &mut answer, "format_debug_map", true, &args);
                }
                Err(error) => self.say(ctx, &mut answer, "format_debug_map_failed", true, &[world, error]),
            }
        }
    }

    fn chunk_loaded(&mut self, ctx: &mut Ctx<'_, Chunky>, event: &ChunkLoaded) {
        let Some(world) = self.requests.remove(&event.request) else {
            return;
        };
        self.chunk_done(ctx, &world, Some(event.request), (event.x, event.z), true);
    }

    /// `BossBarTaskUpdateListener`.
    fn boss_bar(&mut self, ctx: &mut Ctx<'_, Chunky>, world: &str, progress: &task::Progress) {
        let id = *self.bars.entry(world.to_owned()).or_insert_with(random_id);
        let color = match world {
            LevelId::OVERWORLD => BossBarColor::Green,
            LevelId::NETHER => BossBarColor::Red,
            LevelId::END => BossBarColor::Purple,
            _ => BossBarColor::Blue,
        };
        let viewers: Vec<(PlayerId, bool)> = ctx.players().iter().map(|player| (player.id, ctx.has_permission(player.id, BOSS_BAR_PERMISSION, GAMEMASTERS))).collect();
        let name = format!(
            "{world} | {}% | {}:{:02}:{:02}",
            input::fixed(f64::from(progress.percent), 2),
            progress.hours,
            progress.minutes,
            progress.seconds
        );
        let bar = BossBar {
            name: Text::literal(name),
            progress: progress.percent / 100.0,
            color,
            visible: !self.config.silent(),
            darken_screen: false,
            play_music: false,
            create_fog: false,
        };
        ctx.show_boss_bar(id, &bar, &viewers);
        if progress.complete {
            self.bars.remove(world);
            ctx.remove_boss_bar(id);
        }
    }

    /// `PlayerPauseTask.update`, every three seconds.
    fn check_players(&mut self, ctx: &mut Ctx<'_, Chunky>) {
        let now = task::now_millis();
        let count = self.config.player_pause_count();
        if now < self.next_pause_check || (count <= 0 && self.paused_for_players.is_empty()) {
            return;
        }
        self.next_pause_check = now + PAUSE_CHECK_MILLIS;
        if count > 0 && ctx.players().len() as i32 >= count {
            for world in self.task_worlds() {
                if let Some(task) = self.task_mut(&world) {
                    task.stop(false);
                    self.paused_for_players.insert(world);
                }
            }
        } else if !self.paused_for_players.is_empty() {
            let worlds: Vec<String> = self.paused_for_players.iter().cloned().collect();
            for world in worlds {
                let continued = self.task(&world).is_none() && self.load_task(ctx, &world).is_some_and(|task| !task.cancelled);
                if continued
                    && let Some(task) = self.load_task(ctx, &world)
                {
                    self.begin(ctx, task);
                }
                if continued || self.task(&world).is_none() {
                    self.paused_for_players.remove(&world);
                }
            }
        }
    }

    // The commands.

    fn run(&mut self, ctx: &mut Ctx<'_, Chunky>, context: &mut CommandContext) -> CommandResult {
        let input = context.input.clone();
        let from = if input.starts_with("chunky") { 0 } else { input.find(" chunky").map_or(0, |at| at + 1) };
        let tokens: Vec<String> = java_split(&input[from..], ' ').into_iter().map(str::to_owned).collect();
        let sub = tokens.get(1).filter(|name| COMMANDS.contains(&name.as_str())).cloned().unwrap_or_else(|| "help".to_owned());
        let arguments: Vec<String> = tokens.get(2..).map(<[String]>::to_vec).unwrap_or_default();
        let sender = match context.source.player {
            Some(player) => Sender::Player(player, context.source.name.clone(), self.sessions.get(&player).copied().unwrap_or(0)),
            None => Sender::Console,
        };
        let mut answer = Answer { sender, context: Some(context) };
        self.execute(ctx, &mut answer, &sub, arguments);
        Ok(1)
    }

    fn execute(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, sub: &str, arguments: Vec<String>) {
        let size = arguments.len();
        let mut args = arguments.into_iter();
        match sub {
            "cancel" => self.cancel(ctx, answer, args.collect()),
            "center" => {
                let x = args.next().and_then(|text| input::double_suffixed(&text));
                let z = args.next().and_then(|text| input::double_suffixed(&text));
                let (x, z) = match (x, z) {
                    (None, None) => match &answer.sender {
                        Sender::Player(id, _, _) => {
                            let player = ctx.player(*id);
                            player.map_or((0.0, 0.0), |player| (player.position[0], player.position[2]))
                        }
                        Sender::Console => answer.context.as_ref().map_or((0.0, 0.0), |context| (context.source.position[0], context.source.position[2])),
                    },
                    (Some(x), Some(z)) => (x, z),
                    _ => return self.say(ctx, answer, "help_center", false, &[]),
                };
                if input::past_world_limit(x) || input::past_world_limit(z) {
                    return self.say(ctx, answer, "help_center", false, &[]);
                }
                self.selection.center_x = x;
                self.selection.center_z = z;
                self.say(ctx, answer, "format_center", true, &[input::number(x), input::number(z)]);
            }
            "confirm" => {
                let now = task::now_millis();
                self.pending.retain(|_, (_, _, expiry)| *expiry >= now);
                match self.pending.remove(answer.sender.name()) {
                    None => self.say(ctx, answer, "format_confirm", true, &[]),
                    Some((action, sender, _)) => {
                        let mut original = Answer { sender, context: if answer.sender.name() == "Server" { answer.context.as_deref_mut() } else { None } };
                        self.confirm(ctx, &mut original, action);
                    }
                }
            }
            "continue" => self.continue_tasks(ctx, answer, args.collect()),
            "corners" => {
                let values: Vec<Option<f64>> = (0..4).map(|_| args.next().and_then(|text| input::double_suffixed(&text))).collect();
                let [Some(x1), Some(z1), Some(x2), Some(z2)] = values[..] else {
                    return self.say(ctx, answer, "help_corners", false, &[]);
                };
                if [x1, z1, x2, z2].into_iter().any(input::past_world_limit) {
                    return self.say(ctx, answer, "help_corners", false, &[]);
                }
                let (cx, cz, rx, rz) = ((x1 + x2) / 2.0, (z1 + z2) / 2.0, (x1 - x2).abs() / 2.0, (z1 - z2).abs() / 2.0);
                let previous = self.selection.shape.clone();
                self.selection.center_x = cx;
                self.selection.center_z = cz;
                self.selection.radius_x = rx;
                self.selection.radius_z = rz;
                self.say(ctx, answer, "format_center", true, &[input::number(cx), input::number(cz)]);
                let shape = if rx == rz {
                    self.say(ctx, answer, "format_radius", true, &[input::number(rx)]);
                    "square"
                } else {
                    self.say(ctx, answer, "format_radii", true, &[input::number(rx), input::number(rz)]);
                    "rectangle"
                };
                self.selection.shape = shape.to_owned();
                if previous != shape {
                    let name = self.text(&format!("shape_{shape}"), false, &[]);
                    self.say(ctx, answer, "format_shape", true, &[name]);
                }
            }
            "debug" => match args.next().map(|text| text.to_lowercase()).as_deref() {
                Some("errors") => {
                    self.debug_errors = !self.debug_errors;
                    let status = self.text(if self.debug_errors { "enabled" } else { "disabled" }, false, &[]);
                    self.say(ctx, answer, "format_debug_errors", true, &[status]);
                }
                Some("map") => {
                    let selection = self.selection.clone();
                    self.say(ctx, answer, "format_debug_map_start", true, &[selection.world.clone()]);
                    let path = self.paths.dir.join("debug").join(format!("{}.png", selection.world.replace(':', "/")));
                    let region_dir = ctx.level_dir(&LevelId(selection.world.clone())).map(|dir| dir.join("region"));
                    let (sender, receiver) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let mut map = map::GenerationMap::new(&selection);
                        let drawn = map.scan(region_dir.as_deref()).and_then(|()| map.write(&path));
                        let _ = sender.send(drawn.map(|()| (path.display().to_string(), map.counts())).map_err(|error| error.to_string()));
                    });
                    self.maps.push((answer.sender.clone(), self.selection.world.clone(), receiver));
                }
                _ => self.say(ctx, answer, "help_debug", false, &[]),
            },
            "help" => {
                let player = matches!(answer.sender, Sender::Player(..));
                let visible = HELP.len();
                let last_page = visible / 8;
                let page = if size < 1 { 0 } else { (args.next().and_then(|text| input::integer(&text)).unwrap_or(1) - 1).max(0) as usize } % (last_page + 1);
                let (first, last) = if player { (8 * page, (8 * page + 8).min(visible)) } else { (0, visible) };
                let mut help = String::new();
                for command in &HELP[first..last] {
                    help.push('\n');
                    help.push_str(&self.text(&format!("help_{command}"), false, &[]));
                }
                if player && page != last_page {
                    help.push('\n');
                    help.push_str(&self.text("help_more", false, &[format!("/chunky help {}", page + 2)]));
                }
                self.say(ctx, answer, "help_menu", false, &[help]);
            }
            "limit" => {
                let Some(limit) = args.next().and_then(|text| input::integer(&text)) else {
                    return self.say(ctx, answer, "help_limit", false, &[]);
                };
                let limit = limit.max(0);
                self.selection.rate_limit = limit;
                let world = self.selection.world.clone();
                if let Some(task) = self.task_mut(&world) {
                    task.rate.set_limit(limit);
                } else if let Some(mut task) = self.load_task(ctx, &world).filter(|task| !task.cancelled) {
                    task.rate.set_limit(limit);
                    let (count, time) = (task.count(), task.total_time());
                    self.save_task(&task, count, time);
                }
                if limit == 0 {
                    self.say(ctx, answer, "format_limit_disabled", true, &[world]);
                } else {
                    self.say(ctx, answer, "format_limit", true, &[world, limit.to_string()]);
                }
            }
            "pattern" => {
                let Some(name) = args.next() else {
                    return self.say(ctx, answer, "help_pattern", false, &[]);
                };
                let lower = name.to_lowercase();
                if !selection::PATTERNS.contains(&lower.as_str()) {
                    let mut all = selection::PATTERNS.to_vec();
                    all.sort_unstable();
                    return self.say(ctx, answer, "format_pattern_not_found", true, &[name, all.join(", ")]);
                }
                let value = args.next();
                if lower == "csv" && value.is_none() {
                    return self.say(ctx, answer, "help_pattern", false, &[]);
                }
                self.selection.pattern = Pattern { kind: lower.clone(), value };
                let name = self.text(&format!("pattern_{lower}"), false, &[]);
                self.say(ctx, answer, "format_pattern", true, &[name]);
            }
            "pause" => {
                if self.tasks.is_empty() {
                    return self.say(ctx, answer, "format_pause_no_tasks", true, &[]);
                }
                if size > 0 {
                    let name = java_join(args.collect());
                    let Some(world) = Chunky::world(ctx, &name) else {
                        let all = Chunky::world_names(ctx);
                        return self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
                    };
                    match self.task_mut(&world) {
                        None => self.say(ctx, answer, "help_pause", false, &[]),
                        Some(task) => {
                            task.stop(false);
                            self.say(ctx, answer, "format_pause", true, &[world]);
                        }
                    }
                } else {
                    for world in self.task_worlds() {
                        if let Some(task) = self.task_mut(&world) {
                            task.stop(false);
                        }
                        self.say(ctx, answer, "format_pause", true, &[world]);
                    }
                }
            }
            "progress" => {
                if self.tasks.is_empty() {
                    return self.say(ctx, answer, "format_progress_no_tasks", true, &[]);
                }
                for world in Chunky::worlds(ctx) {
                    if let Some((key, args)) = self.task(&world).map(|task| task.progress.message()) {
                        self.say(ctx, answer, key, true, &args);
                    }
                }
            }
            "quiet" => {
                let Some(interval) = args.next().and_then(|text| input::integer(&text)) else {
                    return self.say(ctx, answer, "help_quiet", false, &[]);
                };
                let interval = interval.max(0);
                self.config.update_interval = Some(interval);
                self.say(ctx, answer, "format_quiet", true, &[interval.to_string()]);
            }
            "radius" => self.radius(ctx, answer, args.next(), args.next()),
            "reload" => {
                if args.next().as_deref() == Some("tasks") {
                    if !self.tasks.is_empty() {
                        return self.say(ctx, answer, "format_reload_tasks_running", true, &[]);
                    }
                    self.saved.extend(config::load_tasks(&self.paths.tasks()));
                } else {
                    self.config = self.paths.reload(self.config.clone());
                    self.lang = Lang::new(&self.config.language());
                }
                self.say(ctx, answer, "format_reload", true, &[]);
            }
            "selection" => {
                let current = self.selection.clone();
                self.say(ctx, answer, "format_selection", true, &[]);
                self.say(ctx, answer, "format_selection_world", false, &[current.world.clone()]);
                let shape = self.text(&format!("shape_{}", current.shape), false, &[]);
                self.say(ctx, answer, "format_selection_shape", false, &[shape]);
                self.say(ctx, answer, "format_selection_center", false, &[input::number(current.center_x), input::number(current.center_z)]);
                if current.radius_x == current.radius_z {
                    self.say(ctx, answer, "format_selection_radius", false, &[input::number(current.radius_x)]);
                } else {
                    self.say(ctx, answer, "format_selection_radii", false, &[input::number(current.radius_x), input::number(current.radius_z)]);
                }
            }
            "shape" => {
                let Some(name) = args.next() else {
                    return self.say(ctx, answer, "help_shape", false, &[]);
                };
                match shape_named(&name) {
                    None => self.say(ctx, answer, "format_shape_not_found", true, &[name, sorted(&shape::NAMES)]),
                    Some(shape) => {
                        self.selection.shape = shape.clone();
                        let name = self.text(&format!("shape_{shape}"), false, &[]);
                        self.say(ctx, answer, "format_shape", true, &[name]);
                    }
                }
            }
            "silent" => {
                self.config.silent = Some(!self.config.silent());
                let status = self.text(if self.config.silent() { "enabled" } else { "disabled" }, false, &[]);
                self.say(ctx, answer, "format_silent", true, &[status]);
            }
            "spawn" => {
                let spawn = ctx.spawn();
                self.selection.center_x = f64::from(spawn.pos.x);
                self.selection.center_z = f64::from(spawn.pos.z);
                self.say(ctx, answer, "format_center", true, &[input::number(self.selection.center_x), input::number(self.selection.center_z)]);
            }
            "start" => self.start(ctx, answer, args.collect()),
            "trim" => self.trim(ctx, answer, args.collect()),
            "worldborder" => {
                if let Some(name) = args.next() {
                    match Chunky::world(ctx, &name) {
                        Some(world) => self.selection.world = world,
                        None => {
                            let all = Chunky::world_names(ctx);
                            return self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
                        }
                    }
                }
                let previous = self.selection.shape.clone();
                if let Some(border) = ctx.world_border(&LevelId(self.selection.world.clone())) {
                    self.selection.center_x = border.center[0];
                    self.selection.center_z = border.center[1];
                    self.selection.radius_x = border.size / 2.0;
                    self.selection.radius_z = border.size / 2.0;
                }
                let current = self.selection.clone();
                self.say(ctx, answer, "format_center", true, &[input::number(current.center_x), input::number(current.center_z)]);
                if current.radius_x == current.radius_z {
                    self.say(ctx, answer, "format_radius", true, &[input::number(current.radius_x)]);
                } else {
                    self.say(ctx, answer, "format_radii", true, &[input::number(current.radius_x), input::number(current.radius_z)]);
                }
                if previous != current.shape {
                    let name = self.text(&format!("shape_{}", current.shape), false, &[]);
                    self.say(ctx, answer, "format_shape", true, &[name]);
                }
                let max = ctx.max_world_size();
                if current.radius_x > f64::from(max) {
                    self.say(ctx, answer, "format_worldborder_too_large", true, &[max.to_string()]);
                }
            }
            "world" => {
                let name = java_join(args.collect());
                let world = match (&answer.sender, size) {
                    (Sender::Player(id, _, _), 0) => ctx.player(*id).map(|player| player.level.0),
                    _ => Chunky::world(ctx, &name),
                };
                match world {
                    Some(world) => {
                        self.selection.world = world.clone();
                        self.say(ctx, answer, "format_world", true, &[world]);
                    }
                    None if size > 0 => {
                        let all = Chunky::world_names(ctx);
                        self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
                    }
                    None => self.say(ctx, answer, "help_world", false, &[]),
                }
            }
            _ => {}
        }
    }

    fn cancel(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, args: Vec<String>) {
        if self.tasks.is_empty() && self.load_tasks(ctx).iter().all(|task| task.cancelled) && !self.trims.iter().any(|job| job.listed) {
            return self.say(ctx, answer, "format_cancel_no_tasks", true, &[]);
        }
        let action = if args.is_empty() {
            Pending::Cancel(None)
        } else {
            let name = java_join(args);
            let Some(world) = Chunky::world(ctx, &name) else {
                let all = Chunky::world_names(ctx);
                return self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
            };
            Pending::Cancel(Some(world))
        };
        self.pending.insert(answer.sender.name().to_owned(), (action, answer.sender.clone(), task::now_millis() + PENDING_MILLIS));
        self.say(ctx, answer, "format_cancel_confirm", true, &["/chunky confirm".to_owned()]);
    }

    /// `TaskLoader.cancelTask`.
    fn cancel_saved(&mut self, ctx: &Ctx<'_, Chunky>, world: &str) {
        if let Some(mut task) = self.load_task(ctx, world) {
            let paused = !task.cancelled && self.task(world).is_none();
            task.stop(true);
            let (count, time) = (task.count(), task.total_time());
            self.save_task(&task, count, time);
            if paused {
                config::log_task(&self.paths.dir, &Chunky::log_line("cancelled", &task, Some(count)));
            }
        }
    }

    fn confirm(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, action: Pending) {
        match action {
            Pending::Cancel(Some(world)) => {
                self.say(ctx, answer, "format_cancel", true, &[world.clone()]);
                self.cancel_saved(ctx, &world);
                if let Some(task) = self.task_mut(&world) {
                    task.stop(true);
                }
                self.cancel_trims(Some(&world));
            }
            Pending::Cancel(None) => {
                self.say(ctx, answer, "format_cancel_all", true, &[]);
                for world in Chunky::worlds(ctx) {
                    self.cancel_saved(ctx, &world);
                }
                for task in &mut self.tasks {
                    task.stop(true);
                }
                self.cancel_trims(None);
            }
            Pending::Start(selections) => self.start_now(ctx, answer, selections),
            Pending::Trim { selection, inside, filters } => self.trim_now(ctx, answer, &selection, inside, &filters),
        }
    }

    /// `getTrimTasks().remove(world).setCancelled(true)`, or for every world.
    fn cancel_trims(&mut self, world: Option<&str>) {
        for job in self.trims.iter_mut().filter(|job| job.listed && world.is_none_or(|world| job.world == world)) {
            job.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            job.listed = false;
        }
    }

    fn continue_tasks(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, args: Vec<String>) {
        let tasks = if args.is_empty() {
            self.load_tasks(ctx)
        } else {
            let name = java_join(args);
            let Some(world) = Chunky::world(ctx, &name) else {
                let all = Chunky::world_names(ctx);
                return self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
            };
            self.load_task(ctx, &world).into_iter().collect()
        };
        if tasks.iter().all(|task| task.cancelled) {
            return self.say(ctx, answer, "format_continue_no_tasks", true, &[]);
        }
        for mut task in tasks.into_iter().filter(|task| !task.cancelled) {
            let world = task.selection.world.clone();
            if self.task(&world).is_some() {
                self.say(ctx, answer, "format_started_already", true, &[world]);
                continue;
            }
            if let Sender::Player(_, name, _) = &answer.sender {
                task.owner = Some(name.clone());
            }
            self.begin(ctx, task);
            self.say(ctx, answer, "format_continue", true, &[world]);
        }
    }

    fn radius(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, x: Option<String>, z: Option<String>) {
        let signed = |text: &str, current: f64| -> Option<f64> {
            let sign = input::sign(text);
            let value = input::double_suffixed(if sign.is_some() { &text[1..] } else { text })?;
            if value < 0.0 || input::past_world_limit(value) {
                return None;
            }
            let radius = sign.map_or(value, |sign| current + sign * value);
            (radius >= 0.0 && !input::past_world_limit(radius)).then_some(radius)
        };
        let current = self.selection.clone();
        let Some(radius_x) = x.as_deref().and_then(|text| signed(text, current.radius_x)) else {
            return self.say(ctx, answer, "help_radius", false, &[]);
        };
        let radius_z = match z.as_deref() {
            Some(text) => match signed(text, current.radius_z) {
                Some(radius) => radius,
                None => return self.say(ctx, answer, "help_radius", false, &[]),
            },
            None => radius_x,
        };
        self.selection.radius_x = radius_x;
        self.selection.radius_z = radius_z;
        if radius_x == radius_z {
            self.say(ctx, answer, "format_radius", true, &[input::number(radius_x)]);
        } else {
            self.say(ctx, answer, "format_radii", true, &[input::number(radius_x), input::number(radius_z)]);
        }
        let shape = match current.shape.as_str() {
            "square" | "rectangle" => if radius_x == radius_z { "square" } else { "rectangle" },
            "circle" | "ellipse" => if radius_x == radius_z { "circle" } else { "ellipse" },
            other => other,
        }
        .to_owned();
        if shape != current.shape {
            self.selection.shape = shape.clone();
            let name = self.text(&format!("shape_{shape}"), false, &[]);
            self.say(ctx, answer, "format_shape", true, &[name]);
        }
    }

    /// The selection arguments `start` and `trim` share: world, shape, center, radii. `false` when one was bad and the
    /// sender was told.
    fn select(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, args: &[String], help: &str, all_worlds: &mut bool) -> bool {
        let size = args.len();
        let mut next = args.iter();
        if size > 0 {
            let name = next.next().cloned().unwrap_or_default();
            if name == "*" && help == "help_start" {
                *all_worlds = true;
            } else {
                match Chunky::world(ctx, &name) {
                    Some(world) => self.selection.world = world,
                    None => {
                        let all = Chunky::world_names(ctx);
                        self.say(ctx, answer, "format_world_not_found", true, &[name, all]);
                        return false;
                    }
                }
            }
        }
        if size > 1 {
            let name = next.next().cloned().unwrap_or_default();
            match shape_named(&name) {
                Some(shape) => self.selection.shape = shape,
                None => {
                    self.say(ctx, answer, "format_shape_not_found", true, &[name, sorted(&shape::NAMES)]);
                    return false;
                }
            }
        }
        let center = |text: Option<&String>| text.and_then(|text| input::double_suffixed(text)).filter(|value| !input::past_world_limit(*value));
        let radius = |text: Option<&String>| text.and_then(|text| input::double_suffixed(text)).filter(|value| *value >= 0.0 && !input::past_world_limit(*value));
        if size > 2 {
            let (x, z) = (center(next.next()), center(next.next()));
            let (Some(x), Some(z)) = (x, z) else {
                self.say(ctx, answer, help, false, &[]);
                return false;
            };
            self.selection.center_x = x;
            self.selection.center_z = z;
        }
        if size > 4 {
            let Some(r) = radius(next.next()) else {
                self.say(ctx, answer, help, false, &[]);
                return false;
            };
            self.selection.radius_x = r;
            self.selection.radius_z = r;
        }
        if size > 5 {
            let Some(r) = radius(next.next()) else {
                self.say(ctx, answer, help, false, &[]);
                return false;
            };
            self.selection.radius_z = r;
        }
        true
    }

    fn start(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, args: Vec<String>) {
        let mut all_worlds = false;
        if !self.select(ctx, answer, &args, "help_start", &mut all_worlds) {
            return;
        }
        let mut selections: Vec<Selection> = if all_worlds {
            Chunky::worlds(ctx).into_iter().map(|world| Selection { world, ..self.selection.clone() }).collect()
        } else {
            vec![self.selection.clone()]
        };
        selections.retain(|current| {
            if self.task(&current.world).is_some() {
                let message = self.text("format_started_already", true, &[current.world.clone()]);
                self.tell(ctx, answer, &message);
                false
            } else {
                true
            }
        });
        let Some(first) = selections.first() else {
            return;
        };
        if first.radius_x > self.limit {
            return self.say(ctx, answer, "format_start_limit", true, &[input::number(self.limit)]);
        }
        if selections.iter().any(|current| self.load_task(ctx, &current.world).is_some_and(|task| !task.cancelled)) {
            self.pending.insert(answer.sender.name().to_owned(), (Pending::Start(selections), answer.sender.clone(), task::now_millis() + PENDING_MILLIS));
            self.say(ctx, answer, "format_start_confirm", true, &["/chunky continue".to_owned(), "/chunky confirm".to_owned()]);
        } else {
            self.start_now(ctx, answer, selections);
        }
    }

    fn start_now(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, selections: Vec<Selection>) {
        for current in selections {
            let world = current.world.clone();
            if self.task(&world).is_some() {
                self.say(ctx, answer, "format_started_already", true, &[world]);
                continue;
            }
            let iterator = self.iterator(&current, 0);
            let mut task = Task::new(current.clone(), iterator, 0, 0, false, false);
            if let Sender::Player(_, name, _) = &answer.sender {
                task.owner = Some(name.clone());
            }
            self.begin(ctx, task);
            let shape = self.text(&format!("shape_{}", current.shape), false, &[]);
            self.say(ctx, answer, "format_start", true, &[world, shape, input::number(current.center_x), input::number(current.center_z), radius_text(&current)]);
        }
    }

    fn trim(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, args: Vec<String>) {
        let mut ignored = false;
        if !self.select(ctx, answer, &args, "help_trim", &mut ignored) {
            return;
        }
        let inside = if args.len() > 6 {
            match args[6].to_lowercase().as_str() {
                "inside" => true,
                "outside" => false,
                _ => return self.say(ctx, answer, "help_trim", false, &[]),
            }
        } else {
            false
        };
        let filters = match parse_filters(args.get(7..).unwrap_or(&[])) {
            Ok(filters) => filters,
            Err(token) => return self.say(ctx, answer, "format_trim_filter_invalid", true, &[token, "inhabited, unmodified".to_owned()]),
        };
        let selection = self.selection.clone();
        let key = if inside { "format_trim_confirm_inside" } else { "format_trim_confirm" };
        self.pending.insert(answer.sender.name().to_owned(), (Pending::Trim { selection: selection.clone(), inside, filters: filters.clone() }, answer.sender.clone(), task::now_millis() + PENDING_MILLIS));
        let shape = self.text(&format!("shape_{}", selection.shape), false, &[]);
        self.say(
            ctx,
            answer,
            key,
            true,
            &[selection.world.clone(), shape, input::number(selection.center_x), input::number(selection.center_z), radius_text(&selection), "/chunky confirm".to_owned()],
        );
        for filter in &filters {
            match filter {
                Filter::Inhabited { min, max } if *min <= 0 => self.say(ctx, answer, "format_trim_confirm_inhabited", true, &[input::number(*max as f64)]),
                Filter::Inhabited { min, max } if *max == i64::MAX => self.say(ctx, answer, "format_trim_confirm_inhabited_minimum", true, &[input::number(*min as f64)]),
                Filter::Inhabited { min, max } => self.say(ctx, answer, "format_trim_confirm_inhabited_range", true, &[input::number(*min as f64), input::number(*max as f64)]),
                Filter::Unmodified { amount, unit, .. } => {
                    let singular = *amount == 1.0;
                    let unit_key = match unit {
                        'm' => if singular { "time_minute" } else { "time_minutes" },
                        'h' => if singular { "time_hour" } else { "time_hours" },
                        'd' => if singular { "time_day" } else { "time_days" },
                        _ => if singular { "time_second" } else { "time_seconds" },
                    };
                    let time = self.text(unit_key, false, &[input::number(*amount)]);
                    self.say(ctx, answer, "format_trim_confirm_unmodified", true, &[time]);
                }
            }
        }
    }

    /// The trim itself (`TrimCommand`'s deletion action).
    /// The trim's deletion action: announced here, then run on a thread of its own, region by region, until done or
    /// cancelled.
    fn trim_now(&mut self, ctx: &mut Ctx<'_, Chunky>, answer: &mut Answer<'_>, selection: &Selection, inside: bool, filters: &[Filter]) {
        let shape_name = self.text(&format!("shape_{}", selection.shape), false, &[]);
        self.say(ctx, answer, "format_start", true, &[selection.world.clone(), shape_name, input::number(selection.center_x), input::number(selection.center_z), radius_text(selection)]);
        let started = task::now_millis();
        let shape = shape::Shape::of(selection, true);
        let level_dir = ctx.level_dir(&LevelId(selection.world.clone()));
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (events, receiver) = std::sync::mpsc::channel();
        let (stop, filters) = (cancelled.clone(), filters.to_vec());
        std::thread::spawn(move || {
            let mut deleted = 0;
            if let Some(dir) = level_dir {
                let names = std::fs::read_dir(dir.join("region")).map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>());
                let mut regions: Vec<String> = names.unwrap_or_default().into_iter().filter(|name| region::region_of_file(name).is_some()).collect();
                regions.sort();
                let total = regions.len();
                for (done, name) in regions.iter().enumerate() {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    deleted += trim_region(&dir, name, &shape, inside, &filters);
                    let _ = events.send(TrimEvent::Region { done: done + 1, total, at: task::now_millis() });
                }
            }
            let _ = events.send(TrimEvent::Done { deleted, millis: task::now_millis() - started });
        });
        self.trims.push(TrimJob { world: selection.world.clone(), sender: answer.sender.clone(), cancelled, listed: true, events: receiver, last_update: started });
    }

    /// The suggestions of one subcommand's arguments (`ChunkyCommand.suggestions`).
    fn suggest(sub: &str, arguments: &[String], levels: &[LevelId]) -> Vec<String> {
        let worlds = || levels.iter().map(|level| level.0.clone()).collect::<Vec<_>>();
        let shapes = || shape::NAMES.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        match (sub, arguments.len()) {
            ("cancel" | "continue" | "pause" | "worldborder" | "world", 1) => worlds(),
            ("debug", 1) => vec!["errors".to_owned(), "map".to_owned()],
            ("pattern", 1) => selection::PATTERNS.iter().map(|name| (*name).to_owned()).collect(),
            ("reload", 1) => vec!["config".to_owned(), "tasks".to_owned()],
            ("shape", 1) => shapes(),
            ("start", 1) => {
                let mut all = worlds();
                all.push("*".to_owned());
                all
            }
            ("start" | "trim", 2) => shapes(),
            ("trim", 1) => worlds(),
            ("trim", 7) => vec!["inside".to_owned(), "outside".to_owned()],
            ("trim", count) if count > 7 => {
                let used: Vec<String> = arguments[7..arguments.len() - 1].iter().map(|token| token.find('=').map_or_else(|| "inhabited".to_owned(), |at| token[..at].to_lowercase())).collect();
                ["inhabited", "unmodified"].iter().filter(|key| !used.iter().any(|known| known == *key)).map(|key| format!("{key}=")).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// `CommandSuggestions.suggest`: the subcommand's suggestions for the argument at the cursor, containing what is typed.
fn command_suggestions(request: &SuggestionRequest) -> Suggested {
    let input = &request.input;
    let from = if input.starts_with("chunky") { 0 } else { input.find(" chunky").map_or(0, |at| at + 1) };
    let line = &input[from..];
    let tokens: Vec<&str> = line.split(' ').collect();
    let Some(sub) = tokens.get(1).filter(|name| COMMANDS.contains(name)) else {
        return Suggested { start: request.start, texts: Vec::new() };
    };
    let start = request.start.max(from);
    let before: Vec<String> = input[from..start].split(' ').skip(2).filter(|token| !token.is_empty()).map(str::to_owned).collect();
    let remaining = &input[start..];
    let (offset, mut arguments) = match remaining.rfind(' ') {
        Some(space) => (start + space + 1, remaining[..space].split(' ').map(str::to_owned).collect::<Vec<_>>()),
        None => (start, Vec::new()),
    };
    let mut all = before;
    all.append(&mut arguments);
    let current = &input[offset..];
    all.push(current.to_owned());
    let lower = current.to_lowercase();
    let texts = Chunky::suggest(sub, &all, &request.levels).into_iter().filter(|text| text.to_lowercase().contains(&lower)).collect();
    Suggested { start: offset, texts }
}

/// `WorldSuggestions.suggest`: worlds containing what is typed.
fn world_suggestions(request: &SuggestionRequest) -> Suggested {
    let typed = request.input[request.start..].to_lowercase();
    Suggested { start: request.start, texts: request.levels.iter().map(|level| level.0.clone()).filter(|name| name.contains(&typed)).collect() }
}

/// Deletes what a trim covers in one region (`TrimCommand.checkRegion`), answering how many chunks went.
fn trim_region(level_dir: &std::path::Path, name: &str, shape: &shape::Shape, inside: bool, filters: &[Filter]) -> usize {
    let Some((rx, rz)) = region::region_of_file(name) else {
        return 0;
    };
    let region_path = level_dir.join("region").join(name);
    let poi = level_dir.join("poi").join(name);
    let entities = level_dir.join("entities").join(name);
    let chunks: Vec<Chunk> = (0..32).flat_map(|ox| (0..32).map(move |oz| ((rx << 5) + ox, (rz << 5) + oz))).collect();
    let covered = |&(x, z): &Chunk| inside == shape.is_bounding(f64::from((x << 4) + 8), f64::from((z << 4) + 8));
    if filters.is_empty() && chunks.iter().all(covered) {
        for path in [&region_path, &poi, &entities] {
            let _ = std::fs::remove_file(path);
        }
        return 1024;
    }
    let mut marked = chunks.iter().copied().filter(|chunk| covered(chunk)).collect::<Vec<_>>();
    if !filters.is_empty() {
        let reads = filters.iter().any(|filter| matches!(filter, Filter::Inhabited { .. }));
        let trim = region::TrimRegion::read(&region_path, Some(&poi), Some(&entities), reads);
        marked.retain(|&chunk| {
            let data = trim.chunk(chunk);
            filters.iter().all(|filter| match filter {
                Filter::Inhabited { min, max } => data.inhabited_time >= *min && data.inhabited_time <= *max,
                Filter::Unmodified { cutoff, .. } => !data.exists || (data.last_modified != 0 && data.last_modified <= *cutoff),
            })
        });
    }
    let deleted = region::clear_chunks(&region_path, &marked).unwrap_or(0);
    for path in [&poi, &entities] {
        if path.exists() {
            let _ = region::clear_chunks(path, &marked);
        }
    }
    if !filters.is_empty() && marked.len() == 1024 {
        for path in [&region_path, &poi, &entities] {
            let _ = std::fs::remove_file(path);
        }
    }
    deleted
}

/// `TrimFilters.parse`, or the token that does not parse.
fn parse_filters(tokens: &[String]) -> Result<Vec<Filter>, String> {
    let ticks = |value: &str| -> Option<i64> {
        let unit = value.chars().last().map(|unit| unit.to_ascii_lowercase()).filter(|unit| matches!(unit, 'd' | 'h' | 'm' | 's'));
        let amount = if unit.is_some() { &value[..value.len() - 1] } else { value };
        let seconds = match unit {
            Some('d') => 86_400,
            Some('h') => 3600,
            Some('m') => 60,
            Some(_) => 1,
            None => 0,
        };
        let multiplier = if unit.is_some() { seconds * 20 } else { 1 };
        let number = parse_amount(amount)?;
        Some((number * multiplier as f64).round() as i64)
    };
    let mut filters: Vec<(String, Filter)> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let (key, filter) = match token.find('=') {
            None => ("inhabited".to_owned(), if index == 0 { input::integer_suffixed(token).map(|max| Filter::Inhabited { min: 0, max: i64::from(max) }) } else { None }),
            Some(at) => {
                let key = token[..at].to_lowercase();
                let value = &token[at + 1..];
                let filter = match key.as_str() {
                    "inhabited" => match value.find("..") {
                        None => ticks(value).map(|max| Filter::Inhabited { min: 0, max }),
                        Some(range) => {
                            let (min, max) = (&value[..range], &value[range + 2..]);
                            if min.is_empty() && max.is_empty() {
                                None
                            } else {
                                let min = if min.is_empty() { Some(0) } else { ticks(min) };
                                let max = if max.is_empty() { Some(i64::MAX) } else { ticks(max) };
                                match (min, max) {
                                    (Some(min), Some(max)) if min <= max => Some(Filter::Inhabited { min, max }),
                                    _ => None,
                                }
                            }
                        }
                    },
                    "unmodified" => {
                        let unit = value.chars().last().map(|unit| unit.to_ascii_lowercase()).filter(|unit| matches!(unit, 'd' | 'h' | 'm' | 's'));
                        unit.and_then(|unit| {
                            let amount = parse_amount(&value[..value.len() - 1])?;
                            let seconds = match unit {
                                'd' => 86_400.0,
                                'h' => 3600.0,
                                'm' => 60.0,
                                _ => 1.0,
                            };
                            let now = (task::now_millis() / 1000) as i64;
                            Some(Filter::Unmodified { amount, unit, cutoff: now - (amount * seconds).round() as i64 })
                        })
                    }
                    _ => None,
                };
                (key, filter)
            }
        };
        match filter {
            Some(filter) if !filters.iter().any(|(known, _)| *known == key) => filters.push((key, filter)),
            _ => return Err(token.clone()),
        }
    }
    Ok(filters.into_iter().map(|(_, filter)| filter).collect())
}

/// `TrimFilters.parseAmount`: a finite, non-negative number ending in a digit.
fn parse_amount(amount: &str) -> Option<f64> {
    if !amount.chars().last().is_some_and(|last| last.is_ascii_digit()) {
        return None;
    }
    input::double(amount).filter(|number| number.is_finite() && *number >= 0.0)
}

/// `Input.tryShape`.
fn shape_named(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    shape::NAMES.contains(&lower.as_str()).then_some(lower)
}

fn sorted(names: &[&str]) -> String {
    let mut all = names.to_vec();
    all.sort_unstable();
    all.join(", ")
}

/// `Formatting.radius`.
fn radius_text(selection: &Selection) -> String {
    if selection.shape == "rectangle" || selection.shape == "ellipse" {
        format!("{}, {}", input::number(selection.radius_x), input::number(selection.radius_z))
    } else {
        input::number(selection.radius_x)
    }
}

/// `String.join(" ", remaining)`.
fn java_join(parts: Vec<String>) -> String {
    parts.join(" ")
}

/// `String.split` on a plain character: empty strings at the end are dropped.
fn java_split(text: &str, separator: char) -> Vec<&str> {
    if text.is_empty() {
        return vec![""];
    }
    let mut parts: Vec<&str> = text.split(separator).collect();
    while parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    parts
}

fn random_id() -> u128 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(task::now_millis());
    let high = hasher.finish();
    let mut other = std::collections::hash_map::RandomState::new().build_hasher();
    other.write_u64(high);
    (u128::from(high) << 64) | u128::from(other.finish())
}

/// The `/chunky` command tree, as `BrigadierCommand.build` makes it: every node runs the command.
fn tree() -> Node<Chunky> {
    fn run(node: Node<Chunky>) -> Node<Chunky> {
        node.executes(|chunky: &mut Chunky, ctx: &mut Ctx<'_, Chunky>, context: &mut CommandContext| chunky.run(ctx, context))
    }
    /// A chain of arguments under a subcommand, each running the command.
    fn chain(name: &str, arguments: Vec<Node<Chunky>>) -> Node<Chunky> {
        let mut child: Option<Node<Chunky>> = None;
        for node in arguments.into_iter().rev() {
            let node = run(node);
            child = Some(match child {
                Some(next) => node.then(next),
                None => node,
            });
        }
        let literal = run(literal(name));
        match child {
            Some(child) => literal.then(child),
            None => literal,
        }
    }
    let world = || argument("world", ArgType::Dimension).suggests(world_suggestions);
    let word = |name: &str| argument(name, ArgType::Word);
    let suggested = |name: &str, kind: ArgType| argument(name, kind).suggests(command_suggestions);
    let mut root = run(literal("chunky")).requires_permission(COMMAND_PERMISSION, GAMEMASTERS);
    let rest = || vec![suggested("shape", ArgType::QuotedString), word("centerX"), word("centerZ"), word("radiusX"), word("radiusZ")];
    let selection = |first: Node<Chunky>| {
        let mut all = vec![first];
        all.extend(rest());
        all
    };
    let subcommands = vec![
        chain("cancel", vec![world()]),
        chain("center", vec![word("x"), word("z")]),
        chain("confirm", vec![]),
        chain("continue", vec![world()]),
        chain("corners", vec![word("x1"), word("z1"), word("x2"), word("z2")]),
        run(literal("debug")).then(run(literal("errors"))).then(run(literal("map"))),
        chain("help", vec![argument("page", ArgType::Integer { min: None, max: None })]),
        chain("limit", vec![argument("rate", ArgType::Integer { min: None, max: None })]),
        chain("pattern", vec![suggested("pattern", ArgType::QuotedString), argument("value", ArgType::QuotedString)]),
        chain("pause", vec![world()]),
        chain("progress", vec![]),
        chain("quiet", vec![argument("interval", ArgType::Integer { min: None, max: None })]),
        chain("radius", vec![word("radius"), word("radiusZ")]),
        chain("reload", vec![suggested("type", ArgType::Word)]),
        chain("selection", vec![]),
        chain("shape", vec![suggested("shape", ArgType::QuotedString)]),
        chain("silent", vec![]),
        chain("spawn", vec![]),
        run(literal("start")).then(chain_from(selection(world()))).then(run(literal("*")).then(chain_from(rest()))),
        chain("trim", {
            let mut arguments = selection(world());
            arguments.push(suggested("trimMode", ArgType::QuotedString));
            arguments.push(suggested("filters", ArgType::GreedyString));
            arguments
        }),
        chain("worldborder", vec![world()]),
        chain("world", vec![world()]),
    ];
    for subcommand in subcommands {
        root = root.then(subcommand);
    }
    root
}

/// A chain of arguments, each running the command, starting at the first.
fn chain_from(arguments: Vec<Node<Chunky>>) -> Node<Chunky> {
    let mut child: Option<Node<Chunky>> = None;
    for node in arguments.into_iter().rev() {
        let node = node.executes(|chunky: &mut Chunky, ctx: &mut Ctx<'_, Chunky>, context: &mut CommandContext| chunky.run(ctx, context));
        child = Some(match child {
            Some(next) => node.then(next),
            None => node,
        });
    }
    child.expect("a chain has arguments")
}

impl Mod for Chunky {
    fn id(&self) -> &'static str {
        "chunky"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        registrar.command_node(tree());
        registrar.on_server_started(|chunky: &mut Chunky, ctx: &mut Ctx<'_, Chunky>| {
            chunky.config = chunky.paths.load_config();
            chunky.lang = Lang::new(&chunky.config.language());
            chunky.limit = chunky.paths.radius_limit();
            chunky.saved = config::load_tasks(&chunky.paths.tasks());
            chunky.selection = Selection::new(Chunky::worlds(ctx).first().map_or(LevelId::OVERWORLD, String::as_str));
            chunky.started = true;
            if chunky.config.continue_on_restart() {
                let mut answer = Answer { sender: Sender::Console, context: None };
                chunky.continue_tasks(ctx, &mut answer, Vec::new());
            }
        });
        registrar.on_server_stopping(|chunky: &mut Chunky, _: &mut Ctx<'_, Chunky>| {
            for index in 0..chunky.tasks.len() {
                let task = chunky.tasks.remove(index);
                let (count, time) = (task.count(), task.total_time());
                chunky.save_task(&task, count, time);
                chunky.tasks.insert(index, task);
            }
            for task in &mut chunky.tasks {
                task.stop(false);
            }
        });
        registrar.on_end_server_tick(|chunky: &mut Chunky, ctx: &mut Ctx<'_, Chunky>| {
            if chunky.started {
                chunky.tick(ctx);
            }
        });
        registrar.on_disconnect(|chunky: &mut Chunky, _: &mut Ctx<'_, Chunky>, player: &PlayerInfo| {
            *chunky.sessions.entry(player.id).or_default() += 1;
        });
        registrar.on_chunk_loaded(|chunky: &mut Chunky, ctx: &mut Ctx<'_, Chunky>, event: &ChunkLoaded| chunky.chunk_loaded(ctx, event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_parse_like_chunky() {
        assert_eq!(parse_filters(&["5k".to_owned()]), Ok(vec![Filter::Inhabited { min: 0, max: 5000 }]));
        assert_eq!(parse_filters(&["1h".to_owned()]), Err("1h".to_owned()));
        assert_eq!(parse_filters(&["inhabited=1h".to_owned()]), Ok(vec![Filter::Inhabited { min: 0, max: 72_000 }]));
        assert_eq!(parse_filters(&["inhabited=1m..".to_owned()]), Ok(vec![Filter::Inhabited { min: 1200, max: i64::MAX }]));
        assert_eq!(parse_filters(&["5".to_owned(), "inhabited=2".to_owned()]), Err("inhabited=2".to_owned()));
        assert!(parse_filters(&["unmodified=2d".to_owned()]).is_ok());
    }

    #[test]
    fn suggestions_follow_the_typed_arguments() {
        let levels = vec![LevelId::overworld(), LevelId::new(LevelId::NETHER)];
        let request = SuggestionRequest { input: "chunky start minecraft:overworld c".to_owned(), start: 33, levels, players: Vec::new() };
        let suggested = command_suggestions(&request);
        assert_eq!(suggested.start, 33);
        assert_eq!(suggested.texts, vec!["circle", "rectangle"]);
    }
}
