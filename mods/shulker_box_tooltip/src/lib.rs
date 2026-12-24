//! ShulkerBoxTooltip 5.4.4 (`shulkerboxtooltip`), its server side rewritten for Calcite.
//!
//! The mod is mostly a client mod: it draws previews of containers in tooltips. On a server it adds what a client cannot
//! know by itself, to clients that have the mod and shake hands:
//! - the handshake (`shulkerboxtooltip:c2s_handshake`, answered on `shulkerboxtooltip:s2c_handshake` with the server's
//!   protocol version and its synchronized settings),
//! - the player's ender chest contents (`shulkerboxtooltip:ec_update`): after the handshake, when the player changes
//!   dimension, when the client asks (`shulkerboxtooltip:ec_update_req`), and, with `enderChestSyncType` ACTIVE, at
//!   most once a second while the ender chest changes,
//! - `config/shulkerboxtooltip.json5`, read and written back at startup as the original does.
//!
//! The messages, their bytes and the log lines are the original's (`ServerNetworking`, `C2SHandshakeStart`,
//! `S2CEnderChestUpdate`, `EnderChestListener`).

mod config;
mod json5;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use calcite_mod_api::nbt::{self, Compound, Tag};
use calcite_mod_api::{Ctx, LogLevel, Mod, Payload, PlayerId, PlayerInfo, Registrar};

pub use config::{Configuration, EnderChestSync};

pub const HANDSHAKE_START: &str = "shulkerboxtooltip:c2s_handshake";
pub const HANDSHAKE_RESPONSE: &str = "shulkerboxtooltip:s2c_handshake";
pub const ENDER_CHEST_UPDATE: &str = "shulkerboxtooltip:ec_update";
pub const ENDER_CHEST_UPDATE_REQUEST: &str = "shulkerboxtooltip:ec_update_req";
/// `ProtocolVersion.CURRENT`.
pub const PROTOCOL: (i32, i32) = (2, 0);
/// `EnderChestListener.DEBOUNCE_DELAY_MS`.
const DEBOUNCE: Duration = Duration::from_millis(1000);
const TICK: Duration = Duration::from_millis(50);
/// The plugins `PluginManager` finds: mods with a `shulkerboxtooltip` entrypoint, on this server only the mod itself.
const PLUGINS: [&str; 1] = ["shulkerboxtooltip"];
/// The preview providers `ShulkerBoxTooltip.registerProviders` registers: 17 shulker boxes, a chest, 8 copper chests,
/// 11 other block containers, 12 shelves, a lectern, the ender chest and 17 bundles.
const PROVIDERS: usize = 68;

/// `EnderChestListener`: sends a player's ender chest when it changes, at most once a second.
struct Listener {
    scheduled: bool,
    last_sent: Instant,
}

pub struct ShulkerBoxTooltip {
    path: PathBuf,
    config: Configuration,
    /// Players whose client shook hands, with its protocol version (`ServerNetworking.CLIENTS`).
    clients: HashMap<PlayerId, (i32, i32)>,
    listeners: HashMap<PlayerId, Listener>,
    providers_loaded: bool,
}

impl Default for ShulkerBoxTooltip {
    fn default() -> ShulkerBoxTooltip {
        ShulkerBoxTooltip::at(calcite_mod_api::config::path(config::FILE))
    }
}

impl ShulkerBoxTooltip {
    /// Keeps its settings at `path` instead of `config/shulkerboxtooltip.json5`.
    pub fn at(path: PathBuf) -> ShulkerBoxTooltip {
        ShulkerBoxTooltip { path, config: Configuration::default(), clients: HashMap::new(), listeners: HashMap::new(), providers_loaded: false }
    }

    pub fn config(&self) -> &Configuration {
        &self.config
    }

    /// `C2SHandshakeStart.Type.onReceive`.
    fn handshake(&mut self, ctx: &mut Ctx<'_, ShulkerBoxTooltip>, payload: &Payload) {
        let player = &payload.player;
        let name = &player.name;
        let Some((major, minor)) = protocol_version(&payload.data) else {
            ctx.log(LogLevel::Error, &format!("[ShulkerBoxTooltip] {name}: received invalid handshake packet"));
            ctx.unregister_channel(player.id, HANDSHAKE_START);
            return;
        };
        ctx.log(LogLevel::Info, &format!("[ShulkerBoxTooltip] {name}: protocol version: {major}.{minor}"));
        if major != PROTOCOL.0 {
            ctx.log(LogLevel::Error, &format!("[ShulkerBoxTooltip] {name}: incompatible client protocol version, expected {}, got {major}", PROTOCOL.0));
            ctx.unregister_channel(player.id, HANDSHAKE_START);
            return;
        }
        let mut response = Vec::new();
        response.extend_from_slice(&PROTOCOL.0.to_be_bytes());
        response.extend_from_slice(&PROTOCOL.1.to_be_bytes());
        nbt::write_any(Some(&synchronized(&self.config)), &mut response);
        ctx.send_payload(player.id, HANDSHAKE_RESPONSE, &response);
        self.add_client(ctx, player, (major, minor));
    }

    /// `ServerNetworking.addClient`.
    fn add_client(&mut self, ctx: &mut Ctx<'_, ShulkerBoxTooltip>, player: &PlayerInfo, version: (i32, i32)) {
        self.clients.insert(player.id, version);
        self.load_providers(ctx);
        let sync = self.config.ender_chest_sync;
        if sync != EnderChestSync::None {
            send_ender_chest(ctx, player.id);
        }
        if sync == EnderChestSync::Active {
            self.listeners.entry(player.id).or_insert_with(|| Listener { scheduled: false, last_sent: Instant::now().checked_sub(DEBOUNCE).unwrap_or_else(Instant::now) });
        }
    }

    /// `PluginManager.loadProviders`, which only logs on a server.
    fn load_providers(&mut self, ctx: &Ctx<'_, ShulkerBoxTooltip>) {
        if std::mem::replace(&mut self.providers_loaded, true) {
            return;
        }
        let loading = match PLUGINS.len() {
            0 => "Loading 0 plugins".to_owned(),
            1 => format!("Loading 1 plugin: {}", PLUGINS[0]),
            count => format!("Loading {count} plugins: {}", PLUGINS.join(", ")),
        };
        ctx.log(LogLevel::Info, &format!("[ShulkerBoxTooltip Plugins] {loading}"));
        let unit = if PROVIDERS == 1 { "provider" } else { "providers" };
        ctx.log(LogLevel::Info, &format!("[ShulkerBoxTooltip Plugins] Registered {PROVIDERS} {unit} for mod {}", PLUGINS[0]));
    }

    /// `ServerNetworking.removeClient`.
    fn remove_client(&mut self, player: &PlayerInfo) {
        self.clients.remove(&player.id);
        self.listeners.remove(&player.id);
    }

    /// `ServerNetworking.onPlayerChangeWorld`.
    fn changed_level(&mut self, ctx: &mut Ctx<'_, ShulkerBoxTooltip>, player: &PlayerInfo) {
        if self.clients.contains_key(&player.id) && self.config.ender_chest_sync != EnderChestSync::None {
            send_ender_chest(ctx, player.id);
        }
    }

    /// `EnderChestListener.containerChanged`.
    fn ender_chest_changed(&mut self, ctx: &mut Ctx<'_, ShulkerBoxTooltip>, player: PlayerId) {
        if !self.clients.contains_key(&player) {
            self.listeners.remove(&player);
            return;
        }
        let Some(listener) = self.listeners.get_mut(&player).filter(|listener| !listener.scheduled) else {
            return;
        };
        listener.scheduled = true;
        let wait = (listener.last_sent + DEBOUNCE).saturating_duration_since(Instant::now());
        if wait.is_zero() {
            self.send_update(ctx, player);
        } else {
            let ticks = u32::try_from(wait.as_millis().div_ceil(TICK.as_millis())).unwrap_or(u32::MAX);
            ctx.schedule(ticks, move |tooltip: &mut ShulkerBoxTooltip, ctx| tooltip.send_update(ctx, player));
        }
    }

    /// `EnderChestListener.sendUpdate`.
    fn send_update(&mut self, ctx: &mut Ctx<'_, ShulkerBoxTooltip>, player: PlayerId) {
        let available = self.clients.contains_key(&player);
        let Some(listener) = self.listeners.get_mut(&player) else {
            return;
        };
        listener.scheduled = false;
        if available {
            listener.last_sent = Instant::now();
            send_ender_chest(ctx, player);
        }
    }
}

/// `ProtocolVersion.readFromPacketBuf`: two big-endian ints, or nothing when the payload is too short.
fn protocol_version(data: &[u8]) -> Option<(i32, i32)> {
    let major = i32::from_be_bytes(data.get(0..4)?.try_into().ok()?);
    let minor = i32::from_be_bytes(data.get(4..8)?.try_into().ok()?);
    Some((major, minor))
}

/// The settings marked `@Synchronize`, as the config tree writes them: `{server: {clientIntegration, enderChestSyncType}}`.
fn synchronized(config: &Configuration) -> Tag {
    let mut server = Compound::new();
    server.insert("clientIntegration".to_owned(), Tag::Byte(i8::from(config.client_integration)));
    server.insert("enderChestSyncType".to_owned(), Tag::String(config.ender_chest_sync.name().to_owned()));
    let mut root = Compound::new();
    root.insert("server".to_owned(), Tag::Compound(server.into_java_order()));
    Tag::Compound(root.into_java_order())
}

/// `S2CEnderChestUpdate`: `{inv: [...]}` with the player's ender chest as vanilla stores it.
fn send_ender_chest(ctx: &mut Ctx<'_, ShulkerBoxTooltip>, player: PlayerId) {
    let Some(inventory) = ctx.ender_chest(player) else {
        return;
    };
    let mut compound = Compound::new();
    compound.insert("inv".to_owned(), inventory);
    let mut data = Vec::new();
    nbt::write_any(Some(&Tag::Compound(compound)), &mut data);
    ctx.send_payload(player, ENDER_CHEST_UPDATE, &data);
}

impl Mod for ShulkerBoxTooltip {
    fn id(&self) -> &'static str {
        "shulkerboxtooltip"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        let (config, notes) = config::register(&self.path);
        self.config = config;
        for (level, line) in notes {
            registrar.log(level, line);
        }
        // ServerNetworkingImpl.init: the server side only exists with clientIntegration on.
        if !self.config.client_integration {
            return;
        }
        // `C2SMessages.registerAllFor`, at `ServerPlayConnectionEvents.INIT`.
        registrar.on_connection_payload(HANDSHAKE_START, ShulkerBoxTooltip::handshake);
        registrar.on_connection_payload(ENDER_CHEST_UPDATE_REQUEST, |_: &mut ShulkerBoxTooltip, ctx, payload: &Payload| send_ender_chest(ctx, payload.player.id));
        registrar.on_disconnect(|tooltip: &mut ShulkerBoxTooltip, _, player: &PlayerInfo| tooltip.remove_client(player));
        registrar.on_player_change_level(ShulkerBoxTooltip::changed_level);
        registrar.on_ender_chest_changed(|tooltip: &mut ShulkerBoxTooltip, ctx, player: &PlayerId| tooltip.ender_chest_changed(ctx, *player));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::load;
    use calcite_mod_api::testing::FakeServer;

    #[test]
    fn the_synchronized_settings_are_the_server_category() {
        let mut bytes = Vec::new();
        nbt::write_any(Some(&synchronized(&Configuration::default())), &mut bytes);
        let mut expected = vec![10, 10, 0, 6];
        expected.extend_from_slice(b"server");
        assert!(bytes.starts_with(&expected), "{bytes:?}");
        assert!(bytes.windows(6).any(|window| window == b"ACTIVE"));
    }

    #[test]
    fn short_handshakes_have_no_version() {
        assert_eq!(protocol_version(&[0, 0, 0, 2, 0, 0, 0, 0]), Some((2, 0)));
        assert_eq!(protocol_version(&[0, 0, 0, 2]), None);
    }

    #[test]
    fn a_handshake_gets_the_settings_and_the_ender_chest() {
        let dir = std::env::temp_dir().join(format!("shulkerboxtooltip-{}", std::process::id()));
        let mut loaded = load(ShulkerBoxTooltip::at(dir.join(config::FILE)));
        assert!(dir.join(config::FILE).is_file(), "the settings file was written");
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        assert_eq!(loaded.channels(), vec![HANDSHAKE_START.to_owned(), ENDER_CHEST_UPDATE_REQUEST.to_owned()]);
        server.receive_payload(&mut *loaded, steve, HANDSHAKE_START, &[0, 0, 0, 2, 0, 0, 0, 0]);
        let sent: Vec<&str> = server.payloads.iter().map(|(_, channel, _)| channel.as_str()).collect();
        assert_eq!(sent, [HANDSHAKE_RESPONSE, ENDER_CHEST_UPDATE]);
        server.receive_payload(&mut *loaded, steve, HANDSHAKE_START, &[0, 0, 0, 3, 0, 0, 0, 0]);
        assert_eq!(server.unregistered, vec![(steve, HANDSHAKE_START.to_owned())]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
