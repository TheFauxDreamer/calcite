use crate::text::Text;
use crate::types::{BlockPos, ItemSpec, LevelId, LogLevel, PlayerId, PlayerInfo, TitleTimes};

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
}
