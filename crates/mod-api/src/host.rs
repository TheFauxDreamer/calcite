//! The side of the API the server drives. Mods do not need anything here.

use crate::command::{CommandContext, CommandResult, CommandSpec, Executor};
use crate::events::{AttackBlock, AttackEntity, BlockBreak, ChatDelivery, ChatMessage, Login, OutgoingChat, Payload, Signal, UseBlock, UseEntity, UseItem};
use crate::server::Server;
use crate::text::Text;
use crate::types::{ActionResult, PlayerId, PlayerInfo};
use crate::{Ctx, Listeners, Mod, Registrar, SavedField, Task};

/// The events that only inform.
pub enum Notice<'e> {
    ServerStarted,
    ServerStopping,
    ServerStarting,
    ServerStopped,
    StartTick,
    EndTick,
    Join(&'e PlayerInfo),
    Disconnect(&'e PlayerInfo),
    AfterBlockBreak(&'e BlockBreak),
    Chat(&'e ChatMessage),
    Payload(&'e Payload),
    EnderChestChanged(&'e PlayerId),
    ChangeLevel(&'e PlayerInfo),
    SendLevelInfo(&'e PlayerInfo),
    Placed(&'e PlayerInfo),
    Removed(&'e PlayerInfo),
    PlayerTick(&'e PlayerInfo),
    OpChanged(&'e PlayerId),
    ChunkLoaded(&'e crate::events::ChunkLoaded),
    ChunkLoad(&'e crate::events::ChunkEvent),
    ChunkSave(&'e crate::events::ChunkEvent),
    Signal(&'e Signal),
    ChatSession(&'e PlayerInfo),
}

/// The events a mod can veto with `false`.
pub enum Check<'e> {
    BeforeBlockBreak(&'e BlockBreak),
    AllowChat(&'e ChatMessage),
}

/// The events answered with an [`ActionResult`].
pub enum Action<'e> {
    AttackBlock(&'e AttackBlock),
    UseBlock(&'e UseBlock),
    UseItem(&'e UseItem),
    UseEntity(&'e UseEntity),
    AttackEntity(&'e AttackEntity),
}

/// The kinds of event, to skip work nobody listens for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    ServerStarted,
    ServerStopping,
    ServerStarting,
    ServerStopped,
    StartTick,
    EndTick,
    Join,
    Disconnect,
    BeforeBlockBreak,
    AfterBlockBreak,
    AttackBlock,
    UseBlock,
    UseItem,
    UseEntity,
    AttackEntity,
    AllowChat,
    Chat,
    SendChat,
    Payload,
    EnderChestChanged,
    ChangeLevel,
    SendLevelInfo,
    Placed,
    Removed,
    PlayerTick,
    OpChanged,
    ChunkLoaded,
    ChunkLoad,
    ChunkSave,
    Signal,
    ChatSession,
    AllowLogin,
}

impl Kind {
    pub const ALL: [Kind; 32] = [
        Kind::ServerStarted,
        Kind::ServerStopping,
        Kind::ServerStarting,
        Kind::ServerStopped,
        Kind::StartTick,
        Kind::EndTick,
        Kind::Join,
        Kind::Disconnect,
        Kind::BeforeBlockBreak,
        Kind::AfterBlockBreak,
        Kind::AttackBlock,
        Kind::UseBlock,
        Kind::UseItem,
        Kind::UseEntity,
        Kind::AttackEntity,
        Kind::AllowChat,
        Kind::Chat,
        Kind::SendChat,
        Kind::Payload,
        Kind::EnderChestChanged,
        Kind::ChangeLevel,
        Kind::SendLevelInfo,
        Kind::Placed,
        Kind::Removed,
        Kind::PlayerTick,
        Kind::OpChanged,
        Kind::ChunkLoaded,
        Kind::ChunkLoad,
        Kind::ChunkSave,
        Kind::Signal,
        Kind::ChatSession,
        Kind::AllowLogin,
    ];
}

static MOD_LIST: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// The ids of the mods the server loads, set before any of them runs `init`: what
/// [`Registrar::mod_loaded`](crate::Registrar::mod_loaded) answers from.
pub fn set_mod_list(ids: Vec<String>) {
    *MOD_LIST.write().unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
}

/// `FabricLoader.isModLoaded`, for the server.
pub fn is_mod_listed(id: &str) -> bool {
    mod_listed(id)
}

pub(crate) fn mod_listed(id: &str) -> bool {
    MOD_LIST.read().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|listed| listed == id)
}

/// A mod after `init`, as the server holds it.
pub trait Loaded: Send {
    fn id(&self) -> &'static str;

    /// The commands it registered, one tree per command.
    fn commands(&self) -> &[CommandSpec];

    fn listens(&self, kind: Kind) -> bool;

    /// The custom payload channels it receives on.
    fn channels(&self) -> Vec<String>;

    /// Those of [`channels`](Self::channels) it registers for each connection rather than globally.
    fn connection_channels(&self) -> Vec<String>;

    fn notify(&mut self, server: &mut dyn Server, notice: &Notice<'_>);

    /// `false` when one of its listeners refused.
    fn allow(&mut self, server: &mut dyn Server, check: &Check<'_>) -> bool;

    /// The first answer other than `Pass`, or `Pass`.
    fn act(&mut self, server: &mut dyn Server, action: &Action<'_>) -> ActionResult;

    fn execute(&mut self, server: &mut dyn Server, handler: usize, context: &mut CommandContext) -> CommandResult;

    /// How to send a signed chat message: the first answer other than `Signed`, or `Signed`.
    fn send_chat(&mut self, server: &mut dyn Server, chat: &OutgoingChat) -> ChatDelivery;

    /// Why a player may not enter the world, from the first listener that gives a reason.
    fn refuse_login(&mut self, server: &mut dyn Server, login: &Login) -> Option<Text>;

    /// Fields it adds to the status ping.
    fn status_fields(&self) -> &[(String, serde_json::Value)];

    /// Whether it lets players send unsigned chat.
    fn allows_unsigned_chat(&self) -> bool;

    /// The lines it logs as each status ping is answered.
    fn status_logs(&self) -> &[String];

    /// Whether it keeps all chat unsigned ([`Registrar::unsigned_chat_only`](crate::Registrar::unsigned_chat_only)).
    fn unsigned_chat_only(&self) -> bool;

    /// What it registered about modded content.
    fn content(&self) -> &crate::content::Content;

    /// The lines it logged from `init`, for the server to print; empty after the first call.
    fn take_startup_log(&mut self) -> Vec<(crate::LogLevel, String)>;

    /// Runs the tasks due by tick `now`.
    fn run_due(&mut self, server: &mut dyn Server, now: u64);

    fn has_saved_data(&self) -> bool;

    /// Reads the saved data, or resets it to its default with `None`. On an error the field keeps its default.
    fn load_saved(&mut self, json: Option<&str>) -> Result<(), String>;

    /// The saved data as JSON, if the mod has any.
    fn save(&mut self) -> Option<Result<String, String>>;
}

/// Whether a mod id is one this server accepts: it names a file and starts permission nodes.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.')) && !id.starts_with('.')
}

pub(crate) struct LoadedMod<M> {
    id: &'static str,
    state: M,
    listeners: Listeners<M>,
    commands: Vec<CommandSpec>,
    executors: Vec<Executor<M>>,
    saved: Option<Box<dyn SavedField<M>>>,
    tasks: Vec<Task<M>>,
    status_fields: Vec<(String, serde_json::Value)>,
    unsigned_chat: bool,
    unsigned_chat_only: bool,
    status_logs: Vec<String>,
    content: crate::content::Content,
    startup_log: Vec<(crate::LogLevel, String)>,
}

impl<M: Mod> LoadedMod<M> {
    pub(crate) fn new(state: M, registrar: Registrar<M>) -> LoadedMod<M> {
        LoadedMod {
            id: state.id(),
            state,
            listeners: registrar.listeners,
            commands: registrar.commands,
            executors: registrar.executors,
            saved: registrar.saved,
            tasks: Vec::new(),
            status_fields: registrar.status_fields,
            unsigned_chat: registrar.unsigned_chat,
            unsigned_chat_only: registrar.unsigned_chat_only,
            status_logs: registrar.status_logs,
            content: registrar.content,
            startup_log: registrar.startup_log,
        }
    }
}

macro_rules! each {
    ($self:ident, $server:ident, $list:ident, |$callback:ident, $state:ident, $ctx:ident| $body:expr) => {{
        let LoadedMod { id, state: $state, listeners, tasks, .. } = $self;
        let mut $ctx = Ctx::new($server, id, tasks);
        for $callback in &mut listeners.$list {
            $body;
        }
    }};
}

macro_rules! first {
    ($self:ident, $server:ident, $list:ident, $event:ident, $stop:expr, $default:expr) => {{
        let LoadedMod { id, state, listeners, tasks, .. } = $self;
        let mut ctx = Ctx::new($server, id, tasks);
        for callback in &mut listeners.$list {
            let answer = callback(state, &mut ctx, $event);
            if $stop(&answer) {
                return answer;
            }
        }
        $default
    }};
}

impl<M: Mod> Loaded for LoadedMod<M> {
    fn id(&self) -> &'static str {
        self.id
    }

    fn commands(&self) -> &[CommandSpec] {
        &self.commands
    }

    fn listens(&self, kind: Kind) -> bool {
        let listeners = &self.listeners;
        match kind {
            Kind::ServerStarted => !listeners.server_started.is_empty() || self.saved.is_some(),
            Kind::ServerStopping => !listeners.server_stopping.is_empty(),
            Kind::ServerStarting => !listeners.server_starting.is_empty(),
            Kind::ServerStopped => !listeners.server_stopped.is_empty(),
            Kind::StartTick => !listeners.start_tick.is_empty(),
            Kind::EndTick => !listeners.end_tick.is_empty(),
            Kind::Join => !listeners.join.is_empty(),
            Kind::Disconnect => !listeners.disconnect.is_empty(),
            Kind::BeforeBlockBreak => !listeners.before_block_break.is_empty(),
            Kind::AfterBlockBreak => !listeners.after_block_break.is_empty(),
            Kind::AttackBlock => !listeners.attack_block.is_empty(),
            Kind::UseBlock => !listeners.use_block.is_empty(),
            Kind::UseItem => !listeners.use_item.is_empty(),
            Kind::UseEntity => !listeners.use_entity.is_empty(),
            Kind::AttackEntity => !listeners.attack_entity.is_empty(),
            Kind::AllowChat => !listeners.allow_chat.is_empty(),
            Kind::Chat => !listeners.chat.is_empty(),
            Kind::SendChat => !listeners.send_chat.is_empty(),
            Kind::Payload => !listeners.payloads.is_empty(),
            Kind::EnderChestChanged => !listeners.ender_chest_changed.is_empty(),
            Kind::ChangeLevel => !listeners.change_level.is_empty(),
            Kind::SendLevelInfo => !listeners.send_level_info.is_empty(),
            Kind::Placed => !listeners.placed.is_empty(),
            Kind::Removed => !listeners.removed.is_empty(),
            Kind::PlayerTick => !listeners.player_tick.is_empty(),
            Kind::OpChanged => !listeners.op_changed.is_empty(),
            Kind::ChunkLoaded => !listeners.chunk_loaded.is_empty(),
            Kind::ChunkLoad => !listeners.chunk_load.is_empty(),
            Kind::ChunkSave => !listeners.chunk_save.is_empty(),
            Kind::Signal => !listeners.signals.is_empty(),
            Kind::ChatSession => !listeners.chat_session.is_empty(),
            Kind::AllowLogin => !listeners.allow_login.is_empty(),
        }
    }

    fn channels(&self) -> Vec<String> {
        let mut channels: Vec<String> = self.listeners.payloads.iter().map(|(channel, _)| channel.clone()).collect();
        channels.dedup();
        channels
    }

    fn connection_channels(&self) -> Vec<String> {
        self.listeners.connection_channels.clone()
    }

    fn notify(&mut self, server: &mut dyn Server, notice: &Notice<'_>) {
        match notice {
            Notice::ServerStarted => each!(self, server, server_started, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::ServerStopping => each!(self, server, server_stopping, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::ServerStarting => each!(self, server, server_starting, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::ServerStopped => each!(self, server, server_stopped, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::StartTick => each!(self, server, start_tick, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::EndTick => each!(self, server, end_tick, |callback, state, ctx| callback(state, &mut ctx)),
            Notice::Join(player) => each!(self, server, join, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::Disconnect(player) => each!(self, server, disconnect, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::AfterBlockBreak(event) => each!(self, server, after_block_break, |callback, state, ctx| callback(state, &mut ctx, event)),
            Notice::Chat(event) => each!(self, server, chat, |callback, state, ctx| callback(state, &mut ctx, event)),
            Notice::Payload(event) => {
                let LoadedMod { id, state, listeners, tasks, .. } = self;
                let mut ctx = Ctx::new(server, id, tasks);
                for (channel, callback) in &mut listeners.payloads {
                    if *channel == event.channel {
                        callback(state, &mut ctx, event);
                    }
                }
            }
            Notice::EnderChestChanged(player) => each!(self, server, ender_chest_changed, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::ChangeLevel(player) => each!(self, server, change_level, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::SendLevelInfo(player) => each!(self, server, send_level_info, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::Placed(player) => each!(self, server, placed, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::Removed(player) => each!(self, server, removed, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::PlayerTick(player) => each!(self, server, player_tick, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::OpChanged(player) => each!(self, server, op_changed, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::ChunkLoaded(event) => each!(self, server, chunk_loaded, |callback, state, ctx| callback(state, &mut ctx, event)),
            Notice::ChunkLoad(event) => each!(self, server, chunk_load, |callback, state, ctx| callback(state, &mut ctx, event)),
            Notice::ChunkSave(event) => each!(self, server, chunk_save, |callback, state, ctx| callback(state, &mut ctx, event)),
            Notice::ChatSession(player) => each!(self, server, chat_session, |callback, state, ctx| callback(state, &mut ctx, player)),
            Notice::Signal(signal) => {
                let LoadedMod { id, state, listeners, tasks, .. } = self;
                let mut ctx = Ctx::new(server, id, tasks);
                for (name, callback) in &mut listeners.signals {
                    if *name == signal.name {
                        callback(state, &mut ctx, signal);
                    }
                }
            }
        }
    }

    fn allow(&mut self, server: &mut dyn Server, check: &Check<'_>) -> bool {
        match check {
            Check::BeforeBlockBreak(event) => first!(self, server, before_block_break, event, |allowed: &bool| !*allowed, true),
            Check::AllowChat(event) => first!(self, server, allow_chat, event, |allowed: &bool| !*allowed, true),
        }
    }

    fn act(&mut self, server: &mut dyn Server, action: &Action<'_>) -> ActionResult {
        let decided = |result: &ActionResult| !result.is_pass();
        match action {
            Action::AttackBlock(event) => first!(self, server, attack_block, event, decided, ActionResult::Pass),
            Action::UseBlock(event) => first!(self, server, use_block, event, decided, ActionResult::Pass),
            Action::UseItem(event) => first!(self, server, use_item, event, decided, ActionResult::Pass),
            Action::UseEntity(event) => first!(self, server, use_entity, event, decided, ActionResult::Pass),
            Action::AttackEntity(event) => first!(self, server, attack_entity, event, decided, ActionResult::Pass),
        }
    }

    fn execute(&mut self, server: &mut dyn Server, handler: usize, context: &mut CommandContext) -> CommandResult {
        let LoadedMod { id, state, executors, tasks, .. } = self;
        let Some(executor) = executors.get_mut(handler) else {
            return Err(crate::CommandError(Text::literal(format!("{id} has no command handler {handler}"))));
        };
        let mut ctx = Ctx::new(server, id, tasks);
        executor(state, &mut ctx, context)
    }

    fn send_chat(&mut self, server: &mut dyn Server, chat: &OutgoingChat) -> ChatDelivery {
        first!(self, server, send_chat, chat, |answer: &ChatDelivery| *answer != ChatDelivery::Signed, ChatDelivery::Signed)
    }

    fn refuse_login(&mut self, server: &mut dyn Server, login: &Login) -> Option<Text> {
        first!(self, server, allow_login, login, Option::is_some, None)
    }

    fn status_fields(&self) -> &[(String, serde_json::Value)] {
        &self.status_fields
    }

    fn allows_unsigned_chat(&self) -> bool {
        self.unsigned_chat
    }

    fn unsigned_chat_only(&self) -> bool {
        self.unsigned_chat_only
    }

    fn status_logs(&self) -> &[String] {
        &self.status_logs
    }

    fn content(&self) -> &crate::content::Content {
        &self.content
    }

    fn take_startup_log(&mut self) -> Vec<(crate::LogLevel, String)> {
        std::mem::take(&mut self.startup_log)
    }

    fn run_due(&mut self, server: &mut dyn Server, now: u64) {
        if self.tasks.iter().all(|(due, _)| *due > now) {
            return;
        }
        let (due, later): (Vec<Task<M>>, Vec<Task<M>>) = std::mem::take(&mut self.tasks).into_iter().partition(|(due, _)| *due <= now);
        self.tasks = later;
        let LoadedMod { id, state, tasks, .. } = self;
        for (_, task) in due {
            let mut ctx = Ctx::new(&mut *server, id, tasks);
            task(state, &mut ctx);
        }
    }

    fn has_saved_data(&self) -> bool {
        self.saved.is_some()
    }

    fn load_saved(&mut self, json: Option<&str>) -> Result<(), String> {
        let Some(saved) = &self.saved else {
            return Ok(());
        };
        match json {
            Some(json) => saved.load(&mut self.state, json).inspect_err(|_| saved.reset(&mut self.state)),
            None => {
                saved.reset(&mut self.state);
                Ok(())
            }
        }
    }

    fn save(&mut self) -> Option<Result<String, String>> {
        let saved = self.saved.as_ref()?;
        Some(saved.save(&mut self.state))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::command::{ArgType, ArgValue, CommandSource, argument, literal};
    use crate::types::{BlockPos, GameMode, ItemSpec, LevelId, LogLevel, PlayerId, TitleTimes};
    use crate::{CommandError, Registrar};

    #[derive(Default)]
    struct Recorder {
        messages: Vec<(PlayerId, String)>,
        tick: u64,
    }

    impl Server for Recorder {
        fn players(&self) -> Vec<PlayerInfo> {
            vec![player()]
        }
        fn player(&self, id: PlayerId) -> Option<PlayerInfo> {
            (id == player().id).then(player)
        }
        fn player_by_name(&self, name: &str) -> Option<PlayerInfo> {
            name.eq_ignore_ascii_case("Steve").then(player)
        }
        fn send_message(&mut self, to: PlayerId, text: &Text) {
            self.messages.push((to, text.plain()));
        }
        fn send_action_bar(&mut self, _: PlayerId, _: &Text) {}
        fn send_title(&mut self, _: PlayerId, _: &Text, _: Option<&Text>, _: TitleTimes) {}
        fn broadcast(&mut self, _: &Text) {}
        fn log(&self, _: LogLevel, _: &str) {}
        fn levels(&self) -> Vec<LevelId> {
            vec![LevelId::overworld()]
        }
        fn block(&self, _: &LevelId, _: BlockPos) -> Option<String> {
            Some("minecraft:stone".to_owned())
        }
        fn set_block(&mut self, _: &LevelId, _: BlockPos, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn teleport(&mut self, _: PlayerId, _: &LevelId, _: [f64; 3], _: Option<[f32; 2]>) -> Result<(), String> {
            Ok(())
        }
        fn give(&mut self, _: PlayerId, _: &ItemSpec) -> Result<(), String> {
            Ok(())
        }
        fn kick(&mut self, _: PlayerId, _: &Text) {}
        fn op_level(&self, _: PlayerId) -> u8 {
            0
        }
        fn has_permission(&self, _: PlayerId, _: &str, default_level: u8) -> bool {
            default_level == 0
        }
        fn run_command(&mut self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn tick_count(&self) -> u64 {
            self.tick
        }
        fn send_payload(&mut self, _: PlayerId, _: &str, _: &[u8]) {}
        fn unregister_channel(&mut self, _: PlayerId, _: &str) {}
        fn ender_chest(&self, _: PlayerId) -> Option<calcite_nbt::Tag> {
            None
        }

        fn world_dir(&self) -> std::path::PathBuf {
            std::path::PathBuf::from("./world")
        }

        fn load_chunk(&mut self, _: &crate::LevelId, _: i32, _: i32) -> Option<u64> {
            None
        }

    fn chunk_loaded(&self, _: &crate::LevelId, _: i32, _: i32) -> bool {
        false
    }

    fn level_dir(&self, _: &crate::LevelId) -> Option<std::path::PathBuf> {
        None
    }

    fn world_border(&self, _: &crate::LevelId) -> Option<crate::WorldBorder> {
        Some(crate::WorldBorder { center: [0.0, 0.0], size: 59_999_968.0 })
    }

    fn spawn(&self) -> crate::Spawn {
        crate::Spawn { level: crate::LevelId::overworld(), pos: crate::BlockPos::new(0, 64, 0), yaw: 0.0, pitch: 0.0 }
    }

    fn max_world_size(&self) -> i32 {
        29_999_984
    }

    fn data_version(&self) -> i32 {
        0
    }

    fn show_boss_bar(&mut self, _: u128, _: &crate::BossBar, _: &[(PlayerId, bool)]) {}

    fn remove_boss_bar(&mut self, _: u128) {}
    }

    fn player() -> PlayerInfo {
        PlayerInfo {
            id: PlayerId(7),
            name: "Steve".to_owned(),
            level: LevelId::overworld(),
            position: [0.5, 64.0, 0.5],
            rotation: [0.0, 0.0],
            game_mode: GameMode::Survival,
            op_level: 0,
            eye_height: 1.62,
            camera: None,
        }
    }

    #[derive(Default)]
    struct Counter {
        joins: u32,
        names: BTreeMap<String, u32>,
    }

    impl Mod for Counter {
        fn id(&self) -> &'static str {
            "counter"
        }

        fn init(&mut self, registrar: &mut Registrar<Counter>) {
            registrar.on_join(|counter, ctx, player| {
                counter.joins += 1;
                ctx.send_message(player.id, &Text::literal(format!("join {}", counter.joins)));
                ctx.schedule(2, |counter, ctx| {
                    counter.joins += 100;
                    ctx.send_message(PlayerId(7), &Text::literal("later"));
                });
            });
            registrar.on_use_block(|_, _, event| if event.pos.y > 100 { ActionResult::Fail } else { ActionResult::Pass });
            registrar.on_use_block(|_, _, _| ActionResult::Success);
            registrar.on_before_block_break(|_, _, event| event.pos.y != 5);
            registrar.command("count", |count| {
                count
                    .executes(|counter, _, context| {
                        context.reply(format!("{}", counter.joins));
                        Ok(1)
                    })
                    .argument("name", ArgType::Word, |name| {
                        name.requires_level(2).executes(|counter, _, context| {
                            let name = context.string("name")?.to_owned();
                            *counter.names.entry(name).or_default() += 1;
                            Err(CommandError::new("counted"))
                        })
                    })
            });
            registrar.command_node(literal::<Counter>("ping").then(argument("who", ArgType::Player).executes(Counter::ping)));
            registrar.saved_data(|counter| &mut counter.names);
        }
    }

    impl Counter {
        fn ping(&mut self, _: &mut Ctx<'_, Counter>, context: &mut CommandContext) -> CommandResult {
            context.player("who").map(|_| 1)
        }
    }

    fn use_block(y: i32) -> UseBlock {
        UseBlock {
            player: player(),
            level: LevelId::overworld(),
            hand: crate::Hand::Main,
            pos: BlockPos::new(0, y, 0),
            face: crate::Direction::Up,
            hit: [0.5, f64::from(y) + 1.0, 0.5],
            state: "minecraft:stone".to_owned(),
            item: "minecraft:air".to_owned(),
        }
    }

    #[test]
    fn listeners_get_the_mod_and_the_server() {
        let mut loaded = crate::load(Counter::default());
        let mut server = Recorder::default();
        assert!(loaded.listens(Kind::Join));
        assert!(!loaded.listens(Kind::Chat));
        loaded.notify(&mut server, &Notice::Join(&player()));
        loaded.notify(&mut server, &Notice::Join(&player()));
        assert_eq!(server.messages, vec![(PlayerId(7), "join 1".to_owned()), (PlayerId(7), "join 2".to_owned())]);
    }

    /// A mod hears the signals it listens for by name, and its own `Ctx::signal` goes to the server to hand on.
    #[test]
    fn signals_reach_listeners_by_name() {
        #[derive(Default)]
        struct Listener {
            heard: Vec<String>,
        }
        impl Mod for Listener {
            fn id(&self) -> &'static str {
                "listener"
            }
            fn init(&mut self, registrar: &mut Registrar<Self>) {
                registrar.on_signal("other:event", |state, ctx, signal| {
                    state.heard.push(format!("{} {}", signal.from, signal.args.join(",")));
                    ctx.signal("listener:heard", vec![signal.name.clone()]);
                });
            }
        }
        let mut loaded = crate::load(Listener::default());
        let mut server = crate::testing::FakeServer::default();
        assert!(loaded.listens(Kind::Signal));
        for name in ["other:event", "other:unrelated"] {
            let signal = Signal { from: "other".to_owned(), name: name.to_owned(), args: vec!["a".to_owned(), "b".to_owned()] };
            loaded.notify(&mut server, &Notice::Signal(&signal));
        }
        let heard = Signal { from: "listener".to_owned(), name: "listener:heard".to_owned(), args: vec!["other:event".to_owned()] };
        assert_eq!(server.signals, vec![heard]);
    }

    #[test]
    fn scheduled_tasks_run_when_due() {
        let mut loaded = crate::load(Counter::default());
        let mut server = Recorder::default();
        loaded.notify(&mut server, &Notice::Join(&player()));
        server.tick = 1;
        loaded.run_due(&mut server, 1);
        assert_eq!(server.messages.len(), 1);
        server.tick = 2;
        loaded.run_due(&mut server, 2);
        assert_eq!(server.messages.last().map(|(_, text)| text.as_str()), Some("later"));
        loaded.run_due(&mut server, 3);
        assert_eq!(server.messages.len(), 2);
    }

    #[test]
    fn the_first_decided_action_wins() {
        let mut loaded = crate::load(Counter::default());
        let mut server = Recorder::default();
        assert_eq!(loaded.act(&mut server, &Action::UseBlock(&use_block(120))), ActionResult::Fail);
        assert_eq!(loaded.act(&mut server, &Action::UseBlock(&use_block(64))), ActionResult::Success);
        let event = BlockBreak { player: player(), level: LevelId::overworld(), pos: BlockPos::new(1, 5, 1), state: "minecraft:dirt".to_owned() };
        assert!(!loaded.allow(&mut server, &Check::BeforeBlockBreak(&event)));
    }

    #[test]
    fn commands_split_into_specs_and_handlers() {
        let mut loaded = crate::load(Counter::default());
        let spec = &loaded.commands()[0];
        assert_eq!(spec.name, "count");
        assert_eq!(spec.handler, Some(0));
        assert_eq!(spec.children[0].argument, Some(ArgType::Word));
        assert_eq!(spec.children[0].requirement, Some(crate::Requirement::Level(2)));
        let source = CommandSource { player: Some(PlayerId(7)), name: "Steve".to_owned(), level: LevelId::overworld(), position: [0.0; 3], rotation: [0.0; 2], op_level: 2 };
        let mut context = CommandContext::new(source.clone(), "count bob".to_owned(), vec![("name".to_owned(), ArgValue::String("bob".to_owned()))]);
        let mut server = Recorder::default();
        assert_eq!(loaded.execute(&mut server, 1, &mut context), Err(CommandError::new("counted")));
        let mut context = CommandContext::new(source, "count".to_owned(), Vec::new());
        assert_eq!(loaded.execute(&mut server, 0, &mut context), Ok(1));
        assert_eq!(context.take_feedback(), vec![(Text::literal("0"), false)]);
        assert!(loaded.execute(&mut server, 9, &mut context).is_err());
        assert_eq!(loaded.commands()[1].children[0].handler, Some(2));
    }

    #[test]
    fn saved_data_round_trips_and_resets_on_bad_json() {
        let mut loaded = crate::load(Counter::default());
        loaded.load_saved(Some(r#"{"bob": 3}"#)).unwrap();
        let json = loaded.save().unwrap().unwrap();
        assert!(json.contains("\"bob\": 3"));
        assert!(loaded.load_saved(Some("[1, 2")).is_err());
        assert_eq!(loaded.save().unwrap().unwrap(), "{}");
    }

    #[test]
    fn ids_name_files() {
        assert!(valid_id("homes"));
        assert!(valid_id("my_mod-2.x"));
        assert!(!valid_id("Homes"));
        assert!(!valid_id("../etc"));
        assert!(!valid_id(""));
    }
}
