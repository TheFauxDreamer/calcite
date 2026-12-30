//! A server that only records, to unit-test a mod without starting Calcite.
//!
//! ```
//! use calcite_mod_api::testing::FakeServer;
//! # use calcite_mod_api::{Mod, Registrar, Text};
//! # #[derive(Default)] struct Ping;
//! # impl Mod for Ping {
//! #     fn id(&self) -> &'static str { "ping" }
//! #     fn init(&mut self, registrar: &mut Registrar<Ping>) {
//! #         registrar.command("ping", |ping| ping.executes(|_, _, context| { context.reply("pong"); Ok(1) }));
//! #     }
//! # }
//! let mut server = FakeServer::default();
//! let steve = server.add_player("Steve");
//! let mut ping = calcite_mod_api::load(Ping);
//! let feedback = server.run(&mut *ping, steve, "ping").unwrap();
//! assert_eq!(feedback, vec!["pong".to_owned()]);
//! ```

use std::collections::{BTreeMap, HashMap};

use crate::command::{ArgType, ArgValue, CommandContext, CommandError, CommandSource, CommandSpec, Requirement};
use crate::events::{Login, Payload};
use crate::host::{Loaded, Notice};
use crate::server::Server;
use crate::text::Text;
use crate::types::{BlockPos, GameMode, ItemSpec, LevelId, LogLevel, PlayerId, PlayerInfo, TitleTimes};

/// Everything a mod asked of the server, in plain text.
#[derive(Debug, Default)]
pub struct FakeServer {
    pub players: Vec<PlayerInfo>,
    /// Chat lines sent to single players.
    pub messages: Vec<(PlayerId, String)>,
    pub action_bars: Vec<(PlayerId, String)>,
    pub broadcasts: Vec<String>,
    pub teleports: Vec<(PlayerId, LevelId, [f64; 3])>,
    pub given: Vec<(PlayerId, ItemSpec)>,
    pub kicked: Vec<(PlayerId, String)>,
    pub commands: Vec<String>,
    pub logs: Vec<String>,
    pub blocks: HashMap<(LevelId, BlockPos), String>,
    /// Answers for [`Server::has_permission`]; a node not listed falls back to the operator level.
    pub permissions: HashMap<(PlayerId, String), bool>,
    pub payloads: Vec<(PlayerId, String, Vec<u8>)>,
    /// Channels unregistered for single players.
    pub unregistered: Vec<(PlayerId, String)>,
    /// Ender chests, as [`Server::ender_chest`] answers them; a player not listed has an empty one.
    pub ender_chests: HashMap<PlayerId, calcite_nbt::Tag>,
    pub tick: u64,
    /// What [`Server::world_dir`] answers; `./world` when empty.
    pub world_dir: std::path::PathBuf,
    /// Chunks asked for with [`Server::load_chunk`], by request: deliver them with [`FakeServer::finish_chunks`].
    pub chunk_requests: Vec<(u64, LevelId, i32, i32)>,
    /// What the mod announced with [`Ctx::signal`](crate::Ctx::signal).
    pub signals: Vec<crate::Signal>,
    /// Each player's experience level, 0 when unset.
    pub experience: HashMap<PlayerId, i32>,
    /// Each player's [`Server::idle_time`], zero when unset.
    pub idle: HashMap<PlayerId, std::time::Duration>,
    /// The boss bars shown now, by id, each with who sees it.
    pub boss_bars: BTreeMap<u128, (crate::BossBar, Vec<PlayerId>)>,
    /// Players not in the game whom [`ArgType::GameProfile`] finds by name, as the server's user cache does.
    pub offline: HashMap<String, PlayerId>,
}

impl FakeServer {
    /// Adds a survival player at 0.5 64 0.5 in the overworld, with an id made from their name.
    pub fn add_player(&mut self, name: &str) -> PlayerId {
        let id = Self::id_of(name);
        self.players.push(PlayerInfo {
            id,
            name: name.to_owned(),
            level: LevelId::overworld(),
            position: [0.5, 64.0, 0.5],
            rotation: [0.0, 0.0],
            game_mode: GameMode::Survival,
            op_level: 0,
            eye_height: 1.62,
            camera: None,
        });
        id
    }

    fn id_of(name: &str) -> PlayerId {
        PlayerId(name.bytes().fold(0x1234_u128, |hash, byte| hash.wrapping_mul(31).wrapping_add(u128::from(byte))))
    }

    pub fn player_mut(&mut self, id: PlayerId) -> &mut PlayerInfo {
        self.players.iter_mut().find(|player| player.id == id).expect("the player was added")
    }

    /// Moves a player, as walking there would.
    pub fn move_player(&mut self, id: PlayerId, position: [f64; 3]) {
        self.player_mut(id).position = position;
    }

    /// Sends `JOIN` for a player to the mod.
    pub fn join(&mut self, loaded: &mut dyn Loaded, id: PlayerId) {
        let info = self.player(id).expect("the player was added");
        loaded.notify(self, &Notice::Join(&info));
    }

    /// Lets a player in as the server does: `Err` with the reason when the mod turns them away, or else `JOIN` and the
    /// end of the join. The player is added when they are new.
    pub fn log_in(&mut self, loaded: &mut dyn Loaded, name: &str) -> Result<PlayerId, String> {
        let id = Self::id_of(name);
        if let Some(reason) = loaded.refuse_login(self, &Login { id, name: name.to_owned() }) {
            return Err(reason.plain());
        }
        if self.player(id).is_none() {
            self.add_player(name);
        }
        self.join(loaded, id);
        let info = self.player(id).expect("the player was added");
        loaded.notify(self, &Notice::Placed(&info));
        Ok(id)
    }

    /// Takes a player out of the game, telling the mod with `DISCONNECT`. They stay known by name.
    pub fn log_out(&mut self, loaded: &mut dyn Loaded, id: PlayerId) {
        let Some(info) = self.player(id) else {
            return;
        };
        loaded.notify(self, &Notice::Disconnect(&info));
        self.players.retain(|player| player.id != id);
        self.offline.insert(info.name, id);
    }

    /// Tells the mod every chunk it asked for has loaded.
    pub fn finish_chunks(&mut self, loaded: &mut dyn Loaded) {
        for (request, level, x, z) in std::mem::take(&mut self.chunk_requests) {
            loaded.notify(self, &Notice::ChunkLoaded(&crate::ChunkLoaded { request, level, x, z }));
        }
    }

    /// Delivers bytes a player's client sent on a custom payload channel.
    pub fn receive_payload(&mut self, loaded: &mut dyn Loaded, from: PlayerId, channel: &str, data: &[u8]) {
        let player = self.player(from).expect("the player was added");
        let payload = Payload { player, channel: channel.to_owned(), data: data.to_vec() };
        loaded.notify(self, &Notice::Payload(&payload));
    }

    /// Advances one tick: `START_SERVER_TICK`, then due tasks and `END_SERVER_TICK`, as the server orders them.
    pub fn tick(&mut self, loaded: &mut dyn Loaded) {
        self.tick += 1;
        loaded.notify(self, &Notice::StartTick);
        let now = self.tick;
        loaded.run_due(self, now);
        loaded.notify(self, &Notice::EndTick);
    }

    /// Runs a command line, without the slash, as `player`. Gives the feedback lines, or the error text.
    ///
    /// Arguments are read simply: words split on spaces, players by name and positions as three plain numbers.
    pub fn run(&mut self, loaded: &mut dyn Loaded, player: PlayerId, line: &str) -> Result<Vec<String>, String> {
        let info = self.player(player).ok_or("no such player")?;
        let source = CommandSource { player: Some(player), name: info.name.clone(), level: info.level.clone(), position: info.position, rotation: info.rotation, op_level: info.op_level };
        let words: Vec<&str> = line.split(' ').collect();
        let specs: Vec<CommandSpec> = loaded.commands().to_vec();
        let (handler, arguments) = self.resolve(&specs, &words, &source).ok_or_else(|| format!("Unknown or incomplete command: {line}"))?;
        let mut context = CommandContext::new(source, line.to_owned(), arguments);
        let result = loaded.execute(self, handler, &mut context);
        let feedback = context.take_feedback().into_iter().map(|(text, _)| text.plain()).collect();
        result.map(|_| feedback).map_err(|CommandError(text)| text.plain())
    }

    fn resolve(&self, nodes: &[CommandSpec], words: &[&str], source: &CommandSource) -> Option<(usize, Vec<(String, ArgValue)>)> {
        let (word, rest) = words.split_first()?;
        for node in nodes.iter().filter(|node| self.passes(node.requirement.as_ref(), source)) {
            let (value, rest) = match &node.argument {
                None if node.name == *word => (None, rest),
                None => continue,
                Some(ArgType::GreedyString) => (Some(ArgValue::String(words.join(" "))), &[][..]),
                Some(ArgType::Message) => (Some(ArgValue::Message(Text::literal(words.join(" ")))), &[][..]),
                Some(ArgType::BlockPos | ArgType::Vec3) if words.len() >= 3 => {
                    let numbers: Option<Vec<f64>> = words[..3].iter().map(|word| word.parse().ok()).collect();
                    let Some(numbers) = numbers else { continue };
                    let value = match node.argument {
                        Some(ArgType::BlockPos) => ArgValue::BlockPos(BlockPos::containing([numbers[0], numbers[1], numbers[2]])),
                        _ => ArgValue::Vec3([numbers[0], numbers[1], numbers[2]]),
                    };
                    (Some(value), &words[3..])
                }
                Some(kind) => match self.parse(kind, word) {
                    Some(value) => (Some(value), rest),
                    None => continue,
                },
            };
            let mut found = if rest.is_empty() { node.handler.map(|handler| (handler, Vec::new())) } else { self.resolve(&node.children, rest, source) };
            if let (Some((_, arguments)), Some(value)) = (&mut found, value) {
                arguments.insert(0, (node.name.clone(), value));
            }
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn parse(&self, kind: &ArgType, word: &str) -> Option<ArgValue> {
        match kind {
            ArgType::Bool => word.parse().ok().map(ArgValue::Bool),
            ArgType::Integer { min, max } => word.parse().ok().filter(|value| min.is_none_or(|min| *value >= min) && max.is_none_or(|max| *value <= max)).map(ArgValue::Integer),
            ArgType::Double { min, max } => word.parse().ok().filter(|value| min.is_none_or(|min| *value >= min) && max.is_none_or(|max| *value <= max)).map(ArgValue::Double),
            ArgType::Word | ArgType::QuotedString => Some(ArgValue::String(word.to_owned())),
            ArgType::Player | ArgType::Players => self.player_by_name(word).map(|player| ArgValue::Players(vec![player.id])),
            ArgType::GameProfile => self.player_by_name(word).map(|player| player.id).or_else(|| self.offline.get(word).copied()).map(|id| ArgValue::Players(vec![id])),
            _ => None,
        }
    }

    fn passes(&self, requirement: Option<&Requirement>, source: &CommandSource) -> bool {
        match requirement {
            None => true,
            Some(Requirement::Level(level)) => source.op_level >= *level,
            Some(Requirement::Permission { node, default_level }) => match source.player {
                Some(player) => self.has_permission(player, node, *default_level),
                None => source.op_level >= *default_level,
            },
        }
    }

    /// The chat lines a player got, in order.
    pub fn messages_to(&self, id: PlayerId) -> Vec<&str> {
        self.messages.iter().filter(|(to, _)| *to == id).map(|(_, text)| text.as_str()).collect()
    }
}

impl Server for FakeServer {
    fn signal(&mut self, signal: &crate::Signal) {
        self.signals.push(signal.clone());
    }

    fn idle_time(&self, player: PlayerId) -> Option<std::time::Duration> {
        self.player(player).map(|_| self.idle.get(&player).copied().unwrap_or_default())
    }

    fn experience_level(&self, player: PlayerId) -> Option<i32> {
        self.player(player).map(|_| self.experience.get(&player).copied().unwrap_or(0))
    }

    fn take_experience_levels(&mut self, player: PlayerId, levels: i32) -> bool {
        if self.player(player).is_none() {
            return false;
        }
        let level = self.experience.entry(player).or_insert(0);
        *level = (*level - levels.max(0)).max(0);
        true
    }

    fn players(&self) -> Vec<PlayerInfo> {
        self.players.clone()
    }

    fn player(&self, id: PlayerId) -> Option<PlayerInfo> {
        self.players.iter().find(|player| player.id == id).cloned()
    }

    fn player_by_name(&self, name: &str) -> Option<PlayerInfo> {
        self.players.iter().find(|player| player.name.eq_ignore_ascii_case(name)).cloned()
    }

    fn send_message(&mut self, to: PlayerId, text: &Text) {
        self.messages.push((to, text.plain()));
    }

    fn send_action_bar(&mut self, to: PlayerId, text: &Text) {
        self.action_bars.push((to, text.plain()));
    }

    fn send_title(&mut self, to: PlayerId, title: &Text, _: Option<&Text>, _: TitleTimes) {
        self.messages.push((to, title.plain()));
    }

    fn broadcast(&mut self, text: &Text) {
        self.broadcasts.push(text.plain());
    }

    fn log(&self, _: LogLevel, message: &str) {
        eprintln!("{message}");
    }

    fn levels(&self) -> Vec<LevelId> {
        [LevelId::OVERWORLD, LevelId::NETHER, LevelId::END].into_iter().map(LevelId::new).collect()
    }

    fn block(&self, level: &LevelId, pos: BlockPos) -> Option<String> {
        Some(self.blocks.get(&(level.clone(), pos)).cloned().unwrap_or_else(|| "minecraft:air".to_owned()))
    }

    fn set_block(&mut self, level: &LevelId, pos: BlockPos, state: &str) -> Result<(), String> {
        self.blocks.insert((level.clone(), pos), state.to_owned());
        Ok(())
    }

    fn teleport(&mut self, player: PlayerId, level: &LevelId, position: [f64; 3], rotation: Option<[f32; 2]>) -> Result<(), String> {
        let moved = self.players.iter_mut().find(|known| known.id == player).ok_or_else(|| format!("{player} is not in the game"))?;
        moved.level = level.clone();
        moved.position = position;
        if let Some(rotation) = rotation {
            moved.rotation = rotation;
        }
        self.teleports.push((player, level.clone(), position));
        Ok(())
    }

    fn give(&mut self, player: PlayerId, item: &ItemSpec) -> Result<(), String> {
        self.given.push((player, item.clone()));
        Ok(())
    }

    fn kick(&mut self, player: PlayerId, reason: &Text) {
        self.kicked.push((player, reason.plain()));
        self.players.retain(|known| known.id != player);
    }

    fn op_level(&self, player: PlayerId) -> u8 {
        self.player(player).map_or(0, |player| player.op_level)
    }

    fn has_permission(&self, player: PlayerId, node: &str, default_level: u8) -> bool {
        self.permissions.get(&(player, node.to_owned())).copied().unwrap_or_else(|| self.op_level(player) >= default_level)
    }

    fn run_command(&mut self, command: &str) -> Result<(), String> {
        self.commands.push(command.to_owned());
        Ok(())
    }

    fn tick_count(&self) -> u64 {
        self.tick
    }

    fn send_payload(&mut self, to: PlayerId, channel: &str, data: &[u8]) {
        self.payloads.push((to, channel.to_owned(), data.to_vec()));
    }

    fn unregister_channel(&mut self, player: PlayerId, channel: &str) {
        self.unregistered.push((player, channel.to_owned()));
    }

    fn ender_chest(&self, player: PlayerId) -> Option<calcite_nbt::Tag> {
        self.player(player)?;
        Some(self.ender_chests.get(&player).cloned().unwrap_or(calcite_nbt::Tag::List(Vec::new())))
    }

    fn world_dir(&self) -> std::path::PathBuf {
        if self.world_dir.as_os_str().is_empty() { std::path::PathBuf::from("./world") } else { self.world_dir.clone() }
    }

    fn load_chunk(&mut self, level: &LevelId, x: i32, z: i32) -> Option<u64> {
        let request = self.chunk_requests.len() as u64 + 1;
        self.chunk_requests.push((request, level.clone(), x, z));
        Some(request)
    }

    fn chunk_loaded(&self, _: &LevelId, _: i32, _: i32) -> bool {
        false
    }

    fn level_dir(&self, _: &LevelId) -> Option<std::path::PathBuf> {
        None
    }

    fn world_border(&self, _: &LevelId) -> Option<crate::WorldBorder> {
        Some(crate::WorldBorder { center: [0.0, 0.0], size: 59_999_968.0 })
    }

    fn spawn(&self) -> crate::Spawn {
        crate::Spawn { level: LevelId::overworld(), pos: crate::BlockPos::new(0, 64, 0), yaw: 0.0, pitch: 0.0 }
    }

    fn max_world_size(&self) -> i32 {
        29_999_984
    }

    fn data_version(&self) -> i32 {
        0
    }

    fn show_boss_bar(&mut self, id: u128, bar: &crate::BossBar, viewers: &[(PlayerId, bool)]) {
        let (shown, seen_by) = self.boss_bars.entry(id).or_insert_with(|| (bar.clone(), Vec::new()));
        // The server sets the color when it makes the bar and never again.
        *shown = crate::BossBar { color: shown.color, ..bar.clone() };
        for (player, add) in viewers {
            seen_by.retain(|known| known != player);
            if *add {
                seen_by.push(*player);
            }
        }
    }

    fn remove_boss_bar(&mut self, id: u128) {
        self.boss_bars.remove(&id);
    }
}
