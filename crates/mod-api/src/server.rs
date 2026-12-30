use crate::text::Text;
use crate::types::{BlockPos, BossBar, ItemSpec, LevelId, LogLevel, PlayerId, PlayerInfo, Spawn, TitleTimes, WorldBorder};

/// What a mod can ask of the server. Every callback reaches it through its [`Ctx`](crate::Ctx).
///
/// Calls run on the server thread, inside the tick, so their effects are in place when the call returns, except where a
/// method says otherwise.
pub trait Server {
    /// The players in the game, in the order they joined.
    fn players(&self) -> Vec<PlayerInfo>;

    fn player(&self, id: PlayerId) -> Option<PlayerInfo>;

    /// Finds a player in the game by name, ignoring case.
    fn player_by_name(&self, name: &str) -> Option<PlayerInfo>;

    /// A chat line only this player sees.
    fn send_message(&mut self, to: PlayerId, text: &Text);

    /// A line above this player's hotbar.
    fn send_action_bar(&mut self, to: PlayerId, text: &Text);

    fn send_title(&mut self, to: PlayerId, title: &Text, subtitle: Option<&Text>, times: TitleTimes);

    /// A chat line every player sees, also written to the server log.
    fn broadcast(&mut self, text: &Text);

    /// Writes a line to the server log.
    fn log(&self, level: LogLevel, message: &str);

    /// The dimensions this world has.
    fn levels(&self) -> Vec<LevelId>;

    /// The block state at a position, such as `minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]`,
    /// or `None` when the level does not exist or that chunk is not loaded.
    fn block(&self, level: &LevelId, pos: BlockPos) -> Option<String>;

    /// Places a block as `/setblock` does, with block entity data in command syntax if the state carries any.
    fn set_block(&mut self, level: &LevelId, pos: BlockPos, state: &str) -> Result<(), String>;

    /// Moves a player as `/tp` does, across dimensions too, before the call returns. Without a rotation the player keeps
    /// facing the same way.
    fn teleport(&mut self, player: PlayerId, level: &LevelId, position: [f64; 3], rotation: Option<[f32; 2]>) -> Result<(), String>;

    /// Gives items as `/give` does: whatever does not fit drops at the player's feet.
    fn give(&mut self, player: PlayerId, item: &ItemSpec) -> Result<(), String>;

    /// Disconnects a player with a reason. They leave at the end of this tick.
    fn kick(&mut self, player: PlayerId, reason: &Text);

    /// The operator level from `ops.json`, 0 to 4.
    fn op_level(&self, player: PlayerId) -> u8;

    /// The same answer as `Permissions.check(player, node, defaultRequiredLevel)` from fabric-permissions-api: what
    /// `permissions.toml` says about the node, or else whether the player's operator level reaches `default_level`.
    fn has_permission(&self, player: PlayerId, node: &str, default_level: u8) -> bool;

    /// Runs a command as the server console at operator level 4, without feedback in chat or the log. A command that
    /// does not parse comes back as vanilla's error text, and one that ran but did nothing as an error naming it.
    ///
    /// Called from inside a command, such as a mod command's executor, the command runs right after the current one
    /// finishes, as vanilla nests commands; it then always answers `Ok`.
    fn run_command(&mut self, command: &str) -> Result<(), String>;

    /// Ticks since the server started.
    fn tick_count(&self) -> u64;

    /// Sends bytes on a custom payload channel, as `ServerPlayNetworking.send` does. Clients without a mod that listens
    /// on the channel ignore it.
    fn send_payload(&mut self, to: PlayerId, channel: &str, data: &[u8]);

    /// `ServerPlayNetworking.unregisterReceiver` for one player: the client hears `minecraft:unregister` for the channel,
    /// and mods no longer get that player's payloads on it.
    fn unregister_channel(&mut self, player: PlayerId, channel: &str);

    /// The player's ender chest as vanilla stores it (`PlayerEnderChestContainer.storeAsSlots`): a list with each filled
    /// slot's item and a `Slot` byte. `None` when the player is not in the game.
    fn ender_chest(&self, player: PlayerId) -> Option<calcite_nbt::Tag>;

    /// The world's folder, as `MinecraftServer.getWorldPath(LevelResource.ROOT)` gives it: `level-name` under the
    /// server's folder, such as `./world`.
    fn world_dir(&self) -> std::path::PathBuf;

    /// Loads a chunk to full status, generating what it lacks, with a ticket of its own at radius 0, as a Fabric mod
    /// does with its own `TicketType` and `ServerChunkCache.getChunkFutureMainThread`. The answer names the request;
    /// [`Registrar::on_chunk_loaded`](crate::Registrar::on_chunk_loaded) says when it is done, and the server then
    /// removes the ticket. `None` when there is no such level.
    fn load_chunk(&mut self, level: &LevelId, x: i32, z: i32) -> Option<u64>;

    /// Whether a chunk is loaded at full status right now (`ChunkHolder.getLatestStatus() == FULL`).
    fn chunk_loaded(&self, level: &LevelId, x: i32, z: i32) -> bool;

    /// The folder a level's region files are under (`DimensionType.getStorageFolder`), such as `./world/DIM-1`.
    fn level_dir(&self, level: &LevelId) -> Option<std::path::PathBuf>;

    fn world_border(&self, level: &LevelId) -> Option<WorldBorder>;

    fn spawn(&self) -> Spawn;

    /// `max-world-size` from `server.properties`.
    fn max_world_size(&self) -> i32;

    /// The game's data version, which chunks are saved with.
    fn data_version(&self) -> i32;

    /// Shows a boss bar the mod keeps by `id`, made the first time: applies whether it is visible, then adds or
    /// removes each player in `viewers`, in order (`ServerBossEvent.addPlayer` / `removePlayer`), then its name and
    /// progress, each sending what vanilla sends.
    fn show_boss_bar(&mut self, id: u128, bar: &BossBar, viewers: &[(PlayerId, bool)]);

    /// `ServerBossEvent.removeAllPlayers`, and the bar is forgotten.
    fn remove_boss_bar(&mut self, id: u128);

    /// `server-ip` from `server.properties`, empty when unset.
    fn server_ip(&self) -> String {
        String::new()
    }

    /// The port the game listens on: `server-port`, or the one bound.
    fn server_port(&self) -> u16 {
        25565
    }

    /// `online-mode` from `server.properties`: whether players are authenticated.
    fn online_mode(&self) -> bool {
        true
    }

    /// `player.getDisplayName()`: the name with its team's formatting, and the hover and click vanilla gives it.
    fn display_name(&self, player: PlayerId) -> Option<Text> {
        self.player(player).map(|info| Text::literal(info.name))
    }

    /// `dispatcher.getSmartUsage(root.getChild(command), source)`: one line per child the source may use, without
    /// the command's own name, as `/help <command>` shows them.
    fn command_usage(&self, _command: &str, _source: &crate::command::CommandSource) -> Vec<String> {
        Vec::new()
    }

    /// The Netty thread that reads this player's packets, such as `Netty Epoll IO #1`, for what a mod logs where Fabric
    /// runs it there: payload decoding, and `DISCONNECT`, during which the player still has one.
    fn network_thread(&self, _player: PlayerId) -> Option<String> {
        None
    }

    /// The level's `DimensionType.coordinateScale`: 8 in the Nether, 1 in the vanilla others.
    fn coordinate_scale(&self, _level: &LevelId) -> f64 {
        1.0
    }

    /// `BiomeManager.obfuscateSeed(seed)`: the hashed world seed vanilla sends clients.
    fn hashed_seed(&self) -> i64 {
        0
    }

    /// Every block state, indexed by the ids [`ChunkData::block`](crate::ChunkData::block) gives.
    fn block_states(&self) -> Vec<crate::BlockStateInfo> {
        Vec::new()
    }

    /// The biome registry's names, indexed by the ids [`ChunkData::biome`](crate::ChunkData::biome) gives.
    fn biome_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The level's `DimensionType.hasSkyLight`.
    fn has_sky_light(&self, _level: &LevelId) -> bool {
        true
    }

    /// The level's lowest block y and its height in blocks (`getMinY`, `getHeight`).
    fn level_bounds(&self, _level: &LevelId) -> Option<(i32, i32)> {
        None
    }

    /// The level's saved chunks, for a mod's own threads to read.
    fn saved_chunks(&self, _level: &LevelId) -> Option<std::sync::Arc<dyn crate::SavedChunks>> {
        None
    }

    /// How long ago the player last moved, clicked, typed or did anything else that keeps vanilla's
    /// `player-idle-timeout` from ending, or `None` when they are not in the game.
    fn idle_time(&self, _player: PlayerId) -> Option<std::time::Duration> {
        None
    }

    /// `player.experienceLevel`: the player's experience level, or `None` when they are not in the game.
    fn experience_level(&self, _player: PlayerId) -> Option<i32> {
        None
    }

    /// `player.giveExperienceLevels(-levels)`, as `/xp add <player> -<levels> levels` does: the level never goes below 0.
    /// `false` when the player is not in the game.
    fn take_experience_levels(&mut self, _player: PlayerId, _levels: i32) -> bool {
        false
    }

    /// Hands a mod's [`Signal`](crate::Signal) to the other mods that listen for it, at once: see
    /// [`Ctx::signal`](crate::Ctx::signal).
    fn signal(&mut self, _signal: &crate::Signal) {}

    /// A handle a mod's own threads keep, to reach players while the server thread is busy: see [`Remote`].
    fn remote(&self) -> std::sync::Arc<dyn Remote> {
        std::sync::Arc::new(Unreachable)
    }
}

/// What threads a mod starts may do without waiting for the server thread, as a Fabric mod does from threads of its
/// own: Netty sends a packet from any thread. A player who is not in the game, or has left, gets nothing.
pub trait Remote: Send + Sync {
    /// `ServerPlayNetworking.send`: a custom payload, sent at once.
    fn send_payload(&self, to: PlayerId, channel: &str, data: &[u8]);

    /// `sendOverlayMessage`: a line above the hotbar, sent at once.
    fn send_action_bar(&self, to: PlayerId, text: &Text);

    /// `sendSystemMessage`, or with `feedback`, `sendSuccess` to the player as a command's source. The server thread
    /// sends it as soon as it is free, as vanilla needs it to know whether the player shows chat and, for feedback,
    /// whether `sendCommandFeedback` is on.
    fn send_message(&self, to: PlayerId, text: &Text, feedback: bool);

    /// Writes a line to the server log as the named thread, as a thread of a Fabric mod logs under its own name.
    fn log(&self, thread: &str, level: LogLevel, message: &str);
}

/// The [`Remote`] of a server that has none: it drops everything.
struct Unreachable;

impl Remote for Unreachable {
    fn send_payload(&self, _: PlayerId, _: &str, _: &[u8]) {}

    fn send_action_bar(&self, _: PlayerId, _: &Text) {}

    fn send_message(&self, _: PlayerId, _: &Text, _: bool) {}

    fn log(&self, _: &str, _: LogLevel, _: &str) {}
}
