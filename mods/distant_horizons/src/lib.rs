//! Distant Horizons 3.5.0 (`distanthorizons`), its server side rewritten for Calcite: clients with the mod get level
//! keys, a negotiated session config and, in later milestones, the LOD data they render beyond the view distance.
//! See `docs/DH-SERVER-PLAN.md` for the milestones; this file follows `ServerPlayerStateManager`, `ServerPlayerState`
//! and `NetworkSession`.

pub mod config;
pub mod protocol;

use std::collections::HashMap;

use calcite_mod_api::{Ctx, LevelId, LogLevel, Mod, Payload, PlayerId, PlayerInfo, Registrar};

use crate::config::Config;
use crate::protocol::{CHANNEL, Decoded, Message, SessionConfig};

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
}

#[derive(Default)]
pub struct DistantHorizons {
    config: Config,
    sessions: HashMap<u128, Session>,
    /// Messages from players who have not joined yet (`messageQueueByPlayerWrapper`).
    queued: HashMap<u128, Vec<Decoded>>,
}

impl Mod for DistantHorizons {
    fn id(&self) -> &'static str {
        "distanthorizons"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        for line in [
            "Initializing Distant Horizons server, firing DhApiBeforeDhInitEvent event...".to_owned(),
            format!("Distant Horizons, Version: {VERSION}"),
            "Initialising config for [DistantHorizons]".to_owned(),
            "[DistantHorizons] Config initialised".to_owned(),
            "Dimension ignoring disabled, DH will render all dimensions.".to_owned(),
            "Distant Horizons server Initialized, adding event subscribers...".to_owned(),
        ] {
            registrar.log(LogLevel::Info, line);
        }
        self.config = Config::load(&calcite_mod_api::config::path(""));
        registrar.on_server_starting(|mod_, ctx| mod_.levels_loaded(ctx));
        registrar.on_server_stopped(|mod_, ctx| mod_.levels_closed(ctx));
        registrar.on_join(|mod_, ctx, player| mod_.joined(ctx, player));
        registrar.on_disconnect(|mod_, ctx, player| {
            log_on_network_thread(ctx, player.id, LogLevel::Info, &format!("Player [{}] disconnected.", player.name));
            mod_.sessions.remove(&player.id.0);
        });
        registrar.on_payload(CHANNEL, |mod_, ctx, payload| mod_.received(ctx, payload));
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
    /// `ServerApi.serverLoadEvent` and `serverLevelLoadEvent` for each level.
    fn levels_loaded(&mut self, ctx: &mut Ctx<'_, Self>) {
        ctx.log(LogLevel::Info, "Distant Horizons server Initialized at ");
        for level in ctx.levels() {
            let folder = level_data_folder(&level);
            ctx.log(LogLevel::Info, &format!("Started DhServerLevel for [{}] at [[LocalSaveStructure@({folder})]].", wrapped_level(ctx, &level)));
        }
    }

    /// `serverLevelUnloadEvent` for each level, then `serverUnloadEvent`.
    fn levels_closed(&mut self, ctx: &mut Ctx<'_, Self>) {
        let levels = ctx.levels();
        for level in &levels {
            ctx.log(LogLevel::Info, &format!("Closed DHLevel for [{}].", wrapped_level(ctx, level)));
        }
        ctx.log(LogLevel::Info, "Closed DhWorld of type [SERVER_ONLY].");
        ctx.log(LogLevel::Info, "Closed DhWorld of type [SERVER_ONLY].");
        ctx.log(LogLevel::Info, "Shutting down PriorityTaskPicker thread pool...");
        ctx.log(LogLevel::Info, &format!("Closing all [{}] databases...", levels.len()));
    }

    /// `registerJoinedPlayer`, then the messages that came before.
    fn joined(&mut self, ctx: &mut Ctx<'_, Self>, player: &PlayerInfo) {
        ctx.log(LogLevel::Info, &format!("Player [{}] joined.", player.name));
        self.sessions.insert(player.id.0, Session::default());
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
                let message = Message::LevelInit {
                    level_key: self.config.level_key(&dimension, ctx.hashed_seed()),
                    dimension,
                    server_key: self.config.sent_server_key(),
                    server_time: now_millis(),
                };
                send(ctx, player.id, &message);
            }
            // Requests and cancels are served from milestone 3; other messages have no handler on the server.
            Decoded::Message(_) => {}
        }
    }

    /// `sendConfigMessage`: the generation centre scaled to the player's level, constrained by the client's config.
    fn send_config(&self, ctx: &mut Ctx<'_, Self>, player: &PlayerInfo) {
        let Some(client) = self.sessions.get(&player.id.0).and_then(|session| session.client_config) else {
            return;
        };
        let scale = ctx.coordinate_scale(&player.level);
        let mut server = self.config.session();
        server.generation_center_chunk_x = (f64::from(self.config.generation_center_chunk_x) / scale) as i32;
        server.generation_center_chunk_z = (f64::from(self.config.generation_center_chunk_z) / scale) as i32;
        send(ctx, player.id, &Message::SessionConfig(server.constrained_by(&client)));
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
    }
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
