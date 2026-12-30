//! The game's side of the mod API: the [`Server`] facade mods see the game through, and the hooks the game calls at the
//! points Fabric API fires its events.
//!
//! Every hook here has a twin in `off.rs` that does nothing, which the game uses when the `mods` feature is off, so the
//! calls in the game's own files need no `cfg` of their own.

pub(in crate::game) mod tree;
mod boss_bars;
mod chunks;
mod remote;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use calcite_data::BlockState;
use calcite_data::packets::play::clientbound;
use calcite_mod_api::host::{Action, Check, Kind, Notice};
use calcite_mod_api::{
    ActionResult, AttackBlock, AttackEntity, BlockBreak, BlockPos, ChatDelivery, ChatMessage, Direction, EntityInfo, GameMode, Hand, ItemSpec, LevelId, LogLevel, Login, OutgoingChat, PlayerId,
    PlayerInfo, Server, Text, TitleTimes, UseBlock, UseEntity, UseItem,
};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::custom_payload::Payload;
use calcite_protocol::play::{self, ItemAction, Serverbound, unpack_block_position};
use calcite_protocol::{Component, PacketWriter};
use serde_json::{Map, Number, Value};

use super::chat::{ChatTypeBinding, PlayerChatMessage};
use super::commands::execution::{Callback, Sink};
use super::commands::{CommandSource, exception_text, parse_line, trim_slash};
use super::play::{PlayListener, Relatives};
use super::{Game, Listener, SystemChat, send};
use crate::log;
use crate::messages::ConnectionId;
use crate::mods::{self as host, Deferred};

mod orb_rules;
mod player_damage;
pub(in crate::game) use player_damage::player_damage;
pub(in crate::game) use orb_rules::{orb_can_join, orb_can_merge, orb_join, orb_loaded, orb_merge, orb_saved, orb_take};

const MAX_CHANNEL: usize = 32767;
const REGISTER_CHANNEL: &str = "minecraft:register";
const UNREGISTER_CHANNEL: &str = "minecraft:unregister";
const AIR: &str = "minecraft:air";
const PLAYER: &str = "minecraft:player";
const ITEMS: &str = "minecraft:item";

/// The game as a mod sees it.
pub(in crate::game) struct GameView<'g> {
    game: &'g mut Game,
}

impl Game {
    pub(in crate::game) fn mods_view(&mut self) -> GameView<'_> {
        GameView { game: self }
    }

    fn mod_player_info(&self, player: &PlayListener) -> PlayerInfo {
        PlayerInfo {
            id: PlayerId(player.uuid()),
            name: player.profile.name.clone(),
            level: LevelId(self.shared.world.levels[player.level_index()].name.clone()),
            position: player.position(),
            rotation: player.rotation(),
            game_mode: GameMode::from_id(player.game_mode),
            op_level: self.shared.players.op_level(player.uuid()),
            eye_height: player.eye_height(&self.shared),
            camera: match player.camera() {
                Some(super::commands::Target::Player(followed)) => self.player(followed).map(|followed| PlayerId(followed.uuid())).filter(|followed| followed.0 != player.uuid()),
                _ => None,
            },
        }
    }

    fn mod_player(&self, id: ConnectionId) -> Option<PlayerInfo> {
        self.player(id).map(|player| self.mod_player_info(player))
    }

    fn mod_connection(&self, id: PlayerId) -> Option<ConnectionId> {
        self.in_game().find(|(_, player)| player.uuid() == id.0).map(|(connection, _)| connection)
    }

    pub(in crate::game) fn mods_level_name(&self, level: usize) -> LevelId {
        LevelId(self.shared.world.levels[level].name.clone())
    }

    fn mod_entity(&self, level: usize, network_id: i32) -> Option<EntityInfo> {
        if let Some((_, player)) = self.in_game().find(|(_, player)| player.entity_id() == network_id) {
            return Some(EntityInfo { network_id, kind: PLAYER.to_owned(), position: player.position(), player: Some(self.mod_player_info(player)) });
        }
        let entity = self.entities.get(level)?.member_or_limb(network_id)?;
        Some(EntityInfo { network_id, kind: calcite_data::entity_types()[entity.kind].name.to_owned(), position: entity.body.position, player: None })
    }

    /// `ServerLifecycleEvents.SERVER_STARTED`, after the mods' saved data is read.
    pub(in crate::game) fn mods_started(&mut self) {
        if !host::installed() {
            return;
        }
        host::load_saved(&self.mods_folder());
        let mut view = self.mods_view();
        host::each::<()>(Kind::ServerStarted, "starting", |loaded| {
            loaded.notify(&mut view, &Notice::ServerStarted);
            None
        });
    }

    /// `SERVER_STARTING` and each level's `LOAD`, once the levels are loaded and before the server reports "Done".
    pub(in crate::game) fn mods_starting(&mut self) {
        let mut view = self.mods_view();
        host::each::<()>(Kind::ServerStarting, "starting", |loaded| {
            loaded.notify(&mut view, &Notice::ServerStarting);
            None
        });
    }

    /// Each level's `UNLOAD` and `SERVER_STOPPED`, after the final save.
    pub(in crate::game) fn mods_stopped(&mut self) {
        let mut view = self.mods_view();
        host::each::<()>(Kind::ServerStopped, "stopped", |loaded| {
            loaded.notify(&mut view, &Notice::ServerStopped);
            None
        });
    }

    /// `ServerLifecycleEvents.SERVER_STOPPING`, before the final save.
    pub(in crate::game) fn mods_stopping(&mut self) {
        let mut view = self.mods_view();
        host::each::<()>(Kind::ServerStopping, "stopping", |loaded| {
            loaded.notify(&mut view, &Notice::ServerStopping);
            None
        });
    }

    /// Writes the mods' saved data along with the world.
    pub(in crate::game) fn mods_save(&mut self) {
        if host::installed() {
            host::save(&self.mods_folder());
        }
    }

    fn mods_folder(&self) -> std::path::PathBuf {
        self.shared.world.dir.join(super::saving::SAVED_DATA_FOLDER).join(host::SAVED_FOLDER)
    }

    /// `ServerTickEvents.START_SERVER_TICK`
    pub(in crate::game) fn mods_tick_start(&mut self) {
        let mut view = self.mods_view();
        host::each::<()>(Kind::StartTick, "starting a tick", |loaded| {
            loaded.notify(&mut view, &Notice::StartTick);
            None
        });
    }

    /// `ServerTickEvents.END_SERVER_TICK`, after the events that waited for the game and the tasks that came due.
    pub(in crate::game) fn mods_tick_end(&mut self) {
        if !host::installed() {
            return;
        }
        self.mods_run_deferred();
        let now = self.tick_count;
        let mut view = self.mods_view();
        host::every("running its scheduled tasks", |_, loaded| loaded.run_due(&mut view, now));
        host::each::<()>(Kind::EndTick, "ending a tick", |loaded| {
            loaded.notify(&mut view, &Notice::EndTick);
            None
        });
    }

    /// Hands the mods the events that happened where they could not be reached, such as a block a player broke.
    pub(in crate::game) fn mods_run_deferred(&mut self) {
        for event in host::take_deferred() {
            match event {
                Deferred::BlockBroken { player, level, pos, state } => {
                    let Some(info) = self.mod_connection(PlayerId(player)).and_then(|id| self.mod_player(id)) else {
                        continue;
                    };
                    let state = BlockState::from_id(state).map_or_else(|| AIR.to_owned(), state_string);
                    let event = BlockBreak { player: info, level: self.mods_level_name(level), pos: block_pos(pos), state };
                    let mut view = self.mods_view();
                    host::each::<()>(Kind::AfterBlockBreak, "handling a broken block", |loaded| {
                        loaded.notify(&mut view, &Notice::AfterBlockBreak(&event));
                        None
                    });
                }
            }
        }
    }

    /// Fabric API's `ServerPlayNetworkAddon.onClientReady`, where `placeNewPlayer` is about to send the abilities:
    /// `ServerPlayConnectionEvents.JOIN`, then `minecraft:register` with the payload channels the mods receive on.
    pub(in crate::game) fn mods_joined(&mut self, id: ConnectionId) {
        if host::listens(Kind::Join)
            && let Some(info) = self.mod_player(id)
        {
            let mut view = self.mods_view();
            host::each::<()>(Kind::Join, "greeting a player", |loaded| {
                loaded.notify(&mut view, &Notice::Join(&info));
                None
            });
        }
        if let (Some(peer), Some(player)) = (self.peers.get(&id), self.player(id)) {
            remote::add(player.uuid(), &peer.commands);
        }
        let channels = host::channels();
        if !channels.is_empty()
            && let Some(peer) = self.peers.get(&id)
        {
            let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
            if packet.utf(REGISTER_CHANNEL, MAX_CHANNEL).is_ok() {
                send(&peer.commands, packet.bytes(channels.join("\0").as_bytes()).finish());
            }
        }
    }

    /// Tells the mods about each player whose ender chest changed, once, right after the packet, command or tick that
    /// changed it, as Fabric's `PlayerEnderChestContainer.setChanged` hooks hear about it.
    pub(in crate::game) fn mods_ender_chests_changed(&mut self) {
        let changed: Vec<ConnectionId> = self.joined.clone().into_iter().filter(|id| self.player_mut(*id).is_some_and(PlayListener::take_ender_changed)).collect();
        if !host::listens(Kind::EnderChestChanged) {
            return;
        }
        for id in changed {
            let Some(info) = self.mod_player(id) else {
                continue;
            };
            let mut view = self.mods_view();
            host::each::<()>(Kind::EnderChestChanged, "seeing an ender chest change", |loaded| {
                loaded.notify(&mut view, &Notice::EnderChestChanged(&info.id));
                None
            });
        }
    }

    /// `ServerEntityLevelChangeEvents.AFTER_PLAYER_CHANGE_LEVEL`: the player is now in another dimension.
    pub(in crate::game) fn mods_changed_level(&mut self, id: ConnectionId) {
        if !host::listens(Kind::ChangeLevel) {
            return;
        }
        let Some(info) = self.mod_player(id) else {
            return;
        };
        let mut view = self.mods_view();
        host::each::<()>(Kind::ChangeLevel, "seeing a player change dimension", |loaded| {
            loaded.notify(&mut view, &Notice::ChangeLevel(&info));
            None
        });
    }

    /// A player-sized event with nothing but the player to hand over.
    fn mods_player_notice(&mut self, id: ConnectionId, kind: Kind, doing: &str, notice: fn(&PlayerInfo) -> Notice<'_>) {
        if !host::listens(kind) {
            return;
        }
        let Some(info) = self.mod_player(id) else {
            return;
        };
        let mut view = self.mods_view();
        host::each::<()>(kind, doing, |loaded| {
            loaded.notify(&mut view, &notice(&info));
            None
        });
    }

    /// The start of `PlayerList.sendLevelInfo`: the player is about to get the level's border, time, spawn and weather.
    pub(in crate::game) fn mods_send_level_info(&mut self, id: ConnectionId) {
        self.mods_player_notice(id, Kind::SendLevelInfo, "greeting a player in a level", |info| Notice::SendLevelInfo(info));
    }

    /// The end of `PlayerList.placeNewPlayer`: the whole join has been sent.
    pub(in crate::game) fn mods_placed(&mut self, id: ConnectionId) {
        self.mods_player_notice(id, Kind::Placed, "greeting a placed player", |info| Notice::Placed(info));
    }

    /// The start of `Player.tick`, from the player's connection tick.
    pub(in crate::game) fn mods_player_tick(&mut self, id: ConnectionId) {
        self.mods_player_notice(id, Kind::PlayerTick, "ticking a player", |info| Notice::PlayerTick(info));
    }

    /// The start of `PlayerList.op` or `PlayerList.deop` for a player who is in the game.
    pub(in crate::game) fn mods_op_changed(&mut self, uuid: u128) {
        if !host::listens(Kind::OpChanged) || self.mod_connection(PlayerId(uuid)).is_none() {
            return;
        }
        let id = PlayerId(uuid);
        let mut view = self.mods_view();
        host::each::<()>(Kind::OpChanged, "seeing an operator change", |loaded| {
            loaded.notify(&mut view, &Notice::OpChanged(&id));
            None
        });
    }

    /// Hands the mods the chunks they asked for that are full by now, after removing their tickets.
    pub(in crate::game) fn mods_chunks_loaded(&mut self) {
        let done: Vec<ChunkRequest> = {
            let mut requests = chunk_requests();
            if requests.0.is_empty() {
                return;
            }
            let world = &self.shared.world;
            let (done, waiting): (Vec<ChunkRequest>, Vec<ChunkRequest>) = std::mem::take(&mut requests.0).into_iter().partition(|request| world.levels[request.level].chunk_map.is_full(request.pos));
            requests.0 = waiting;
            if !done.is_empty() {
                requests.2 = true;
            }
            done
        };
        for request in done {
            self.shared.world.levels[request.level].chunk_map.remove_ticket_with_radius(request.pos, crate::world::chunk_map::KINDS.mod_loading, 0);
            let event = calcite_mod_api::ChunkLoaded { request: request.id, level: self.mods_level_name(request.level), x: request.pos.0, z: request.pos.1 };
            let mut view = self.mods_view();
            host::each::<()>(Kind::ChunkLoaded, "seeing a chunk load", |loaded| {
                loaded.notify(&mut view, &Notice::ChunkLoaded(&event));
                None
            });
        }
    }

    /// While the server is paused for being empty, the chunk system still unloads and saves what mods loaded, as
    /// Chunky's `MinecraftServerMixin` keeps it doing.
    pub(in crate::game) fn mods_chunk_housekeeping(&mut self, now: u64) {
        if !std::mem::take(&mut chunk_requests().2) {
            return;
        }
        for level in 0..self.shared.world.levels.len() {
            self.shared.world.tick_chunk_map(level, false);
            if !self.no_save {
                self.shared.world.process_unloads(level);
                self.shared.world.save_chunks_eagerly(level, now);
            }
        }
    }

    /// `ServerPlayConnectionEvents.DISCONNECT`. The player has already left the game's list of players.
    pub(in crate::game) fn mods_left(&mut self, id: ConnectionId, player: &PlayListener) {
        remote::remove(player.uuid());
        let _leaving = Leaving::set(player.uuid(), id);
        forget_unregistered(player);
        if !host::listens(Kind::Disconnect) {
            return;
        }
        let info = self.mod_player_info(player);
        let mut view = self.mods_view();
        host::each::<()>(Kind::Disconnect, "seeing a player leave", |loaded| {
            loaded.notify(&mut view, &Notice::Disconnect(&info));
            None
        });
    }

    /// The start of `PlayerList.remove`, for a player the game is done with.
    pub(in crate::game) fn mods_removing(&mut self, player: &PlayListener) {
        if !host::listens(Kind::Removed) {
            return;
        }
        let info = self.mod_player_info(player);
        let mut view = self.mods_view();
        host::each::<()>(Kind::Removed, "seeing a player removed", |loaded| {
            loaded.notify(&mut view, &Notice::Removed(&info));
            None
        });
    }

    /// The start of `PlayerList.remove`, for a player the game removes before closing their connection.
    pub(in crate::game) fn mods_removing_connection(&mut self, id: ConnectionId) {
        if !host::listens(Kind::Removed) {
            return;
        }
        if let Some(info) = self.mod_player(id) {
            let mut view = self.mods_view();
            host::each::<()>(Kind::Removed, "seeing a player removed", |loaded| {
                loaded.notify(&mut view, &Notice::Removed(&info));
                None
            });
        }
    }

    /// What a mod makes of a packet before anything else sees it, as a Mixin on its `handle` does: with
    /// `unsigned_chat_only`, a chat session update goes to the mods and no further, and chat and signed commands lose
    /// their signatures (No Chat Reports).
    pub(in crate::game) fn mods_rewrite(&mut self, id: ConnectionId, packet: Serverbound) -> Option<Serverbound> {
        if !host::unsigned_chat_only() {
            return Some(packet);
        }
        match packet {
            Serverbound::ChatSessionUpdate(_) => {
                if host::listens(Kind::ChatSession)
                    && let Some(info) = self.mod_player(id)
                {
                    let mut view = self.mods_view();
                    host::each::<()>(Kind::ChatSession, "seeing a chat session", |loaded| {
                        loaded.notify(&mut view, &Notice::ChatSession(&info));
                        None
                    });
                }
                None
            }
            Serverbound::Chat(mut message) => {
                message.signature = None;
                Some(Serverbound::Chat(message))
            }
            Serverbound::ChatCommandSigned(mut command) => {
                command.arguments.clear();
                Some(Serverbound::ChatCommandSigned(command))
            }
            other => Some(other),
        }
    }

    /// `PlayerList.verifyChatTrusted`: always, while a mod keeps chat unsigned.
    pub(in crate::game) fn mods_trust_chat(&self) -> bool {
        host::unsigned_chat_only()
    }

    /// Asks the mods about a packet before the player handles it. `true` means a mod refused it: the client has been put
    /// back in step and the packet must go no further.
    pub(in crate::game) fn mods_refuse(&mut self, id: ConnectionId, packet: &Serverbound) -> bool {
        if let Serverbound::CustomPayload(Payload::Kept { channel, data }) = packet {
            if crate::modded::aircraft::messages::listens(channel) && crate::modded::aircraft::present() {
                self.aircraft_message(id, channel, data);
            } else {
                self.mods_payload(id, channel, data);
            }
            return true;
        }
        let wanted = match packet {
            Serverbound::Action(request) => {
                let digs = matches!(request.action, ItemAction::StartDestroyBlock | ItemAction::StopDestroyBlock);
                digs && (host::listens(Kind::AttackBlock) || host::listens(Kind::BeforeBlockBreak))
            }
            Serverbound::UseItemOn(_) => host::listens(Kind::UseBlock),
            Serverbound::UseItem(_) => host::listens(Kind::UseItem),
            Serverbound::Interact(_) => host::listens(Kind::UseEntity),
            Serverbound::Attack(_) => host::listens(Kind::AttackEntity),
            _ => false,
        };
        if !wanted || !self.player(id).is_some_and(PlayListener::client_loaded) {
            return false;
        }
        let Some(info) = self.mod_player(id) else {
            return false;
        };
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return false;
        };
        match packet {
            Serverbound::Action(request) => self.mods_refuse_dig(id, info, level, request),
            Serverbound::UseItemOn(request) => {
                let pos = request.hit.pos;
                let event = UseBlock {
                    level: self.mods_level_name(level),
                    hand: hand(request.hand),
                    pos: block_pos(pos),
                    face: direction(request.hit.direction),
                    hit: request.hit.location(),
                    state: self.state_at(level, pos),
                    item: self.held_item(id, request.hand),
                    player: info,
                };
                if self.mods_act(&Action::UseBlock(&event)) {
                    return false;
                }
                let placed = request.hit.direction.relative(pos);
                self.refuse(id, Some(request.sequence), &[pos, placed], true);
                true
            }
            Serverbound::UseItem(request) => {
                let event = UseItem { level: self.mods_level_name(level), hand: hand(request.hand), item: self.held_item(id, request.hand), player: info };
                if self.mods_act(&Action::UseItem(&event)) {
                    return false;
                }
                self.refuse(id, Some(request.sequence), &[], true);
                true
            }
            Serverbound::Interact(request) => {
                let Some(entity) = self.mod_entity(level, request.entity) else {
                    return false;
                };
                let event = UseEntity { level: self.mods_level_name(level), hand: hand(request.hand), entity, location: request.location, player: info };
                if self.mods_act(&Action::UseEntity(&event)) {
                    return false;
                }
                self.refuse(id, None, &[], true);
                true
            }
            Serverbound::Attack(entity) => {
                let Some(entity) = self.mod_entity(level, *entity) else {
                    return false;
                };
                let event = AttackEntity { level: self.mods_level_name(level), entity, player: info };
                !self.mods_act(&Action::AttackEntity(&event))
            }
            _ => false,
        }
    }

    /// `ServerPlayNetworking.registerGlobalReceiver`: hands a client mod's payload to the mods listening on its channel.
    fn mods_payload(&mut self, id: ConnectionId, channel: &str, data: &[u8]) {
        let Some(player) = self.mod_player(id) else {
            return;
        };
        if unregistered(player.id, channel) {
            return;
        }
        let event = calcite_mod_api::Payload { player, channel: channel.to_owned(), data: data.to_vec() };
        let mut view = self.mods_view();
        host::each::<()>(Kind::Payload, "receiving a payload", |loaded| {
            loaded.notify(&mut view, &Notice::Payload(&event));
            None
        });
    }

    fn mods_refuse_dig(&mut self, id: ConnectionId, info: PlayerInfo, level: usize, request: &play::ActionRequest) -> bool {
        let pos = unpack_block_position(request.position);
        let state = self.state_at(level, pos);
        if request.action == ItemAction::StartDestroyBlock && host::listens(Kind::AttackBlock) {
            let face = Direction::ALL[usize::from(request.direction) % Direction::ALL.len()];
            let event = AttackBlock { player: info.clone(), level: self.mods_level_name(level), pos: block_pos(pos), face, state: state.clone() };
            if !self.mods_act(&Action::AttackBlock(&event)) {
                self.refuse(id, Some(request.sequence), &[pos], false);
                return true;
            }
        }
        if !host::listens(Kind::BeforeBlockBreak) || state == AIR {
            return false;
        }
        let event = BlockBreak { player: info, level: self.mods_level_name(level), pos: block_pos(pos), state };
        let mut view = self.mods_view();
        let refused = host::each(Kind::BeforeBlockBreak, "checking a block break", |loaded| (!loaded.allow(&mut view, &Check::BeforeBlockBreak(&event))).then_some(()));
        if refused.is_some() {
            self.refuse(id, Some(request.sequence), &[pos], false);
            return true;
        }
        false
    }

    /// `true` when every mod passed.
    fn mods_act(&mut self, action: &Action<'_>) -> bool {
        let mut view = self.mods_view();
        let decided = host::each(kind_of(action), "handling an interaction", |loaded| {
            let result = loaded.act(&mut view, action);
            (result != ActionResult::Pass).then_some(result)
        });
        decided.is_none()
    }

    fn refuse(&mut self, id: ConnectionId, sequence: Option<i32>, positions: &[[i32; 3]], inventory: bool) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        if positions.is_empty() {
            if let Some(sequence) = sequence {
                player.acknowledge(sequence, &peer.commands);
            }
        } else {
            player.refuse_block_action(sequence, positions, &peer.commands, &self.shared);
        }
        if inventory {
            player.resync_inventory(&peer.commands, &self.shared);
        }
    }

    fn state_at(&self, level: usize, pos: [i32; 3]) -> String {
        if !self.shared.world.is_loaded(level, pos) {
            return AIR.to_owned();
        }
        state_string(self.shared.world.levels[level].block(pos))
    }

    fn held_item(&self, id: ConnectionId, hand: i32) -> String {
        let Some(stack) = self.player(id).map(|player| player.held_in(hand)).filter(|stack| !stack.is_empty()) else {
            return AIR.to_owned();
        };
        item_name(stack.item)
    }

    /// `ServerMessageEvents.ALLOW_CHAT_MESSAGE`: `false` when a mod refused the message.
    pub(in crate::game) fn mods_allow_chat(&mut self, id: ConnectionId, content: &str) -> bool {
        if !host::listens(Kind::AllowChat) {
            return true;
        }
        let Some(player) = self.mod_player(id) else {
            return true;
        };
        let event = ChatMessage { player, content: content.to_owned() };
        let mut view = self.mods_view();
        host::each(Kind::AllowChat, "checking a chat message", |loaded| (!loaded.allow(&mut view, &Check::AllowChat(&event))).then_some(())).is_none()
    }

    /// `ServerMessageEvents.CHAT_MESSAGE`
    pub(in crate::game) fn mods_chat_sent(&mut self, id: ConnectionId, content: &str) {
        if !host::listens(Kind::Chat) {
            return;
        }
        let Some(player) = self.mod_player(id) else {
            return;
        };
        let event = ChatMessage { player, content: content.to_owned() };
        let mut view = self.mods_view();
        host::each::<()>(Kind::Chat, "seeing a chat message", |loaded| {
            loaded.notify(&mut view, &Notice::Chat(&event));
            None
        });
    }

    /// Why a mod turns away a player who passed `PlayerList.canPlayerLogin`, if one does.
    pub(in crate::game) fn mods_refuse_login(&mut self, id: u128, name: &str) -> Option<Component> {
        if !host::listens(Kind::AllowLogin) {
            return None;
        }
        let login = Login { id: PlayerId(id), name: name.to_owned() };
        LOGGING_IN.set(Some((id, login.name.clone())));
        let mut view = self.mods_view();
        let reason = host::each(Kind::AllowLogin, "letting a player in", |loaded| loaded.refuse_login(&mut view, &login));
        LOGGING_IN.set(None);
        reason.map(|reason| Component::Tag(text_tag(&reason)))
    }

    /// Sends a signed chat message the way a mod asked for, unsigned or as system text. `false` when no mod asked and
    /// vanilla should send it.
    pub(in crate::game) fn mods_deliver_chat(&mut self, id: ConnectionId, message: &PlayerChatMessage, binding: &ChatTypeBinding, filtered: bool) -> bool {
        if !host::listens(Kind::SendChat) || message.is_system() || filtered {
            return false;
        }
        let Some(recipient) = self.player(id).filter(|player| player.sees_player_chat()).map(|player| self.mod_player_info(player)) else {
            return false;
        };
        let sender = self.mod_connection(PlayerId(message.sender)).and_then(|connection| self.mod_player(connection));
        let decorated = binding.decorate(&message.decorated_content());
        let chat = OutgoingChat { sender, recipient, content: message.content.clone(), decorated: tag_text(&decorated) };
        let mut view = self.mods_view();
        let delivery = host::each(Kind::SendChat, "sending a chat message", |loaded| match loaded.send_chat(&mut view, &chat) {
            ChatDelivery::Signed => None,
            other => Some(other),
        });
        match delivery {
            None | Some(ChatDelivery::Signed) => false,
            Some(ChatDelivery::Unsigned) => {
                if let Some(peer) = self.peers.get(&id) {
                    send(&peer.commands, play::disguised_chat(&message.decorated_content(), &binding.packet()));
                }
                true
            }
            Some(ChatDelivery::System(text)) => {
                let unchanged = text == chat.decorated;
                self.tell_player(id, &if unchanged { decorated } else { text_tag(&text) });
                true
            }
        }
    }

    /// Whether a player passes a node's requirement, for the command tree and for running commands.
    pub(in crate::game) fn mods_permitted(&self, uuid: u128, name: &str, node: &str, default_level: u8) -> bool {
        let uuid_text = PlayerId(uuid).to_string();
        host::permissions()
            .and_then(|permissions| permissions.check(&uuid_text, name, node))
            .unwrap_or_else(|| self.shared.players.op_level(uuid) >= default_level)
    }

    /// Moves a player the way `/tp` does, right away, even while a command runs.
    fn mods_teleport(&mut self, id: ConnectionId, level: usize, position: [f64; 3], rotation: Option<[f32; 2]>) -> Result<(), String> {
        if position.iter().any(|axis| !axis.is_finite()) || !super::commands::in_spawnable_bounds(position.map(|axis| axis.floor() as i32)) {
            return Err(format!("{position:?} is outside the world"));
        }
        let (rotation, relatives) = match rotation {
            Some(rotation) => (rotation, Relatives::NONE),
            None => ([0.0, 0.0], Relatives::ROTATION),
        };
        self.set_camera(id, None);
        if self.player(id).is_some_and(PlayListener::is_sleeping) {
            self.wake_up(id, true);
        }
        if self.player(id).is_none_or(PlayListener::is_removed) {
            return Ok(());
        }
        if self.player(id).is_some_and(|player| player.level_index() != level) {
            self.teleport_player_across(id, level, (position, rotation, relatives));
            return Ok(());
        }
        self.remove_player_vehicle(id);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.teleport(&self.shared, &peer.commands, position, rotation, relatives);
            let (entity, placed) = (player.entity_id(), player.position());
            self.entities[level].move_player(entity, placed);
        }
        self.flush_signals(id);
        Ok(())
    }

    fn mods_run_command(&mut self, command: &str) -> Result<(), String> {
        let command = trim_slash(command);
        let successes = Rc::new(Cell::new(0));
        let console = CommandSource { silent: true, ..CommandSource::console(&self.shared.world) };
        let source = console.with_callback(Callback::of(Sink::CountSuccesses(Rc::clone(&successes))));
        parse_line(command, &source).map_err(|error| exception_text(&error))?;
        let queued = self.shared.executing;
        self.perform_command(source, command);
        if queued || successes.get() > 0 {
            Ok(())
        } else {
            Err(format!("/{command} failed"))
        }
    }
}

/// The command tree a player gets: vanilla's for their level, with the mods' commands they may use.
pub(in crate::game) fn command_tree(vanilla: &'static [u8], level: u8, (uuid, name): (u128, &str)) -> std::borrow::Cow<'static, [u8]> {
    let specs = super::commands::mod_commands::added();
    if specs.is_empty() {
        return std::borrow::Cow::Borrowed(vanilla);
    }
    let uuid_text = PlayerId(uuid).to_string();
    let permitted = |node: &str, default_level: u8| {
        host::permissions().and_then(|permissions| permissions.check(&uuid_text, name, node)).unwrap_or(level >= default_level)
    };
    let viewer = tree::Viewer { level, permitted: &permitted };
    std::borrow::Cow::Owned(tree::with_mod_commands(vanilla, specs, &viewer))
}

/// A block a player broke, for `PlayerBlockBreakEvents.AFTER`. The player code cannot reach the mods, so the event waits
/// until the game can.
pub(in crate::game) fn block_broken(player: u128, level: usize, pos: [i32; 3], state: BlockState) {
    if host::listens(Kind::AfterBlockBreak) {
        host::defer(Deferred::BlockBroken { player, level, pos, state: state.id() });
    }
}

fn kind_of(action: &Action<'_>) -> Kind {
    match action {
        Action::AttackBlock(_) => Kind::AttackBlock,
        Action::UseBlock(_) => Kind::UseBlock,
        Action::UseItem(_) => Kind::UseItem,
        Action::UseEntity(_) => Kind::UseEntity,
        Action::AttackEntity(_) => Kind::AttackEntity,
    }
}

fn hand(index: i32) -> Hand {
    if index == 0 { Hand::Main } else { Hand::Off }
}

fn direction(direction: calcite_data::Direction) -> Direction {
    Direction::ALL[direction as usize % Direction::ALL.len()]
}

fn block_pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn item_name(item: u32) -> String {
    calcite_data::registry(ITEMS).and_then(|items| items.name_of(item as usize)).unwrap_or(AIR).to_owned()
}

/// A block state as commands print it: `minecraft:oak_log[axis=y]`.
pub(in crate::game) fn state_string(state: BlockState) -> String {
    let block = state.block();
    let properties: Vec<String> = block
        .properties()
        .filter_map(|property| state.value(property).map(|value| format!("{}={}", property.name(), property.values()[value])))
        .collect();
    if properties.is_empty() { block.name().to_owned() } else { format!("{}[{}]", block.name(), properties.join(",")) }
}

/// A chat component as the game keeps it, from the JSON form mods build.
pub(in crate::game) fn text_tag(text: &Text) -> Tag {
    component_tag(&Value::Object(text.json().clone()))
}

/// The keys of a component in the order `ComponentSerialization` writes them: the contents' own, `extra`, then the
/// style's (`Style.Serializer.MAP_CODEC`).
const CODEC_ORDER: [&str; 32] = [
    "text", "translate", "fallback", "with", "score", "selector", "separator", "keybind", "nbt", "interpret", "block", "entity", "storage", "source", "object", "atlas", "sprite", "player", "hat",
    "type", "extra", "color", "shadow_color", "bold", "italic", "underlined", "strikethrough", "obfuscated", "click_event", "hover_event", "insertion", "font",
];

/// A chat component as vanilla's codec writes it (`ComponentSerialization`): plain text with no style and no siblings
/// is a bare string, here and in siblings, arguments and hover text, and compounds keep Java's key order.
fn component_tag(value: &Value) -> Tag {
    let Value::Object(fields) = value else {
        return json_tag(value);
    };
    if fields.len() == 1 {
        match (fields.get(calcite_mod_api::text::INT_ARGUMENT), fields.get(calcite_mod_api::text::LONG_ARGUMENT)) {
            (Some(number), _) => return Tag::Int(number.as_i64().and_then(|whole| i32::try_from(whole).ok()).unwrap_or(0)),
            (_, Some(number)) => return Tag::Long(number.as_i64().unwrap_or(0)),
            _ => {}
        }
    }
    let mut live: Vec<(&String, &Value)> = fields.iter().filter(|(_, field)| !field.is_null()).collect();
    // The codec writes the contents, then `extra`, then the style, and a compound keeps that order among keys that
    // share a hash bucket, as "text" and "bold" do.
    live.sort_by_key(|(key, _)| CODEC_ORDER.iter().position(|known| known == key).unwrap_or(CODEC_ORDER.len()));
    if let [(key, Value::String(text))] = live[..]
        && key == "text"
    {
        return Tag::String(text.clone());
    }
    let mut compound = Compound::new();
    for (key, field) in live {
        let tag = match (key.as_str(), field) {
            ("extra" | "with", Value::Array(items)) => Tag::List(items.iter().map(component_tag).collect()),
            ("separator", _) => component_tag(field),
            ("hover_event", Value::Object(hover)) => {
                let mut event = Compound::new();
                for (part, value) in hover.iter().filter(|(_, value)| !value.is_null()) {
                    let tag = match (part.as_str(), value) {
                        ("value" | "name", _) => component_tag(value),
                        // `UUIDUtil.CODEC`: four ints as an int array.
                        ("uuid", Value::Array(ints)) => Tag::IntArray(ints.iter().map(|int| int.as_i64().unwrap_or(0) as i32).collect()),
                        _ => json_tag(value),
                    };
                    event.insert(part.clone(), tag);
                }
                Tag::Compound(event.into_java_order())
            }
            _ => json_tag(field),
        };
        compound.insert(key.clone(), tag);
    }
    Tag::Compound(compound.into_java_order())
}

fn json_tag(value: &Value) -> Tag {
    match value {
        Value::Null => Tag::Compound(Compound::new()),
        Value::Bool(flag) => Tag::Byte(i8::from(*flag)),
        Value::Number(number) => match number.as_i64().and_then(|whole| i32::try_from(whole).ok()) {
            Some(whole) => Tag::Int(whole),
            None => Tag::Double(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => Tag::String(text.clone()),
        Value::Array(items) => Tag::List(items.iter().map(json_tag).collect()),
        Value::Object(fields) => {
            let mut compound = Compound::new();
            for (key, field) in fields.iter().filter(|(_, field)| !field.is_null()) {
                compound.insert(key.clone(), json_tag(field));
            }
            Tag::Compound(compound)
        }
    }
}

/// A chat component as JSON, from the form the game keeps it in. Bytes become booleans, as text components use them.
pub(in crate::game) fn tag_text(tag: &Tag) -> Text {
    Text::from_json(tag_json(tag)).unwrap_or_else(|| Text::literal(""))
}

fn tag_json(tag: &Tag) -> Value {
    match tag {
        Tag::Byte(value) => Value::Bool(*value != 0),
        Tag::Short(value) => Value::from(*value),
        Tag::Int(value) => Value::from(*value),
        Tag::Long(value) => Value::from(*value),
        Tag::Float(value) => Number::from_f64(f64::from(*value)).map_or(Value::Null, Value::Number),
        Tag::Double(value) => Number::from_f64(*value).map_or(Value::Null, Value::Number),
        Tag::String(text) => Value::String(text.clone()),
        Tag::List(items) => Value::Array(items.iter().map(tag_json).collect()),
        Tag::Compound(compound) => Value::Object(compound.iter().map(|(key, value)| (key.to_owned(), tag_json(value))).collect::<Map<String, Value>>()),
        Tag::ByteArray(values) => Value::Array(values.iter().map(|value| Value::from(*value)).collect()),
        Tag::IntArray(values) => Value::Array(values.iter().map(|value| Value::from(*value)).collect()),
        Tag::LongArray(values) => Value::Array(values.iter().map(|value| Value::from(*value)).collect()),
    }
}

impl Server for GameView<'_> {
    fn players(&self) -> Vec<PlayerInfo> {
        self.game.in_game().map(|(_, player)| self.game.mod_player_info(player)).collect()
    }

    fn player(&self, id: PlayerId) -> Option<PlayerInfo> {
        self.game.mod_connection(id).and_then(|connection| self.game.mod_player(connection))
    }

    fn player_by_name(&self, name: &str) -> Option<PlayerInfo> {
        self.game.in_game().find(|(_, player)| player.profile.name.eq_ignore_ascii_case(name)).map(|(_, player)| self.game.mod_player_info(player))
    }

    fn send_message(&mut self, to: PlayerId, text: &Text) {
        if let Some(connection) = self.game.mod_connection(to) {
            self.game.tell_player(connection, &text_tag(text));
        }
    }

    fn send_action_bar(&mut self, to: PlayerId, text: &Text) {
        if let Some(connection) = self.game.mod_connection(to) {
            self.game.send_system_chat(connection, &SystemChat::new(&text_tag(text), true));
        }
    }

    fn send_title(&mut self, to: PlayerId, title: &Text, subtitle: Option<&Text>, times: TitleTimes) {
        let Some(peer) = self.game.mod_connection(to).and_then(|connection| self.game.peers.get(&connection)) else {
            return;
        };
        send(&peer.commands, play::set_titles_animation(times.fade_in, times.stay, times.fade_out));
        if let Some(subtitle) = subtitle {
            send(&peer.commands, play::set_subtitle_text(&text_tag(subtitle)));
        }
        send(&peer.commands, play::set_title_text(&text_tag(title)));
    }

    fn broadcast(&mut self, text: &Text) {
        self.game.broadcast_system_message(&text_tag(text));
    }

    fn log(&self, level: LogLevel, message: &str) {
        match level {
            LogLevel::Info => log::info(message),
            LogLevel::Warn => log::warn(message),
            LogLevel::Error => log::error(message),
        }
    }

    fn levels(&self) -> Vec<LevelId> {
        self.game.shared.world.levels.iter().map(|level| LevelId(level.name.clone())).collect()
    }

    fn block(&self, level: &LevelId, pos: BlockPos) -> Option<String> {
        let index = self.game.shared.world.level_index(level.as_str())?;
        let pos = [pos.x, pos.y, pos.z];
        self.game.shared.world.is_loaded(index, pos).then(|| state_string(self.game.shared.world.levels[index].block(pos)))
    }

    fn set_block(&mut self, level: &LevelId, pos: BlockPos, state: &str) -> Result<(), String> {
        self.game.mods_run_command(&format!("execute in {level} run setblock {} {} {} {state}", pos.x, pos.y, pos.z))
    }

    fn teleport(&mut self, player: PlayerId, level: &LevelId, position: [f64; 3], rotation: Option<[f32; 2]>) -> Result<(), String> {
        let connection = self.game.mod_connection(player).ok_or_else(|| format!("{player} is not in the game"))?;
        let index = self.game.shared.world.level_index(level.as_str()).ok_or_else(|| format!("there is no dimension {level}"))?;
        self.game.mods_teleport(connection, index, position, rotation)
    }

    fn give(&mut self, player: PlayerId, item: &ItemSpec) -> Result<(), String> {
        if self.game.mod_connection(player).is_none() {
            return Err(format!("{player} is not in the game"));
        }
        self.game.mods_run_command(&format!("give {player} {} {}", item.command_text(), item.count))
    }

    fn kick(&mut self, player: PlayerId, reason: &Text) {
        if let Some(connection) = self.game.mod_connection(player) {
            self.game.disconnect(connection, Component::Tag(text_tag(reason)));
        }
    }

    fn op_level(&self, player: PlayerId) -> u8 {
        self.game.shared.players.op_level(player.0)
    }

    fn has_permission(&self, player: PlayerId, node: &str, default_level: u8) -> bool {
        let name = self.game.mod_connection(player).and_then(|connection| self.game.player(connection)).map(|player| player.profile.name.clone());
        let name = name.or_else(|| LOGGING_IN.with_borrow(|login| login.as_ref().filter(|(id, _)| *id == player.0).map(|(_, name)| name.clone()))).unwrap_or_default();
        self.game.mods_permitted(player.0, &name, node, default_level)
    }

    fn run_command(&mut self, command: &str) -> Result<(), String> {
        self.game.mods_run_command(command)
    }

    fn tick_count(&self) -> u64 {
        self.game.tick_count
    }

    fn send_payload(&mut self, to: PlayerId, channel: &str, data: &[u8]) {
        let Some(peer) = self.game.mod_connection(to).and_then(|connection| self.game.peers.get(&connection)) else {
            return;
        };
        let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
        if packet.utf(channel, MAX_CHANNEL).is_ok() {
            send(&peer.commands, packet.bytes(data).finish());
        }
    }

    fn unregister_channel(&mut self, player: PlayerId, channel: &str) {
        if self.game.mod_connection(player).is_none() {
            return;
        }
        {
            let mut unregistered = UNREGISTERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if unregistered.iter().any(|(known, name)| *known == player && name == channel) {
                return;
            }
            unregistered.push((player, channel.to_owned()));
        }
        self.send_payload(player, UNREGISTER_CHANNEL, channel.as_bytes());
    }

    fn ender_chest(&self, player: PlayerId) -> Option<Tag> {
        let connection = self.game.mod_connection(player)?;
        let items = self.game.player(connection)?.ender_items();
        let slots = items.iter().enumerate().filter_map(|(slot, stack)| Some(calcite_items::ItemStack::encode_slotted(slot as u8, stack.as_ref()?)));
        Some(Tag::List(slots.collect()))
    }

    fn world_dir(&self) -> std::path::PathBuf {
        self.game.shared.world.dir.clone()
    }

    fn load_chunk(&mut self, level: &LevelId, x: i32, z: i32) -> Option<u64> {
        let index = self.game.shared.world.level_index(level.as_str())?;
        self.game.shared.world.levels[index].chunk_map.add_ticket_with_radius((x, z), crate::world::chunk_map::KINDS.mod_loading, 0);
        let mut requests = chunk_requests();
        let id = requests.1;
        requests.1 += 1;
        requests.0.push(ChunkRequest { id, level: index, pos: (x, z) });
        Some(id)
    }

    fn chunk_loaded(&self, level: &LevelId, x: i32, z: i32) -> bool {
        let world = &self.game.shared.world;
        world.level_index(level.as_str()).is_some_and(|index| world.levels[index].chunk_map.is_full((x, z)))
    }

    fn level_dir(&self, level: &LevelId) -> Option<std::path::PathBuf> {
        let world = &self.game.shared.world;
        world.level_index(level.as_str())?;
        Some(calcite_world::dimension_folder(&world.dir, level.as_str()))
    }

    fn world_border(&self, level: &LevelId) -> Option<calcite_mod_api::WorldBorder> {
        let world = &self.game.shared.world;
        let border = &world.levels[world.level_index(level.as_str())?].border;
        let (x, z) = border.center();
        Some(calcite_mod_api::WorldBorder { center: [x, z], size: border.size() })
    }

    fn spawn(&self) -> calcite_mod_api::Spawn {
        let spawn = &self.game.shared.world.respawn_data;
        calcite_mod_api::Spawn { level: LevelId(spawn.dimension.clone()), pos: BlockPos::new(spawn.x, spawn.y, spawn.z), yaw: spawn.yaw, pitch: spawn.pitch }
    }

    fn max_world_size(&self) -> i32 {
        self.game.shared.properties.max_world_size
    }

    fn server_ip(&self) -> String {
        self.game.shared.properties.server_ip.clone()
    }

    fn server_port(&self) -> u16 {
        u16::try_from(self.game.shared.properties.server_port).unwrap_or(25565)
    }

    fn online_mode(&self) -> bool {
        self.game.shared.properties.online_mode
    }

    fn display_name(&self, player: PlayerId) -> Option<Text> {
        let connection = self.game.mod_connection(player)?;
        let shown = self.game.player(connection)?.display_name(&self.game.scoreboard);
        Some(tag_text(&shown))
    }

    fn network_thread(&self, player: PlayerId) -> Option<String> {
        let connection = self.game.mod_connection(player).or_else(|| LEAVING.get().filter(|(leaving, _)| *leaving == player.0).map(|(_, connection)| connection))?;
        Some(log::network_thread(connection))
    }

    fn coordinate_scale(&self, level: &LevelId) -> f64 {
        self.game.shared.world.levels.iter().find(|known| known.name == level.0).map_or(1.0, |known| known.dimension_type.coordinate_scale)
    }

    fn block_states(&self) -> Vec<calcite_mod_api::BlockStateInfo> {
        chunks::block_states()
    }

    fn biome_names(&self) -> Vec<String> {
        calcite_world::biome_registry().iter().map(|name| (*name).to_owned()).collect()
    }

    fn saved_chunks(&self, level: &LevelId) -> Option<std::sync::Arc<dyn calcite_mod_api::SavedChunks>> {
        let world = &self.game.shared.world;
        let index = world.level_index(level.as_str())?;
        Some(std::sync::Arc::new(chunks::Saved { io: world.io_handle()?, level: index, dimension: world.levels[index].dimension_type, worldgen: world.worldgen(index) }))
    }

    fn has_sky_light(&self, level: &LevelId) -> bool {
        self.game.shared.world.levels.iter().find(|known| known.name == level.0).is_none_or(|known| known.dimension_type.has_skylight)
    }

    fn level_bounds(&self, level: &LevelId) -> Option<(i32, i32)> {
        let known = self.game.shared.world.levels.iter().find(|known| known.name == level.0)?;
        Some((known.dimension_type.min_y, known.dimension_type.height))
    }

    fn hashed_seed(&self) -> i64 {
        calcite_worldgen::biome_manager::obfuscate_seed(self.game.shared.world.seed)
    }

    fn remote(&self) -> std::sync::Arc<dyn calcite_mod_api::Remote> {
        remote::remote(&self.game.shared.events)
    }

    fn idle_time(&self, player: PlayerId) -> Option<std::time::Duration> {
        let listener = self.game.player(self.game.mod_connection(player)?)?;
        let now = self.game.shared.millis(crate::clock::Moment::now());
        Some(std::time::Duration::from_millis(listener.idle_millis(now)))
    }

    fn experience_level(&self, player: PlayerId) -> Option<i32> {
        let connection = self.game.mod_connection(player)?;
        self.game.player(connection).map(PlayListener::experience_level)
    }

    fn take_experience_levels(&mut self, player: PlayerId, levels: i32) -> bool {
        let Some(connection) = self.game.mod_connection(player) else {
            return false;
        };
        self.game.player_mut(connection).map(|listener| listener.give_experience_levels(-levels.max(0))).is_some()
    }

    /// The other mods hear the signal at once, as an event bus calls its subscribers; the sender, out of its slot while
    /// it runs, is passed over.
    fn signal(&mut self, signal: &calcite_mod_api::Signal) {
        host::each::<()>(Kind::Signal, "hearing another mod", |loaded| {
            loaded.notify(&mut *self, &Notice::Signal(signal));
            None
        });
    }

    fn command_usage(&self, command: &str, source: &calcite_mod_api::CommandSource) -> Vec<String> {
        let tree = &super::commands::COMMANDS.tree;
        let Some(node) = tree.child(calcite_brigadier::ROOT, command) else {
            return Vec::new();
        };
        let asking = CommandSource { permission: source.op_level, ..CommandSource::console(&self.game.shared.world) };
        calcite_brigadier::usage::smart_usage::<super::commands::Vanilla>(tree, node, &Rc::new(asking)).into_iter().map(|(_, line)| line).collect()
    }

    fn data_version(&self) -> i32 {
        calcite_data::WORLD_VERSION
    }

    fn show_boss_bar(&mut self, id: u128, bar: &calcite_mod_api::BossBar, viewers: &[(PlayerId, bool)]) {
        let connections: Vec<(Option<ConnectionId>, bool)> = viewers.iter().map(|(player, add)| (self.game.mod_connection(*player), *add)).collect();
        let mut out = Vec::new();
        boss_bars::show(id, bar, &connections, &mut out);
        for (connection, packet) in out {
            if let Some(peer) = self.game.peers.get(&connection) {
                send(&peer.commands, packet);
            }
        }
    }

    fn remove_boss_bar(&mut self, id: u128) {
        let mut out = Vec::new();
        boss_bars::remove(id, &mut out);
        for (connection, packet) in out {
            if let Some(peer) = self.game.peers.get(&connection) {
                send(&peer.commands, packet);
            }
        }
    }
}

thread_local! {
    /// The player whose `DISCONNECT` the mods are hearing, with their connection: they are already out of the game.
    static LEAVING: Cell<Option<(u128, ConnectionId)>> = const { Cell::new(None) };
    /// The player the mods are asked about before they enter the world, for permissions granted by name.
    static LOGGING_IN: RefCell<Option<(u128, String)>> = const { RefCell::new(None) };
}

/// Marks a leaving player for as long as it lives.
struct Leaving;

impl Leaving {
    fn set(player: u128, connection: ConnectionId) -> Leaving {
        LEAVING.set(Some((player, connection)));
        Leaving
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        LEAVING.set(None);
    }
}

/// Channels unregistered for single players (`ServerPlayNetworking.unregisterReceiver`), until they leave.
static UNREGISTERED: std::sync::Mutex<Vec<(PlayerId, String)>> = std::sync::Mutex::new(Vec::new());

/// A chunk a mod asked for, which holds its ticket until it is full.
struct ChunkRequest {
    id: u64,
    level: usize,
    pos: (i32, i32),
}

/// The mods' chunk requests, the next request id, and whether chunks finished loading since the chunk system last ran
/// while the server was paused.
static CHUNK_REQUESTS: std::sync::Mutex<(Vec<ChunkRequest>, u64, bool)> = std::sync::Mutex::new((Vec::new(), 1, false));

fn chunk_requests() -> std::sync::MutexGuard<'static, (Vec<ChunkRequest>, u64, bool)> {
    CHUNK_REQUESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn unregistered(player: PlayerId, channel: &str) -> bool {
    UNREGISTERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|(known, name)| *known == player && name == channel)
}

fn forget_unregistered(player: &PlayListener) {
    let id = PlayerId(player.uuid());
    UNREGISTERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(known, _)| *known != id);
}


/// The vanilla block a modded one stands in for, where a mod's Mixin widened `state.is(Blocks.X)`; the block itself
/// otherwise.
pub(in crate::game) fn block_like(block: calcite_data::Block) -> calcite_data::Block {
    host::content::block_like(block)
}

/// A minecart's top speed, blocks per tick, after the mods' hooks: `base` is what the game would use.
pub(in crate::game) fn minecart_max_speed(base: f64, entity: &super::entities::Entity, world: &crate::world::World, level: usize) -> f64 {
    let hooks = host::content::minecart_speed_hooks();
    if hooks.is_empty() {
        return base;
    }
    let place = &world.levels[level];
    let id = calcite_mod_api::LevelId::new(place.name.clone());
    let blocks = |pos: calcite_mod_api::BlockPos| {
        let at = [pos.x, pos.y, pos.z];
        if world.is_loaded(level, at) { state_string(place.block(at)) } else { "minecraft:air".to_owned() }
    };
    let mut speed = base;
    for hook in hooks {
        let query = calcite_mod_api::MinecartSpeed::new(entity.uuid, &id, (entity.body.position, entity.body.delta), place.game_time(), speed, &blocks);
        if let Some(answer) = hook.call(|hook| hook(&query)).filter(|answer| answer.is_finite() && *answer >= 0.0) {
            speed = answer;
        }
    }
    speed
}

/// The push a powered rail gives a moving cart in the old minecart behaviour, after the mods' hooks.
pub(in crate::game) fn powered_rail_push(rail: BlockState, push: f64) -> f64 {
    let hooks = host::content::rail_push_hooks();
    if hooks.is_empty() {
        return push;
    }
    let state = state_string(rail);
    hooks.iter().fold(push, |push, hook| hook.call(|hook| hook(&state, push)).filter(|answer| answer.is_finite()).unwrap_or(push))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::Color;

    #[test]
    fn text_survives_the_trip_through_nbt() {
        let text = Text::literal("a").color(Color::Gold).bold().append(Text::literal("b").run_command("/home"));
        assert_eq!(tag_text(&text_tag(&text)), text);
    }
}
