//! The data each event carries. Registering for an event happens on [`Registrar`](crate::Registrar); its methods are named
//! after the Fabric API event they match.

use crate::types::{BlockPos, Direction, Hand, LevelId, PlayerInfo};

/// `PlayerBlockBreakEvents`: a player breaking a block.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockBreak {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub pos: BlockPos,
    /// The block state, as [`Server::block`](crate::Server::block) prints it.
    pub state: String,
}

/// `AttackBlockCallback`: a player starting to hit a block.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackBlock {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub pos: BlockPos,
    pub face: Direction,
    pub state: String,
}

/// `UseBlockCallback`: a player right-clicking a block, which places the held block or uses the clicked one.
#[derive(Debug, Clone, PartialEq)]
pub struct UseBlock {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub hand: Hand,
    /// The block that was clicked.
    pub pos: BlockPos,
    pub face: Direction,
    /// Where on the block, in world coordinates.
    pub hit: [f64; 3],
    pub state: String,
    /// The identifier of the item in that hand, or `minecraft:air`.
    pub item: String,
}

impl UseBlock {
    /// The position a block placed by this click goes to, unless the clicked block is replaceable.
    pub fn placed_pos(&self) -> BlockPos {
        self.pos.offset(self.face)
    }
}

/// `UseItemCallback`: a player right-clicking with an item without aiming at a block.
#[derive(Debug, Clone, PartialEq)]
pub struct UseItem {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub hand: Hand,
    pub item: String,
}

/// An entity a player interacted with.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityInfo {
    /// The entity's network id for this session.
    pub network_id: i32,
    /// Its type, such as `minecraft:villager`, or `minecraft:player`.
    pub kind: String,
    pub position: [f64; 3],
    /// Set when the entity is a player.
    pub player: Option<PlayerInfo>,
}

/// `UseEntityCallback`: a player right-clicking an entity.
#[derive(Debug, Clone, PartialEq)]
pub struct UseEntity {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub hand: Hand,
    pub entity: EntityInfo,
    /// Where on the entity, relative to its position.
    pub location: [f64; 3],
}

/// `AttackEntityCallback`: a player hitting an entity.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackEntity {
    pub player: PlayerInfo,
    pub level: LevelId,
    pub entity: EntityInfo,
}

/// `ServerMessageEvents`: a chat message a player sent.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub player: PlayerInfo,
    /// What they typed, unformatted.
    pub content: String,
}

/// A signed chat message about to go to one player: player chat, `/say`, `/me`, `/msg` and `/teammsg` all pass here.
#[derive(Debug, Clone, PartialEq)]
pub struct OutgoingChat {
    /// Who sent it, when a player did.
    pub sender: Option<PlayerInfo>,
    pub recipient: PlayerInfo,
    /// What the sender typed.
    pub content: String,
    /// The line as vanilla shows it, with the chat type's decoration, such as `<Steve> hello`.
    pub decorated: crate::Text,
}

/// A player who passed the server's own login checks (bans, the whitelist, a full server) and is about to enter the
/// world. They are not in the game yet, so [`Server::player`](crate::Server::player) does not know them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub id: crate::PlayerId,
    pub name: String,
}

/// How a signed chat message goes to one player, as a mod answers [`OutgoingChat`].
#[derive(Debug, Clone, PartialEq)]
pub enum ChatDelivery {
    /// As vanilla sends it, signature and all.
    Signed,
    /// Without its signature, so it cannot be reported. The client still shows it as chat from the sender, decorated
    /// the same way.
    Unsigned,
    /// As this system text instead: no sender, no signature, and the client's chat settings treat it like a server
    /// message.
    System(crate::Text),
}

/// A custom payload a client sent, for `ServerPlayNetworking.registerGlobalReceiver`.
#[derive(Debug, Clone, PartialEq)]
pub struct Payload {
    pub player: PlayerInfo,
    pub channel: String,
    pub data: Vec<u8>,
}

/// What a mod announces to the others with [`Ctx::signal`](crate::Ctx::signal), as a Fabric mod's own API fires
/// events that other mods subscribe to (`ChunkyAPI.onGenerationProgress`, which Distant Horizons listens for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    /// The id of the mod that sent it.
    pub from: String,
    /// What happened, named by the sending mod: `<mod id>:<event>`.
    pub name: String,
    /// The event's fields, in an order the sending mod documents.
    pub args: Vec<String>,
}

/// A chunk a mod asked for with [`Server::load_chunk`](crate::Server::load_chunk) is loaded at full status. The server
/// has removed the mod's ticket, so the chunk unloads as vanilla would, unless something else keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkLoaded {
    /// What `load_chunk` answered.
    pub request: u64,
    pub level: crate::LevelId,
    pub x: i32,
    pub z: i32,
}

/// A full chunk and what it held at the event: `ServerChunkEvents.CHUNK_LOAD` when it joins its level, or a save to
/// disk (DH's `MixinChunkMap.onChunkSave`).
#[derive(Clone)]
pub struct ChunkEvent {
    pub level: crate::LevelId,
    pub chunk: crate::chunk::ChunkSnapshot,
    /// For a load, `CHUNK_LOAD`'s `generated`: the chunk was made now, not read from disk.
    pub generated: bool,
}

impl std::fmt::Debug for ChunkEvent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ChunkEvent").field("level", &self.level).field("x", &self.chunk.x()).field("z", &self.chunk.z()).field("generated", &self.generated).finish()
    }
}
