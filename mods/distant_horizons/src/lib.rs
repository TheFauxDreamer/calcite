//! Distant Horizons 3.5.0 (`distanthorizons`), its server side rewritten for Calcite: clients with the mod get level
//! keys, a negotiated session config, and the LOD data they render beyond the view distance, built from the chunks
//! players load and kept in each level's `DistantHorizons.sqlite`. See `docs/DH-SERVER-PLAN.md` for the milestones;
//! this file follows `ServerPlayerStateManager`, `ServerPlayerState` and `NetworkSession`.

pub mod blocks;
pub mod chunk;
pub mod chunky;
pub mod commands;
pub mod config;
pub mod config_file;
pub mod dto;
pub mod level;
pub mod light;
pub mod pos;
pub mod pregen;
pub mod protocol;
pub mod repo;
pub mod sender;
pub mod source;

use std::collections::HashMap;
use std::sync::Arc;

use calcite_mod_api::{ChunkEvent, Ctx, LevelId, LogLevel, Mod, Payload, PlayerId, PlayerInfo, Registrar, Signal};

use crate::blocks::Palette;
use crate::config::Config;
use crate::level::{Job, LevelHandle, PlayerView, Players, Shared};
use crate::protocol::{CHANNEL, Decoded, GeneratorPlan, Message, SessionConfig};

/// `ModInfo.VERSION`.
pub const VERSION: &str = "3.5.0";
const INCOMPATIBLE: &str = "Incompatible protocol version";
const INTERNAL_ERROR: &str = "Internal error on other side";

/// A player's `NetworkSession` and `ServerPlayerState`.
#[derive(Default)]
struct Session {
    /// The client's config once it sent one: the session is ready.
    client_config: Option<SessionConfig>,
    closed: bool,
    /// `ServerPlayerState.serverKey`, fixed when the player joined.
    server_key: String,
}

#[derive(Default)]
pub struct DistantHorizons {
    config: Config,
    sessions: HashMap<u128, Session>,
    /// Messages from players who have not joined yet (`messageQueueByPlayerWrapper`).
    queued: HashMap<u128, Vec<Decoded>>,
    /// Each loaded level, by dimension.
    levels: HashMap<String, LevelHandle>,
    /// Each level's `getKeyedLevelDimensionName`, by dimension.
    keys: HashMap<String, String>,
    players: Players,
    shared: Option<Arc<Shared>>,
    /// The config file as night-config holds it, for `/dh config` to change and save.
    model: Option<config_file::Model>,
    /// Players in the order they joined, as DH's config listeners fire.
    joined: Vec<u128>,
    /// DH's Chunky support.
    chunky: chunky::Watch,
}

impl Mod for DistantHorizons {
    fn id(&self) -> &'static str {
        "distanthorizons"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        for line in ["Initializing Distant Horizons server, firing DhApiBeforeDhInitEvent event...".to_owned(), "Running library validation...".to_owned(), format!("Distant Horizons, Version: {VERSION}"), "Registering Fabric Server Events".to_owned()] {
            registrar.log(LogLevel::Info, line);
        }
        // `initializeModCompat`: of the mods DH has support for, Calcite has Chunky.
        for mods in COMPATIBLE_MODS {
            let line = if mods.iter().any(|id| registrar.mod_loaded(id)) { format!("Registered mod compatibility accessor for: [{}].", mods.join(", ")) } else { format!("Skipping mod compatibility accessor for: [{}]", mods.join(", ")) };
            registrar.log(LogLevel::Info, line);
        }
        registrar.log(LogLevel::Info, "Initialising config for [DistantHorizons]");
        let mut loaded = config_file::load_and_write(&calcite_mod_api::config::path(""));
        let (config, logs) = (Config::from_values(&loaded.values), loaded.logs);
        // `setUiOnlyConfigValues`: the preset that matches the thread settings.
        apply_thread_preset(&mut loaded.model, THREADS);
        self.model = Some(loaded.model);
        self.config = config;
        for (level, line) in logs {
            registrar.log(level, line);
        }
        for line in ["[DistantHorizons] Config initialised", "Dimension ignoring disabled, DH will render all dimensions.", "Applying config to loggers", "Distant Horizons server Initialized, adding event subscribers..."] {
            registrar.log(LogLevel::Info, line);
        }
        registrar.on_server_starting(|mod_, ctx| mod_.levels_loaded(ctx));
        registrar.on_server_stopped(|mod_, ctx| mod_.levels_closed(ctx));
        registrar.on_join(|mod_, ctx, player| mod_.joined(ctx, player));
        registrar.on_disconnect(|mod_, ctx, player| {
            log_on_network_thread(ctx, player.id, LogLevel::Info, &format!("Player [{}] disconnected.", player.name));
            mod_.left(player.id);
        });
        registrar.on_payload(CHANNEL, |mod_, ctx, payload| mod_.received(ctx, payload));
        registrar.on_chunk_load(|mod_, _, event| mod_.chunk_changed(event));
        registrar.on_chunk_save(|mod_, _, event| mod_.chunk_changed(event));
        registrar.on_signal(chunky::GENERATION_PROGRESS, |mod_, ctx, signal| mod_.chunky_generated(ctx, signal));
        registrar.on_end_server_tick(|mod_, ctx| {
            mod_.chunky_quiet(ctx);
            mod_.track_players(ctx);
        });
        commands::register(registrar);
    }
}

/// `ServerLevelWrapper.toString`.
fn wrapped_level(ctx: &Ctx<'_, DistantHorizons>, level: &LevelId) -> String {
    let world = ctx.world_dir().file_name().map_or_else(|| "world".to_owned(), |name| name.to_string_lossy().into_owned());
    format!("Wrapped{{ServerLevel[{world}]@{}}}", level.0)
}

fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

impl DistantHorizons {
    /// `ServerApi.serverLoadEvent` and `serverLevelLoadEvent` for each level: its database opens and its thread starts.
    fn levels_loaded(&mut self, ctx: &mut Ctx<'_, Self>) {
        ctx.log(LogLevel::Info, "Distant Horizons server Initialized at ");
        let palette = Palette::new(&ctx.block_states(), &ctx.biome_names());
        let remote = ctx.remote();
        let sender = sender::Sender::start(Arc::clone(&remote), self.config.global_bandwidth_limit);
        let shared = Arc::new(Shared { palette, config: std::sync::RwLock::new(self.config.clone()), remote, sender, players: Arc::clone(&self.players), threads: self.config.threads, pregen: std::sync::Mutex::new(None) });
        let hashed_seed = ctx.hashed_seed();
        // `LocalSaveStructure.toString` lists the folder of every level it has handed out so far.
        let mut folders: Vec<String> = Vec::new();
        for level in ctx.levels() {
            let key = self.config.level_key(&level.0, hashed_seed);
            self.keys.insert(level.0.clone(), key.clone());
            let folder = ctx.level_dir(&level).unwrap_or_else(|| ctx.world_dir()).join("data");
            let setup = level::LevelSetup {
                dimension: level.0.clone(),
                level_key: key,
                database: level::database_in(&folder),
                has_sky_light: ctx.has_sky_light(&level),
                bounds: ctx.level_bounds(&level).unwrap_or((-64, 384)),
                saved: ctx.saved_chunks(&level),
            };
            let shown = level_data_folder(&level);
            let mut scripts = Vec::new();
            let started = LevelHandle::start(Arc::clone(&shared), setup, &mut |name| scripts.push(name.to_owned()));
            for name in scripts {
                ctx.log(LogLevel::Info, &format!("Running SQL update script: [sqlScripts/{name}], for repo: [{shown}/{}]", repo::FILE));
            }
            match started {
                Ok(handle) => {
                    self.levels.insert(level.0.clone(), handle);
                }
                Err(error) => {
                    ctx.log(LogLevel::Error, &format!("Failed to load server level, error: [{error}]."));
                    continue;
                }
            }
            // `DataMigratorV1`, on its own thread: a database made by DH 2.3 or later has nothing to migrate.
            ctx.remote().log("DH-Full Data Migration Thread[0]", LogLevel::Info, "No migration necessary.");
            folders.push(shown);
            ctx.log(LogLevel::Info, &format!("Started DhServerLevel for [{}] at [[LocalSaveStructure@({})]].", wrapped_level(ctx, &level), folders.join(";")));
        }
        self.shared = Some(shared);
    }

    /// `serverLevelUnloadEvent` for each level, then `serverUnloadEvent`.
    fn levels_closed(&mut self, ctx: &mut Ctx<'_, Self>) {
        let levels = ctx.levels();
        for level in &levels {
            if let Some(handle) = self.levels.remove(&level.0) {
                handle.close();
            }
            if self.config.plan().generation_enabled() {
                // `LodRequestModule.close`: the level's world generation queue, which Calcite runs without generating.
                for line in level::CLOSING_GENERATION {
                    ctx.log(LogLevel::Info, line);
                }
            }
            ctx.log(LogLevel::Info, &format!("Closed DHLevel for [{}].", wrapped_level(ctx, level)));
        }
        self.shared = None;
        ctx.log(LogLevel::Info, "Closed DhWorld of type [SERVER_ONLY].");
        ctx.log(LogLevel::Info, "Closed DhWorld of type [SERVER_ONLY].");
        ctx.log(LogLevel::Info, "Shutting down PriorityTaskPicker thread pool...");
        ctx.log(LogLevel::Info, &format!("Closing all [{}] databases...", levels.len()));
    }

    /// `registerJoinedPlayer`, then the messages that came before.
    fn joined(&mut self, ctx: &mut Ctx<'_, Self>, player: &PlayerInfo) {
        ctx.log(LogLevel::Info, &format!("Player [{}] joined.", player.name));
        self.sessions.insert(player.id.0, Session { server_key: self.config.sent_server_key(), ..Session::default() });
        self.joined.push(player.id.0);
        if let Some(shared) = &self.shared {
            shared.sender.add_player(player.id, self.config.player_bandwidth_limit);
        }
        self.track_player(player);
        for decoded in self.queued.remove(&player.id.0).unwrap_or_default() {
            self.handle(ctx, player, decoded);
        }
    }

    fn received(&mut self, ctx: &mut Ctx<'_, Self>, payload: &Payload) {
        let decoded = Message::decode(&payload.data);
        if let Decoded::Error(exception) = &decoded {
            log_decode_failure(ctx, payload.player.id, exception, &payload.data);
        }
        if self.sessions.contains_key(&payload.player.id.0) {
            self.handle(ctx, &payload.player, decoded);
        } else {
            self.queued.entry(payload.player.id.0).or_default().push(decoded);
        }
    }

    /// `NetworkSession.tryHandleMessage`: nothing once the session is closed.
    fn handle(&mut self, ctx: &mut Ctx<'_, Self>, player: &PlayerInfo, decoded: Decoded) {
        if self.sessions.get(&player.id.0).is_none_or(|session| session.closed) {
            return;
        }
        match decoded {
            Decoded::Incompatible(_) => self.close_with(ctx, player.id, INCOMPATIBLE),
            Decoded::Error(_) => self.close_with(ctx, player.id, INTERNAL_ERROR),
            Decoded::Message(Message::CloseReason { .. }) => self.close(player.id),
            Decoded::Message(Message::SessionConfig(client)) => {
                if let Some(session) = self.sessions.get_mut(&player.id.0) {
                    session.client_config = Some(client);
                }
                self.send_config(ctx, player);
                self.track_player(player);
                if let (Some(shared), Some(session)) = (&self.shared, self.effective_session(player.id)) {
                    shared.sender.set_limit(player.id, session.player_bandwidth_limit);
                }
            }
            Decoded::Message(Message::FullDataSourceRequest { request, level, section, client_timestamp }) => {
                self.track_player(player);
                let dimension = self.keys.iter().find(|(_, key)| **key == level).map(|(dimension, _)| dimension.clone());
                if let Some(handle) = dimension.and_then(|dimension| self.levels.get(&dimension)) {
                    handle.send(Job::Request { player: player.id, request, section, client_timestamp });
                }
            }
            Decoded::Message(Message::Cancel { request }) => {
                for handle in self.levels.values() {
                    handle.send(Job::Cancel { player: player.id, request });
                }
            }
            Decoded::Message(Message::RequestLevelInit { dimension }) => {
                if !self.config.send_level_keys {
                    return;
                }
                let level = LevelId(dimension.clone());
                if !ctx.levels().contains(&level) {
                    // DH wraps the missing level and reads its key: the handler throws and the session closes.
                    ctx.log(
                        LogLevel::Error,
                        "Failed to handle the message. New messages will be ignored.\njava.lang.NullPointerException: Cannot invoke \"net.minecraft.server.level.ServerLevel.dimension()\" because \"this.level\" is null",
                    );
                    ctx.log(LogLevel::Error, &format!("Message: [RequestLevelInitMessage{{dimensionResourceLocation={dimension}}}]"));
                    self.close(player.id);
                    return;
                }
                // The level's key as its wrapper made it at startup, the server key as the player's state did at join.
                let level_key = self.keys.get(&dimension).cloned().unwrap_or_else(|| self.config.level_key(&dimension, ctx.hashed_seed()));
                let server_key = self.sessions.get(&player.id.0).map(|session| session.server_key.clone()).unwrap_or_default();
                let message = Message::LevelInit { level_key, dimension, server_key, server_time: now_millis() };
                send(ctx, player.id, &message);
            }
            // The other messages have no handler on the server.
            Decoded::Message(_) => {}
        }
    }

    /// `sendConfigMessage`: the generation centre scaled to the player's level, constrained by the client's config once
    /// it sent one.
    fn send_config(&self, ctx: &mut Ctx<'_, Self>, player: &PlayerInfo) {
        let Some(session) = self.sessions.get(&player.id.0) else {
            return;
        };
        let scale = ctx.coordinate_scale(&player.level);
        let mut server = self.config.session();
        server.generation_center_chunk_x = (f64::from(self.config.generation_center_chunk_x) / scale) as i32;
        server.generation_center_chunk_z = (f64::from(self.config.generation_center_chunk_z) / scale) as i32;
        let sent = match session.client_config {
            Some(client) => server.constrained_by(&client),
            None => server,
        };
        send(ctx, player.id, &Message::SessionConfig(sent));
    }

    /// `ConfigCommand`'s description of an entry.
    pub(crate) fn describe(&self, chat: &str, path: &str) -> String {
        let model = self.model.as_ref();
        let comment = model.map(|model| model.comment(path)).unwrap_or_default();
        let value = match self.config.api_plan {
            // `ConfigEntry.get` answers the API value while one is set.
            Some(plan) if path == PLAN => plan.name().to_owned(),
            _ => model.and_then(|model| model.get(path)).map(commands::shown).unwrap_or_default(),
        };
        let (category, name) = path.rsplit_once('.').unwrap_or(("", path));
        format!("\nDescription of §l{chat}§r:\n§o{comment}§r\n§7Config file name: §f{name}§7, category: §f{category}\n\nCurrent value of {chat} is §n{value}§r")
    }

    /// `ConfigEntry.set` from `/dh config`: the value and what its listeners change, the file saved, the players sent
    /// their session config again where it follows the entry, then the answer to the source and the other operators.
    pub(crate) fn set_config(&mut self, ctx: &mut Ctx<'_, Self>, context: &mut calcite_mod_api::CommandContext, chat: &str, path: &str, value: toml::Value) -> calcite_mod_api::CommandResult {
        let Some(model) = self.model.as_mut() else {
            return Ok(1);
        };
        model.set(path, value.clone());
        if path == PRESET {
            // `AbstractPresetConfigEventHandler`: the preset's values come three seconds later.
            let chosen = value.as_str().unwrap_or_default().to_owned();
            ctx.schedule(60, move |mod_, _| mod_.apply_preset(&chosen));
        } else {
            apply_thread_preset(model, path);
        }
        let _ = std::fs::write(calcite_mod_api::config::path("").join(config_file::FILE), model.render());
        self.config = Config { api_plan: self.config.api_plan, ..Config::from_values(&model.values()) };
        self.share_config();
        if let Some(shared) = &self.shared {
            shared.sender.set_global_limit(self.config.global_bandwidth_limit);
        }
        if commands::SESSION_PATHS.contains(&path) {
            self.resend_session_configs(ctx);
        }
        context.reply_to_ops(calcite_mod_api::Text::literal(format!("Changed the value of [{chat}] to [{}]", commands::shown(&value))));
        Ok(1)
    }

    /// `SessionConfig.AnyChangeListener`: every player's session config again, in the order they joined.
    fn resend_session_configs(&mut self, ctx: &mut Ctx<'_, Self>) {
        for id in self.joined.clone() {
            if self.sessions.get(&id).is_some_and(|session| !session.closed)
                && let Some(player) = ctx.player(PlayerId(id))
            {
                self.send_config(ctx, &player);
            }
        }
    }

    /// The config as the levels' threads read it.
    fn share_config(&self) {
        if let Some(shared) = &self.shared {
            *shared.config.write().unwrap_or_else(std::sync::PoisonError::into_inner) = self.config.clone();
        }
    }

    /// `generatorPlan.setApiValue`, which fires the entry's listeners.
    fn set_api_plan(&mut self, ctx: &mut Ctx<'_, Self>, plan: Option<GeneratorPlan>) {
        self.config.api_plan = plan;
        self.share_config();
        self.resend_session_configs(ctx);
    }

    /// `AbstractChunkyAccessor.onGenEvent`, on Chunky's thread: DH's generation goes off while Chunky runs.
    fn chunky_generated(&mut self, ctx: &mut Ctx<'_, Self>, signal: &Signal) {
        if !self.chunky.bound {
            return;
        }
        self.chunky_quiet(ctx);
        let remote = ctx.remote();
        if self.config.api_plan.is_none() {
            let world = signal.args.first().map_or("", String::as_str);
            remote.log(&chunky::generation_thread(world), LogLevel::Info, chunky::RUNNING);
            self.set_api_plan(ctx, Some(GeneratorPlan::Disabled));
        }
        self.chunky.generated(now_millis(), &remote);
    }

    /// The timeout thread found Chunky quiet and logged so: the API value goes, which fires the listeners again.
    fn chunky_quiet(&mut self, ctx: &mut Ctx<'_, Self>) {
        if self.chunky.take_finished() {
            self.set_api_plan(ctx, None);
        }
    }

    pub(crate) fn pregen_status(&self) -> Option<String> {
        let shared = self.shared.as_ref()?;
        let running = shared.pregen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        running.map(|pregen| pregen.status())
    }

    /// `pregenStop`: whether a pregen was running to cancel.
    pub(crate) fn stop_pregen(&mut self) -> bool {
        let Some(shared) = &self.shared else {
            return false;
        };
        let running = shared.pregen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        match running {
            Some(pregen) => {
                pregen.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// `PregenManager.startPregen`; a second one fails as DH's future does.
    pub(crate) fn start_pregen(&mut self, ctx: &mut Ctx<'_, Self>, dimension: &str, origin: (i32, i32), radius: i32, source: Option<PlayerId>) {
        let Some(shared) = self.shared.clone() else {
            return;
        };
        let mut slot = shared.pregen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_some() {
            if let Some(player) = source {
                let failure = calcite_mod_api::Text::literal("Pregen failed: Pregen is already running.\n Check the logs for more details.").color(calcite_mod_api::Color::Red);
                ctx.send_message(player, &failure);
            }
            return;
        }
        let pregen = Arc::new(pregen::Pregen::new(dimension.to_owned(), origin, radius, source));
        *slot = Some(Arc::clone(&pregen));
        if let Some(handle) = self.levels.get(dimension) {
            handle.send(Job::Pregen(pregen));
        }
    }

    /// `/dh debug`: `F3Screen.addStringToDisplay` for a dedicated server, with what Calcite's port has to show.
    pub(crate) fn debug_text(&self) -> String {
        let mut lines = vec![String::new(), format!("Distant Horizons: {VERSION}"), String::new()];
        for dimension in self.keys.keys() {
            lines.push(format!("Level: {dimension}"));
        }
        if let Some(status) = self.pregen_status() {
            lines.push(status);
        }
        lines.join("\n")
    }

    /// `CloseReasonMessage`, then the session closes.
    fn close_with(&mut self, ctx: &mut Ctx<'_, Self>, player: PlayerId, reason: &str) {
        send(ctx, player, &Message::CloseReason { reason: reason.to_owned() });
        self.close(player);
    }

    fn close(&mut self, player: PlayerId) {
        if let Some(session) = self.sessions.get_mut(&player.0) {
            session.closed = true;
        }
        if let Some(shared) = &self.shared {
            shared.sender.remove_player(player);
        }
        lock(&self.players).remove(&player);
    }

    /// `unregisterLeftPlayer`.
    fn left(&mut self, player: PlayerId) {
        self.sessions.remove(&player.0);
        self.joined.retain(|id| *id != player.0);
        if let Some(shared) = &self.shared {
            shared.sender.remove_player(player);
        }
        lock(&self.players).remove(&player);
        for handle in self.levels.values() {
            handle.send(Job::Left(player));
        }
    }

    /// The session's values once the client constrained them: `getReadyPlayers` has the player from then on.
    fn effective_session(&self, player: PlayerId) -> Option<SessionConfig> {
        let client = self.sessions.get(&player.0).filter(|session| !session.closed)?.client_config?;
        Some(self.config.session().constrained_by(&client))
    }

    fn track_player(&self, player: &PlayerInfo) {
        if self.sessions.get(&player.id.0).is_none_or(|session| session.closed) {
            return;
        }
        let level = self.keys.get(&player.level.0).cloned().unwrap_or_default();
        let view = PlayerView { level, position: player.position, session: self.effective_session(player.id) };
        lock(&self.players).insert(player.id, view);
    }

    /// Where each player is, for the levels' distance checks and real-time updates.
    fn track_players(&mut self, ctx: &mut Ctx<'_, Self>) {
        for player in ctx.players() {
            self.track_player(&player);
        }
    }

    /// `serverChunkLoadEvent` and `serverChunkSaveEvent`: `applyChunkUpdate`, which binds DH's Chunky listener first.
    fn chunk_changed(&mut self, event: &ChunkEvent) {
        self.chunky.bound = true;
        if let Some(handle) = self.levels.get(&event.level.0) {
            handle.send(Job::Chunk(Arc::clone(&event.chunk)));
        }
    }
}

/// The mods `FabricMain.initializeModCompat` checks for, in its order.
const COMPATIBLE_MODS: [&[&str]; 7] = [&["starlight"], &["optifine"], &["bclib"], &["c2me"], &["imm_ptl_core", "immersive_portals", "immersive_portals_core"], &["chunky"], &["iris"]];
const PRESET: &str = "client.threadPresetSetting";
const PLAN: &str = "common.worldGenerator.generatorPlan";
const THREADS: &str = "common.multiThreading.numberOfThreads";
const RATIO: &str = "common.multiThreading.threadRunTimeRatio";

/// `ThreadPresetConfigEventHandler`'s presets: the thread count and run-time ratio each sets.
fn thread_presets() -> [(&'static str, i64, f64); 5] {
    let processors = std::thread::available_parallelism().map_or(1, |count| count.get()) as i64;
    let count = |percent: f64| ((processors as f64 * percent).ceil() as i64).clamp(1, processors);
    [("MINIMAL_IMPACT", count(0.1), 0.5), ("LOW_IMPACT", count(0.25), 1.0), ("BALANCED", count(0.5), 1.0), ("AGGRESSIVE", count(0.75), 1.0), ("I_PAID_FOR_THE_WHOLE_CPU", processors, 1.0)]
}

impl DistantHorizons {
    /// `applyPreset`: the preset's thread settings, saved, and the preset as the settings now match.
    fn apply_preset(&mut self, chosen: &str) {
        let Some(model) = self.model.as_mut() else {
            return;
        };
        let Some((_, threads, ratio)) = thread_presets().into_iter().find(|(name, _, _)| *name == chosen) else {
            return;
        };
        model.set(THREADS, toml::Value::Integer(threads));
        model.set(RATIO, toml::Value::String(commands::java_double(ratio)));
        apply_thread_preset(model, THREADS);
        let _ = std::fs::write(calcite_mod_api::config::path("").join(config_file::FILE), model.render());
        self.config = Config { api_plan: self.config.api_plan, ..Config::from_values(&model.values()) };
        self.share_config();
    }
}

/// `onConfigValueChanged` for the thread settings: the preset becomes the one that matches both, or `CUSTOM`.
fn apply_thread_preset(model: &mut config_file::Model, path: &str) {
    let presets = thread_presets();
    match path {
        THREADS | RATIO => {
            let threads = model.get(THREADS).and_then(toml::Value::as_integer).unwrap_or(0);
            let ratio = model.get(RATIO).and_then(toml::Value::as_str).and_then(|text| text.parse::<f64>().ok()).unwrap_or(0.0);
            let matched = presets.iter().find(|(_, preset_threads, preset_ratio)| *preset_threads == threads && (*preset_ratio - ratio).abs() < 1e-9).map_or("CUSTOM", |(name, _, _)| *name);
            model.set(PRESET, toml::Value::String(matched.to_owned()));
        }
        _ => {}
    }
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn send(ctx: &mut Ctx<'_, DistantHorizons>, player: PlayerId, message: &Message) {
    ctx.send_payload(player, CHANNEL, &message.encode());
}

/// A line from the player's Netty thread, where Fabric decodes payloads and fires `DISCONNECT`.
fn log_on_network_thread(ctx: &Ctx<'_, DistantHorizons>, player: PlayerId, level: LogLevel, message: &str) {
    match ctx.network_thread(player) {
        Some(thread) => ctx.remote().log(&thread, level, message),
        None => ctx.log(level, message),
    }
}

/// What `decodeMessage` logs for a message it cannot read: the exception, then the buffer as it was before reading.
fn log_decode_failure(ctx: &Ctx<'_, DistantHorizons>, player: PlayerId, exception: &str, data: &[u8]) {
    log_on_network_thread(ctx, player, LogLevel::Error, &format!("Failed to decode message\n{exception}"));
    log_on_network_thread(ctx, player, LogLevel::Error, &format!("Buffer: [{}]", protocol::Reader::new(data).describe()));
    let hex: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
    log_on_network_thread(ctx, player, LogLevel::Error, &format!("Buffer contents: [{hex}]"));
}

/// Where a level's database lives, relative to the server folder (`LocalSaveStructure`).
fn level_data_folder(level: &LevelId) -> String {
    let (namespace, path) = level.0.split_once(':').unwrap_or(("minecraft", &level.0));
    format!("./world/dimensions/{namespace}/{path}/data")
}
