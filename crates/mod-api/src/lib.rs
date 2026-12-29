//! Server-side mods for Calcite, shaped like Fabric API.
//!
//! A mod is a struct that implements [`Mod`]. Its `init` registers callbacks on the [`Registrar`], with methods named
//! after the Fabric API event they match: `on_join` is `ServerPlayConnectionEvents.JOIN`, `on_use_block` is
//! `UseBlockCallback`, and so on. Every callback gets the mod itself as `&mut self`, so state lives in plain fields, and a
//! [`Ctx`], which reaches the server through [`Server`] and can schedule work for later ticks.
//!
//! ```
//! use calcite_mod_api::{Ctx, Mod, PlayerInfo, Registrar, Text};
//!
//! #[derive(Default)]
//! struct Welcome {
//!     greeted: u32,
//! }
//!
//! impl Mod for Welcome {
//!     fn id(&self) -> &'static str {
//!         "welcome"
//!     }
//!
//!     fn init(&mut self, registrar: &mut Registrar<Self>) {
//!         registrar.on_join(|welcome: &mut Welcome, ctx: &mut Ctx<Welcome>, player: &PlayerInfo| {
//!             welcome.greeted += 1;
//!             ctx.send_message(player.id, &Text::literal(format!("Welcome, {}!", player.name)));
//!         });
//!     }
//! }
//! ```
//!
//! Mods are compiled into the server: list them in `crates/mods` and build with `--features mods`.

mod command;
pub mod chunk;
pub mod config;
pub mod content;
pub mod events;
pub mod host;
mod server;
pub mod testing;
pub mod text;
mod types;

use std::ops::{Deref, DerefMut};

/// NBT, as the server reads and writes it: for data mods send in payloads or keep in files. `nbt::write_any(Some(&tag),
/// &mut bytes)` writes a payload's NBT the way `FriendlyByteBuf.writeNbt` does.
pub use calcite_nbt as nbt;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub use content::{DamageAnswer, ExperienceOrbRules, HeldItem, MinecartSpeed, Orb, PlayerDamage, block_name, block_property};
pub use command::{
    ArgType, ArgValue, CommandContext, CommandError, CommandResult, CommandSource, CommandSpec, Node, Requirement, SuggestionProvider, SuggestionRequest, Suggested, argument,
    literal,
};
pub use chunk::{BlockStateInfo, ChunkData, ChunkSnapshot, SavedChunk, SavedChunks};
pub use events::{AttackBlock, AttackEntity, BlockBreak, ChatDelivery, ChatMessage, ChunkEvent, ChunkLoaded, EntityInfo, Login, OutgoingChat, Payload, Signal, UseBlock, UseEntity, UseItem};
pub use server::{Remote, Server};
pub use text::{Color, Text};
pub use types::{ActionResult, BlockPos, BossBar, BossBarColor, Direction, GameMode, Hand, ItemSpec, LevelId, LogLevel, PlayerId, PlayerInfo, Spawn, TitleTimes, WorldBorder};

/// A server-side mod: Fabric's `ModInitializer`.
pub trait Mod: Send + Sized + 'static {
    /// The mod's id: lowercase letters, digits, `_`, `-` and `.`. It names the mod's saved data file and, by convention,
    /// starts its permission nodes.
    fn id(&self) -> &'static str;

    /// Registers the mod's events and commands. Runs once, before the world loads, so the server is not reachable yet.
    fn init(&mut self, registrar: &mut Registrar<Self>);
}

/// Prepares a mod for the server: runs its `init` and keeps what it registered.
pub fn load<M: Mod>(mut state: M) -> Box<dyn host::Loaded> {
    let mut registrar = Registrar::new();
    state.init(&mut registrar);
    Box::new(host::LoadedMod::new(state, registrar))
}

type Callback<M, E, R> = Box<dyn FnMut(&mut M, &mut Ctx<'_, M>, &E) -> R + Send>;
type Plain<M> = Box<dyn FnMut(&mut M, &mut Ctx<'_, M>) + Send>;
pub(crate) type Task<M> = (u64, Box<dyn FnOnce(&mut M, &mut Ctx<'_, M>) + Send>);

pub(crate) struct Listeners<M> {
    pub(crate) server_started: Vec<Plain<M>>,
    pub(crate) server_stopping: Vec<Plain<M>>,
    pub(crate) server_starting: Vec<Plain<M>>,
    pub(crate) server_stopped: Vec<Plain<M>>,
    pub(crate) start_tick: Vec<Plain<M>>,
    pub(crate) end_tick: Vec<Plain<M>>,
    pub(crate) join: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) disconnect: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) before_block_break: Vec<Callback<M, BlockBreak, bool>>,
    pub(crate) after_block_break: Vec<Callback<M, BlockBreak, ()>>,
    pub(crate) attack_block: Vec<Callback<M, AttackBlock, ActionResult>>,
    pub(crate) use_block: Vec<Callback<M, UseBlock, ActionResult>>,
    pub(crate) use_item: Vec<Callback<M, UseItem, ActionResult>>,
    pub(crate) use_entity: Vec<Callback<M, UseEntity, ActionResult>>,
    pub(crate) attack_entity: Vec<Callback<M, AttackEntity, ActionResult>>,
    pub(crate) allow_chat: Vec<Callback<M, ChatMessage, bool>>,
    pub(crate) chat: Vec<Callback<M, ChatMessage, ()>>,
    pub(crate) send_chat: Vec<Callback<M, OutgoingChat, ChatDelivery>>,
    pub(crate) allow_login: Vec<Callback<M, Login, Option<Text>>>,
    pub(crate) payloads: Vec<(String, Callback<M, Payload, ()>)>,
    pub(crate) connection_channels: Vec<String>,
    pub(crate) ender_chest_changed: Vec<Callback<M, PlayerId, ()>>,
    pub(crate) change_level: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) send_level_info: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) placed: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) removed: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) player_tick: Vec<Callback<M, PlayerInfo, ()>>,
    pub(crate) op_changed: Vec<Callback<M, PlayerId, ()>>,
    pub(crate) chunk_loaded: Vec<Callback<M, ChunkLoaded, ()>>,
    pub(crate) chunk_load: Vec<Callback<M, ChunkEvent, ()>>,
    pub(crate) chunk_save: Vec<Callback<M, ChunkEvent, ()>>,
    pub(crate) signals: Vec<(String, Callback<M, Signal, ()>)>,
    pub(crate) chat_session: Vec<Callback<M, PlayerInfo, ()>>,
}

impl<M> Default for Listeners<M> {
    fn default() -> Listeners<M> {
        Listeners {
            server_started: Vec::new(),
            server_stopping: Vec::new(),
            server_starting: Vec::new(),
            server_stopped: Vec::new(),
            start_tick: Vec::new(),
            end_tick: Vec::new(),
            join: Vec::new(),
            disconnect: Vec::new(),
            before_block_break: Vec::new(),
            after_block_break: Vec::new(),
            attack_block: Vec::new(),
            use_block: Vec::new(),
            use_item: Vec::new(),
            use_entity: Vec::new(),
            attack_entity: Vec::new(),
            allow_chat: Vec::new(),
            chat: Vec::new(),
            send_chat: Vec::new(),
            allow_login: Vec::new(),
            payloads: Vec::new(),
            connection_channels: Vec::new(),
            ender_chest_changed: Vec::new(),
            change_level: Vec::new(),
            send_level_info: Vec::new(),
            placed: Vec::new(),
            removed: Vec::new(),
            player_tick: Vec::new(),
            op_changed: Vec::new(),
            chunk_loaded: Vec::new(),
            chunk_load: Vec::new(),
            chunk_save: Vec::new(),
            signals: Vec::new(),
            chat_session: Vec::new(),
        }
    }
}

pub(crate) trait SavedField<M>: Send {
    fn load(&self, state: &mut M, json: &str) -> Result<(), String>;
    fn reset(&self, state: &mut M);
    fn save(&self, state: &mut M) -> Result<String, String>;
}

struct Lens<F> {
    field: F,
}

impl<M, T, F> SavedField<M> for Lens<F>
where
    T: Serialize + DeserializeOwned + Default,
    F: Fn(&mut M) -> &mut T + Send,
{
    fn load(&self, state: &mut M, json: &str) -> Result<(), String> {
        *(self.field)(state) = serde_json::from_str(json).map_err(|error| error.to_string())?;
        Ok(())
    }

    fn reset(&self, state: &mut M) {
        *(self.field)(state) = T::default();
    }

    fn save(&self, state: &mut M) -> Result<String, String> {
        serde_json::to_string_pretty((self.field)(state)).map_err(|error| error.to_string())
    }
}

/// Where a mod registers its events and commands, during [`Mod::init`].
pub struct Registrar<M> {
    pub(crate) listeners: Listeners<M>,
    pub(crate) commands: Vec<CommandSpec>,
    pub(crate) executors: Vec<command::Executor<M>>,
    pub(crate) saved: Option<Box<dyn SavedField<M>>>,
    pub(crate) status_fields: Vec<(String, serde_json::Value)>,
    pub(crate) unsigned_chat: bool,
    pub(crate) unsigned_chat_only: bool,
    pub(crate) status_logs: Vec<String>,
    pub(crate) content: content::Content,
    pub(crate) startup_log: Vec<(LogLevel, String)>,
}

impl<M: 'static> Registrar<M> {
    fn new() -> Registrar<M> {
        Registrar {
            listeners: Listeners::default(),
            commands: Vec::new(),
            executors: Vec::new(),
            saved: None,
            status_fields: Vec::new(),
            unsigned_chat: false,
            unsigned_chat_only: false,
            status_logs: Vec::new(),
            content: content::Content::default(),
            startup_log: Vec::new(),
        }
    }

    /// Logs a line while the mod loads, as a Fabric mod logs from `onInitialize`: the line is printed as written, as a
    /// Fabric mod's own logger adds no name to it, once `init` returns and before the world loads.
    pub fn log(&mut self, level: LogLevel, message: impl Into<String>) {
        self.startup_log.push((level, message.into()));
    }

    /// `ServerLifecycleEvents.SERVER_STARTED`: the world is loaded and the server is about to tick. Saved data is loaded
    /// by then.
    pub fn on_server_started(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.server_started.push(Box::new(callback));
    }

    /// `ServerLifecycleEvents.SERVER_STARTING` and `ServerLevelEvents.LOAD` for each level, as one event: the levels are
    /// loaded and the server is about to report "Done". What a mod logs here comes before that line.
    pub fn on_server_starting(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.server_starting.push(Box::new(callback));
    }

    /// `ServerLevelEvents.UNLOAD` for each level and `ServerLifecycleEvents.SERVER_STOPPED`, as one event: the world is
    /// saved and the server is about to exit.
    pub fn on_server_stopped(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.server_stopped.push(Box::new(callback));
    }

    /// `ServerLifecycleEvents.SERVER_STOPPING`: the server stopped ticking and is about to save and close. Saved data is
    /// written after this.
    pub fn on_server_stopping(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.server_stopping.push(Box::new(callback));
    }

    /// `ServerTickEvents.START_SERVER_TICK`
    pub fn on_start_server_tick(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.start_tick.push(Box::new(callback));
    }

    /// `ServerTickEvents.END_SERVER_TICK`
    pub fn on_end_server_tick(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        self.listeners.end_tick.push(Box::new(callback));
    }

    /// `ServerPlayConnectionEvents.JOIN`: the player is in the world and other players see them.
    pub fn on_join(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.join.push(Box::new(callback));
    }

    /// `ServerPlayConnectionEvents.DISCONNECT`: the player is leaving. They are no longer in [`Server::players`].
    pub fn on_disconnect(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.disconnect.push(Box::new(callback));
    }

    /// `PlayerBlockBreakEvents.BEFORE`: return `false` to keep the block. It runs when the player starts hitting the
    /// block and again when they finish, so a refused block never even shows cracks.
    pub fn on_before_block_break(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &BlockBreak) -> bool + Send + 'static) {
        self.listeners.before_block_break.push(Box::new(callback));
    }

    /// `PlayerBlockBreakEvents.AFTER`: the block is gone. Runs later in the same tick.
    pub fn on_after_block_break(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &BlockBreak) + Send + 'static) {
        self.listeners.after_block_break.push(Box::new(callback));
    }

    /// `AttackBlockCallback`: a player starts hitting a block. Anything but `Pass` cancels the hit.
    pub fn on_attack_block(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &AttackBlock) -> ActionResult + Send + 'static) {
        self.listeners.attack_block.push(Box::new(callback));
    }

    /// `UseBlockCallback`: right-clicking a block, which covers placing blocks, opening containers and pressing buttons.
    /// Anything but `Pass` cancels the use.
    pub fn on_use_block(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &UseBlock) -> ActionResult + Send + 'static) {
        self.listeners.use_block.push(Box::new(callback));
    }

    /// `UseItemCallback`: right-clicking with an item in the air. Anything but `Pass` cancels the use.
    pub fn on_use_item(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &UseItem) -> ActionResult + Send + 'static) {
        self.listeners.use_item.push(Box::new(callback));
    }

    /// `UseEntityCallback`: right-clicking an entity. Anything but `Pass` cancels the interaction.
    pub fn on_use_entity(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &UseEntity) -> ActionResult + Send + 'static) {
        self.listeners.use_entity.push(Box::new(callback));
    }

    /// `AttackEntityCallback`: hitting an entity. Anything but `Pass` cancels the attack.
    pub fn on_attack_entity(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &AttackEntity) -> ActionResult + Send + 'static) {
        self.listeners.attack_entity.push(Box::new(callback));
    }

    /// `ServerMessageEvents.ALLOW_CHAT_MESSAGE`: return `false` to stop a chat message from going out. The message cannot
    /// be changed, because chat is signed; to show it differently, refuse it and send your own text with
    /// [`Server::broadcast`].
    pub fn on_allow_chat_message(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &ChatMessage) -> bool + Send + 'static) {
        self.listeners.allow_chat.push(Box::new(callback));
    }

    /// `ServerMessageEvents.CHAT_MESSAGE`: a chat message went out to everyone.
    pub fn on_chat_message(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &ChatMessage) + Send + 'static) {
        self.listeners.chat.push(Box::new(callback));
    }

    /// A signed chat message is about to go to one player. Answer [`ChatDelivery::Unsigned`] or
    /// [`ChatDelivery::System`] to send it in a form their client cannot report; [`ChatDelivery::Signed`] lets it through.
    /// The first mod that answers otherwise decides. Fabric API has no event for this; Fabric mods such as No Chat
    /// Reports mix into `ServerGamePacketListenerImpl.sendPlayerChatMessage`.
    ///
    /// Messages the server's text filter changed for this player always go out signed, so filtered words never leak.
    pub fn on_send_chat_message(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &OutgoingChat) -> ChatDelivery + Send + 'static) {
        self.listeners.send_chat.push(Box::new(callback));
    }

    /// A player is about to enter the world, after the server's own checks let them in. Answer a reason to turn them
    /// away with it: they never join, so nobody sees them come and go. The first mod that gives a reason decides.
    /// Fabric API has no event for this; Fabric mods mix into `PlayerList.canPlayerLogin`.
    ///
    /// During the call [`Server::has_permission`] knows the player, by name too.
    pub fn on_allow_login(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &Login) -> Option<Text> + Send + 'static) {
        self.listeners.allow_login.push(Box::new(callback));
    }

    /// Adds a field to the JSON the server answers status pings with, the server list's view of it. No Chat Reports adds
    /// `"preventsChatReports": true`. Fields vanilla writes itself cannot be replaced.
    pub fn status_field(&mut self, name: impl Into<String>, value: serde_json::Value) {
        self.status_fields.push((name.into(), value));
    }

    /// Logs a line each time the server answers a status ping, from the thread that answers it: No Chat Reports' debug
    /// log as it adds its field (`MixinJsonByteBufCodec`).
    pub fn log_status_replies(&mut self, line: impl Into<String>) {
        self.status_logs.push(line.into());
    }

    /// Lets players send unsigned chat whatever `enforce-secure-profile` says in `server.properties`, as No Chat Reports
    /// does: the setting reads as `false` while the server runs. The file is not changed.
    pub fn allow_unsigned_chat(&mut self) {
        self.unsigned_chat = true;
    }

    /// No chat is signed while the server runs, as No Chat Reports' Mixins on the packets' `handle` and on
    /// `PlayerList.verifyChatTrusted` make it: chat session updates are ignored (a mod hears of them with
    /// [`on_chat_session`](Self::on_chat_session)), chat and signed commands arrive with their signatures taken off, and
    /// all chat counts as trusted, so the console marks none `[Not Secure]`.
    pub fn unsigned_chat_only(&mut self) {
        self.unsigned_chat_only = true;
    }

    /// A player's client sent a chat session update, which [`unsigned_chat_only`](Self::unsigned_chat_only) keeps the
    /// server from taking: a vanilla client does, a client with No Chat Reports does not.
    pub fn on_chat_session(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.chat_session.push(Box::new(callback));
    }

    /// A modded block that vanilla code should take for a vanilla one, as a Mixin wrapping `state.is(Blocks.X)` does:
    /// Copper Rails makes minecarts treat `copper_rails:copper_powered_rail` as `minecraft:powered_rail`. Only checks
    /// that name the vanilla block go through this; the modded block's own behaviour already comes from the vanilla class
    /// it extends. Unknown names are logged and ignored.
    pub fn block_behaves_like(&mut self, block: impl Into<String>, vanilla: impl Into<String>) {
        self.content.behaves_like.push((block.into(), vanilla.into()));
    }

    /// A Mixin into `AbstractMinecart.getMaxSpeed` and the minecart behaviours' `getMaxSpeed`: answers a cart's top
    /// speed, blocks per tick, from the speed the game would use. It runs inside the minecart's tick, so it cannot reach
    /// the server; see [`content`].
    pub fn minecart_max_speed(&mut self, hook: impl Fn(&MinecartSpeed<'_>) -> f64 + Send + Sync + 'static) {
        self.content.minecart_speed.push(std::sync::Arc::new(hook));
    }

    /// A Mixin changing the `0.06` push a powered rail gives a moving cart in `OldMinecartBehavior.moveAlongTrack`:
    /// answers the push from the rail's state and the game's push.
    pub fn powered_rail_push(&mut self, hook: impl Fn(&str, f64) -> f64 + Send + Sync + 'static) {
        self.content.rail_push.push(std::sync::Arc::new(hook));
    }

    /// Mixins on `ExperienceOrb`: how orbs merge, load and are picked up. See [`content::ExperienceOrbRules`].
    pub fn experience_orb_rules(&mut self, rules: impl content::ExperienceOrbRules + 'static) {
        self.content.orb_rules = Some(std::sync::Arc::new(rules));
    }

    /// A Mixin into `Player.actuallyHurt` after `getDamageAfterMagicAbsorb`, where Collective's `ON_LIVING_DAMAGE_CALC` runs
    /// for a player: answers the damage the player takes, and wear for an item in hand. Several mods' hooks run in turn,
    /// each on what the one before left. It runs inside the hit, so it cannot reach the server; see [`content`].
    pub fn player_damage(&mut self, hook: impl Fn(&content::PlayerDamage<'_>) -> content::DamageAnswer + Send + Sync + 'static) {
        self.content.player_damage.push(std::sync::Arc::new(hook));
    }

    /// A Mixin on `PlayerEnderChestContainer.setChanged`: a player's ender chest changed. It comes right after the packet,
    /// command or tick that changed it, once however many slots changed.
    pub fn on_ender_chest_changed(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerId) + Send + 'static) {
        self.listeners.ender_chest_changed.push(Box::new(callback));
    }

    /// `ServerEntityLevelChangeEvents.AFTER_PLAYER_CHANGE_LEVEL`: a player is now in another dimension, through a portal,
    /// a teleport or a respawn.
    pub fn on_player_change_level(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.change_level.push(Box::new(callback));
    }

    /// The start of `PlayerList.sendLevelInfo`, where mods inject to greet a player in a level: the server is about to send
    /// the world border, time, spawn and weather of the level the player joined, respawned or travelled into.
    pub fn on_send_level_info(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.send_level_info.push(Box::new(callback));
    }

    /// The end of `PlayerList.placeNewPlayer`, where mods inject to greet a player once the whole join is sent: after
    /// [`on_join`](Self::on_join), the level info, the effects and the inventory.
    pub fn on_player_placed(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.placed.push(Box::new(callback));
    }

    /// The start of `PlayerList.remove`, where mods inject to forget a leaving player: after the "left the game"
    /// message, once the player has stopped sleeping and before they are saved. The player is no longer in
    /// [`Server::players`].
    pub fn on_player_removed(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.removed.push(Box::new(callback));
    }

    /// The start of `Player.tick` for each player in the game, once a tick, where mods inject per-player work.
    pub fn on_player_tick(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerInfo) + Send + 'static) {
        self.listeners.player_tick.push(Box::new(callback));
    }

    /// The start of `PlayerList.op` and `PlayerList.deop` for a player in the game: their operator level is about to
    /// change, by a command or the management server.
    pub fn on_op_change(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &PlayerId) + Send + 'static) {
        self.listeners.op_changed.push(Box::new(callback));
    }

    /// A chunk asked for with [`Server::load_chunk`] reached full status: the moment the future of
    /// `ServerChunkCache.getChunkFutureMainThread` completes on the server thread.
    pub fn on_chunk_loaded(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &ChunkLoaded) + Send + 'static) {
        self.listeners.chunk_loaded.push(Box::new(callback));
    }

    /// `ServerChunkEvents.CHUNK_LOAD`: a chunk reached full status and joined its level, read from disk or generated.
    /// The event carries a frozen copy of its blocks for the mod's own threads.
    pub fn on_chunk_load(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &ChunkEvent) + Send + 'static) {
        self.listeners.chunk_load.push(Box::new(callback));
    }

    /// `ChunkMap.save` wrote a full chunk to disk (an autosave, an unload or `/save-all`), with a frozen copy of it as
    /// it was saved.
    pub fn on_chunk_save(&mut self, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &ChunkEvent) + Send + 'static) {
        self.listeners.chunk_save.push(Box::new(callback));
    }

    /// `FabricLoader.isModLoaded`: whether the server loads the mod with this id, whatever order they start in.
    pub fn mod_loaded(&self, id: &str) -> bool {
        host::mod_listed(id)
    }

    /// Another mod's [`Signal`] by that name, delivered while the sending mod is still in the call that sent it, as an
    /// event bus calls its subscribers: `ChunkyAPI.onGenerationProgress(listener)` is
    /// `on_signal("chunky:generation_progress", …)`.
    pub fn on_signal(&mut self, name: impl Into<String>, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &Signal) + Send + 'static) {
        self.listeners.signals.push((name.into(), Box::new(callback)));
    }

    /// `ServerPlayNetworking.registerGlobalReceiver`: bytes a client mod sent on a custom payload channel, such as
    /// `mymod:sync`.
    pub fn on_payload(&mut self, channel: impl Into<String>, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &Payload) + Send + 'static) {
        self.listeners.payloads.push((channel.into(), Box::new(callback)));
    }

    /// `ServerPlayNetworking.registerReceiver` for each connection at `ServerPlayConnectionEvents.INIT`: the same as
    /// [`on_payload`](Self::on_payload), except where the channel falls in `minecraft:register`, which lists a
    /// connection's own receivers after the global ones.
    pub fn on_connection_payload(&mut self, channel: impl Into<String>, callback: impl FnMut(&mut M, &mut Ctx<'_, M>, &Payload) + Send + 'static) {
        let channel = channel.into();
        self.listeners.connection_channels.push(channel.clone());
        self.listeners.payloads.push((channel, Box::new(callback)));
    }

    /// `CommandRegistrationCallback`: adds the command `name`, built by `build`.
    ///
    /// ```
    /// # use calcite_mod_api::{ArgType, Mod, Registrar};
    /// # #[derive(Default)] struct Counter { count: i32 }
    /// # impl Mod for Counter { fn id(&self) -> &'static str { "counter" }
    /// fn init(&mut self, registrar: &mut Registrar<Counter>) {
    ///     registrar.command("count", |count| {
    ///         count
    ///             .executes(|counter, _, context| {
    ///                 context.reply(format!("{}", counter.count));
    ///                 Ok(counter.count)
    ///             })
    ///             .argument("by", ArgType::Integer { min: Some(1), max: None }, |by| {
    ///                 by.requires_level(2).executes(|counter, _, context| {
    ///                     counter.count += context.integer("by")?;
    ///                     Ok(1)
    ///                 })
    ///             })
    ///     });
    /// }
    /// # }
    /// ```
    pub fn command(&mut self, name: impl Into<String>, build: impl FnOnce(Node<M>) -> Node<M>) {
        self.command_node(build(literal(name)));
    }

    /// Adds a command built with the free [`literal`] and [`argument`] functions, as Brigadier code reads.
    pub fn command_node(&mut self, root: Node<M>) {
        let spec = command::split(root, &mut self.executors);
        self.commands.push(spec);
    }

    /// Keeps a field of the mod in the world's save, as `<world>/data/calcite_mods/<mod id>.json`. It is read before
    /// `SERVER_STARTED` and written with every save, including autosaves and the save on stop. A mod has one such field;
    /// make it a struct to keep several things.
    pub fn saved_data<T, F>(&mut self, field: F)
    where
        T: Serialize + DeserializeOwned + Default + 'static,
        F: Fn(&mut M) -> &mut T + Send + 'static,
    {
        self.saved = Some(Box::new(Lens { field }));
    }
}

/// What a callback gets besides the mod itself: the server, through `Deref`, and the mod's scheduler.
pub struct Ctx<'a, M> {
    server: &'a mut dyn Server,
    mod_id: &'static str,
    tasks: &'a mut Vec<Task<M>>,
}

impl<'a, M> Ctx<'a, M> {
    pub(crate) fn new(server: &'a mut dyn Server, mod_id: &'static str, tasks: &'a mut Vec<Task<M>>) -> Ctx<'a, M> {
        Ctx { server, mod_id, tasks }
    }

    pub fn mod_id(&self) -> &'static str {
        self.mod_id
    }

    /// Runs `task` at the end of a later tick: 0 means the end of this one. It gets the mod and a fresh `Ctx`, like any
    /// callback. Tasks do not survive a restart.
    pub fn schedule(&mut self, delay_ticks: u32, task: impl FnOnce(&mut M, &mut Ctx<'_, M>) + Send + 'static) {
        let due = self.server.tick_count() + u64::from(delay_ticks);
        self.tasks.push((due, Box::new(task)));
    }

    /// Logs a line, marked with the mod's id.
    pub fn info(&self, message: &str) {
        self.server.log(LogLevel::Info, &format!("[{}] {message}", self.mod_id));
    }

    pub fn warn(&self, message: &str) {
        self.server.log(LogLevel::Warn, &format!("[{}] {message}", self.mod_id));
    }

    pub fn server(&mut self) -> &mut dyn Server {
        self.server
    }

    /// Announces `name` with `args` to the mods that listen for it ([`Registrar::on_signal`]), which run before this
    /// returns. The sending mod does not hear its own signals.
    pub fn signal(&mut self, name: &str, args: Vec<String>) {
        let signal = Signal { from: self.mod_id.to_owned(), name: name.to_owned(), args };
        self.server.signal(&signal);
    }
}

impl<'a, M> Deref for Ctx<'a, M> {
    type Target = dyn Server + 'a;

    fn deref(&self) -> &(dyn Server + 'a) {
        self.server
    }
}

impl<'a, M> DerefMut for Ctx<'a, M> {
    fn deref_mut(&mut self) -> &mut (dyn Server + 'a) {
        self.server
    }
}
