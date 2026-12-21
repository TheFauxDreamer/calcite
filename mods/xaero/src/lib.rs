//! Xaero's Minimap 26.6.4 (`xaerominimap`) and Xaero's World Map 1.47.5 (`xaeroworldmap`), their server side rewritten
//! for Calcite, with XaeroLib 1.8.12 (`xaerolib`), which both carry nested.
//!
//! Both are client mods: they draw maps. On a server they add what a client cannot know by itself:
//! - XaeroLib's config channels (`xaerolib:main`): every mod keeps its options in a common config and in server config
//!   profiles under `config/xaero/`, and the server enforces a profile's values on its players. Operators of level 2
//!   and up see the profiles and edit them from the client.
//! - each map's handshake and rules (cave mode, the radar) whenever a player enters a level, and the world's map id from
//!   `xaeromap.txt`, so clients keep a map per world,
//! - players tracked on each other's maps, when `everyone_tracks_everyone` is on in `config/xaero/lib/common.cfg`.
//!
//! The mods' status effects come with the modpack's registries; the server gives them no behaviour of its own.
//!
//! The packets, files and log lines are the originals'. Where they differ:
//! - no permission mod Xaero knows runs here, so a player's enforced profile is always the default one, and editing
//!   takes operator level 2;
//! - creating a profile takes the same level the other edits do, and its id must be a plain file name: the original
//!   lets any client create one, under any path;
//! - a payload that does not decode is ignored, where Fabric disconnects the player;
//! - XaeroLib's second loading stage is logged with its first, as Calcite has no event before the world loads.

mod channel;
pub mod config;
mod java;
pub mod maps;
mod packets;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use calcite_mod_api::{Ctx, LogLevel, Mod, Payload, PlayerId, PlayerInfo, Registrar};

use channel::{Channel, ChannelSpec, Game, Lib};
use config::{Kind, OptionDef, Value};
use maps::{Legacy, Map, MapSide, Rules, minimap_options, world_map_options};

/// Log lines gathered where no server is at hand, to print once one is.
pub type Journal = Vec<(LogLevel, String)>;

pub const LIB_CHANNEL: &str = packets::CHANNEL;
const LIB_FOLDER: &str = "xaero/lib";
const MINIMAP_FOLDER: &str = "xaero/minimap";
const WORLD_MAP_FOLDER: &str = "xaero/world-map";
/// `LibPrimaryCommonConfigOptions`.
const ALLOW_INTERNET: &str = "allow_internet_access";
pub const EVERYONE_TRACKS_EVERYONE: &str = "everyone_tracks_everyone";
const EDIT_SERVER_PROFILES_NODE: &str = "edit_server_profiles_permission_node";
const MINIMAP_EFFECTS: &str = "register_minimap_status_effects";
const WORLD_MAP_EFFECTS: &str = "register_status_effects";

/// What the three mods share, as the originals share static state.
#[derive(Debug)]
pub struct Shared {
    /// The server's folder, which `config/` and `defaultconfigs/` are in.
    root: PathBuf,
    lib: Lib,
    minimap: MapSide,
    world_map: MapSide,
}

impl Shared {
    pub fn new(root: PathBuf) -> Shared {
        Shared { root, lib: Lib::default(), minimap: MapSide::new(Map::Minimap), world_map: MapSide::new(Map::WorldMap) }
    }

    /// The value of an option of a channel's common config.
    pub fn primary_value(&self, channel: &str, option: &str) -> Option<Value> {
        self.lib.channel(channel)?.primary_value(option).cloned()
    }

    /// The value the default enforced profile of a channel holds for an option.
    pub fn enforced_value(&self, channel: &str, option: &str) -> Option<Value> {
        self.lib.channel(channel)?.enforced_value(option).cloned()
    }
}

/// The state the mods in this build share, in the server's folder.
pub fn shared() -> Arc<Mutex<Shared>> {
    static SHARED: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
    SHARED.get_or_init(|| Arc::new(Mutex::new(Shared::new(PathBuf::new())))).clone()
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn flush<M>(ctx: &Ctx<'_, M>, journal: Journal) {
    for (level, line) in journal {
        ctx.log(level, &line);
    }
}

fn now_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// XaeroLib: the config channels, their sync, and the handshakes.
pub struct XaeroLib {
    shared: Arc<Mutex<Shared>>,
}

impl Default for XaeroLib {
    fn default() -> XaeroLib {
        XaeroLib::with(shared())
    }
}

impl XaeroLib {
    pub fn with(shared: Arc<Mutex<Shared>>) -> XaeroLib {
        XaeroLib { shared }
    }

    /// Runs a sync on the shared state with the server at hand, then prints what it logged.
    fn sync(&self, ctx: &mut Ctx<'_, XaeroLib>, work: impl FnOnce(&mut Lib, &mut Game<'_>)) {
        let mut journal = Journal::new();
        {
            let mut shared = lock(&self.shared);
            let mut game = Game { server: ctx.server(), journal: &mut journal };
            work(&mut shared.lib, &mut game);
        }
        flush(ctx, journal);
    }
}

impl Mod for XaeroLib {
    fn id(&self) -> &'static str {
        "xaerolib"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        let mut journal = Journal::new();
        {
            let mut shared = lock(&self.shared);
            let spec = ChannelSpec {
                id: LIB_CHANNEL,
                folder: LIB_FOLDER,
                enforced_node: "xaero.lib.enforced_server_profile",
                primary: vec![
                    OptionDef::boolean(ALLOW_INTERNET, true).build(),
                    OptionDef::boolean(EVERYONE_TRACKS_EVERYONE, false).build(),
                    OptionDef::plain(EDIT_SERVER_PROFILES_NODE, Kind::Text(500), Value::Text("xaero.lib.edit_server_profiles".to_owned())).build(),
                ],
                profiled: Vec::new(),
            };
            let root = shared.root.clone();
            let channel = Channel::register(spec, &root, &mut journal);
            shared.lib.add_channel(channel);
        }
        for line in ["Loading XaeroLib common 1/2!", "Loading XaeroLib server 1/2!", "Loading XaeroLib common 2/2!", "Loading XaeroLib server 2/2!"] {
            journal.push((LogLevel::Info, line.to_owned()));
        }
        for (level, line) in journal {
            registrar.log(level, line);
        }
        registrar.on_player_placed(|lib: &mut XaeroLib, ctx: &mut Ctx<'_, XaeroLib>, player: &PlayerInfo| {
            lib.sync(ctx, |state, game| state.logged_in(game, player));
        });
        registrar.on_send_level_info(|lib: &mut XaeroLib, ctx: &mut Ctx<'_, XaeroLib>, player: &PlayerInfo| {
            lib.sync(ctx, |_, game| Lib::send_level_info(game, player.id));
        });
        registrar.on_player_tick(|lib: &mut XaeroLib, ctx: &mut Ctx<'_, XaeroLib>, player: &PlayerInfo| {
            lib.sync(ctx, |state, game| state.player_tick(game, player));
        });
        registrar.on_op_change(|lib: &mut XaeroLib, _: &mut Ctx<'_, XaeroLib>, player: &PlayerId| {
            lock(&lib.shared).lib.op_changed(*player);
        });
        registrar.on_payload(LIB_CHANNEL, |lib: &mut XaeroLib, ctx: &mut Ctx<'_, XaeroLib>, payload: &Payload| {
            lib.sync(ctx, |state, game| state.receive(game, &payload.player, &payload.data));
        });
        registrar.on_disconnect(|lib: &mut XaeroLib, _: &mut Ctx<'_, XaeroLib>, player: &PlayerInfo| {
            lock(&lib.shared).lib.left(player.id);
        });
    }
}

/// What a map mod registers: its channel, its options and its old settings file.
struct MapSpec {
    map: Map,
    name: &'static str,
    folder: &'static str,
    enforced_node: &'static str,
    effects_option: &'static str,
    legacy_file: &'static str,
    profiled: fn() -> Vec<OptionDef>,
    cave_mode: &'static str,
    cave_dimensions: &'static str,
    radar: Option<&'static str>,
}

const MINIMAP: MapSpec = MapSpec {
    map: Map::Minimap,
    name: "Xaero's Minimap",
    folder: MINIMAP_FOLDER,
    enforced_node: "xaero.minimap.enforced_server_profile",
    effects_option: MINIMAP_EFFECTS,
    legacy_file: "xaerominimap-common.txt",
    profiled: minimap_options::profiled,
    cave_mode: minimap_options::CAVE_MODE_ALLOWED,
    cave_dimensions: minimap_options::CAVE_MODE_ALLOWED_DIMENSIONS,
    radar: Some(minimap_options::DISPLAY_RADAR),
};

const WORLD_MAP: MapSpec = MapSpec {
    map: Map::WorldMap,
    name: "Xaero's World Map",
    folder: WORLD_MAP_FOLDER,
    enforced_node: "xaero.world_map.enforced_server_profile",
    effects_option: WORLD_MAP_EFFECTS,
    legacy_file: "xaeroworldmap-common.txt",
    profiled: world_map_options::profiled,
    cave_mode: world_map_options::CAVE_MODE_ALLOWED,
    cave_dimensions: world_map_options::CAVE_MODE_ALLOWED_DIMENSIONS,
    radar: None,
};

/// One of the map mods.
pub struct MapMod {
    shared: Arc<Mutex<Shared>>,
    spec: &'static MapSpec,
    /// Whether the old settings file asked for `everyone_tracks_everyone`, which the second loading stage turns on.
    everyone_from_legacy: bool,
    loaded_later: bool,
}

impl MapMod {
    pub fn minimap() -> MapMod {
        MapMod::with(shared(), Map::Minimap)
    }

    pub fn world_map() -> MapMod {
        MapMod::with(shared(), Map::WorldMap)
    }

    pub fn with(shared: Arc<Mutex<Shared>>, map: Map) -> MapMod {
        let spec = match map {
            Map::Minimap => &MINIMAP,
            Map::WorldMap => &WORLD_MAP,
        };
        MapMod { shared, spec, everyone_from_legacy: false, loaded_later: false }
    }

    fn side(shared: &mut Shared, map: Map) -> &mut MapSide {
        match map {
            Map::Minimap => &mut shared.minimap,
            Map::WorldMap => &mut shared.world_map,
        }
    }

    /// Registers the channel and reads the old settings file, if there is one.
    fn register(&mut self, journal: &mut Journal) {
        let spec = self.spec;
        let mut shared = lock(&self.shared);
        let root = shared.root.clone();
        let channel_spec = ChannelSpec {
            id: spec.map.channel(),
            folder: spec.folder,
            enforced_node: spec.enforced_node,
            primary: vec![OptionDef::boolean(spec.effects_option, true).build()],
            profiled: (spec.profiled)(),
        };
        let mut channel = Channel::register(channel_spec, &root, journal);
        if let Some(path) = maps::legacy_file(&root, spec.legacy_file) {
            let text = std::fs::read(&path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
            let legacy = Legacy::read(&text, spec.map == Map::Minimap);
            if legacy.radar_off
                && let Some(radar) = spec.radar
            {
                let _ = channel.set_enforced(radar, Value::Bool(false));
            }
            if let Some(effects) = legacy.register_effects {
                let _ = channel.set_primary(spec.effects_option, Value::Bool(effects));
            }
            match legacy.cave_mode() {
                Some(Ok(())) => {
                    let _ = channel.set_enforced(spec.cave_mode, Value::Bool(false));
                }
                Some(Err(dimensions)) => {
                    let _ = channel.set_enforced(spec.cave_dimensions, Value::IdSet(dimensions));
                }
                None => {}
            }
            channel.save_primary(journal);
            channel.save_enforced(journal);
            journal.push((LogLevel::Info, format!("Attempting to back up file {}", path.display())));
            if let Err(error) = config::cfg::backup_move(&path) {
                journal.push((LogLevel::Error, format!("Failed to back up {}: {error}", path.display())));
            }
            self.everyone_from_legacy = legacy.everyone_tracks_everyone;
        }
        if channel.primary_value(spec.effects_option).and_then(Value::as_bool) == Some(false) {
            journal.push((
                LogLevel::Warn,
                format!("{} is off in {}/common.cfg, but this build has the mod's status effects: extract the modpack again to leave them out", spec.effects_option, spec.folder),
            ));
        }
        shared.lib.add_channel(channel);
    }

    /// `tickServer`'s first start (`loadLaterServer`): the second loading stage.
    fn load_later(&mut self, ctx: &mut Ctx<'_, MapMod>) {
        if std::mem::replace(&mut self.loaded_later, true) {
            return;
        }
        ctx.log(LogLevel::Info, &format!("Loading {} - Stage 2/2 (Server)", self.spec.name));
        if self.everyone_from_legacy
            && let Some(lib) = lock(&self.shared).lib.channel_mut(LIB_CHANNEL)
        {
            let _ = lib.set_primary(EVERYONE_TRACKS_EVERYONE, Value::Bool(true));
        }
    }

    /// The start of `sendLevelInfo`: the handshake, the rules and the map id.
    fn send_level_info(&mut self, ctx: &mut Ctx<'_, MapMod>, player: &PlayerInfo) {
        let mut journal = Journal::new();
        {
            let mut shared = lock(&self.shared);
            let spec = self.spec;
            let rules = {
                let channel = shared.lib.channel(spec.map.channel()).expect("registered at init");
                Rules::from_profile(channel.enforced_value(spec.cave_mode), channel.enforced_value(spec.cave_dimensions), spec.radar.map(|radar| channel.enforced_value(radar)))
            };
            MapMod::side(&mut shared, spec.map).send_level_info(ctx.server(), &mut journal, player.id, rules);
        }
        flush(ctx, journal);
    }

    fn player_tick(&mut self, ctx: &mut Ctx<'_, MapMod>, player: &PlayerInfo) {
        let mut shared = lock(&self.shared);
        let everyone = shared.lib.channel(LIB_CHANNEL).and_then(|lib| lib.primary_value(EVERYONE_TRACKS_EVERYONE)).and_then(Value::as_bool).unwrap_or(false);
        let minimap_has_player = shared.minimap.has_mod(player.id);
        MapMod::side(&mut shared, self.spec.map).track(ctx.server(), player, now_millis(), everyone, minimap_has_player);
    }
}

impl Mod for MapMod {
    fn id(&self) -> &'static str {
        match self.spec.map {
            Map::Minimap => "xaerominimap",
            Map::WorldMap => "xaeroworldmap",
        }
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        let mut journal = Journal::new();
        self.register(&mut journal);
        journal.push((LogLevel::Info, format!("Loading {} - Stage 1/2 (Server)", self.spec.name)));
        for (level, line) in journal {
            registrar.log(level, line);
        }
        registrar.on_start_server_tick(MapMod::load_later);
        registrar.on_player_placed(|map: &mut MapMod, ctx: &mut Ctx<'_, MapMod>, player: &PlayerInfo| {
            let shared = lock(&map.shared);
            match map.spec.map {
                Map::Minimap => shared.minimap.logged_in(ctx.server(), player.id),
                Map::WorldMap => shared.world_map.logged_in(ctx.server(), player.id),
            }
        });
        registrar.on_send_level_info(MapMod::send_level_info);
        registrar.on_player_tick(MapMod::player_tick);
        registrar.on_payload(self.spec.map.channel(), |map: &mut MapMod, _: &mut Ctx<'_, MapMod>, payload: &Payload| {
            MapMod::side(&mut lock(&map.shared), map.spec.map).receive(payload.player.id, &payload.data);
        });
        registrar.on_disconnect(|map: &mut MapMod, _: &mut Ctx<'_, MapMod>, player: &PlayerInfo| {
            MapMod::side(&mut lock(&map.shared), map.spec.map).left(player.id);
        });
    }
}
