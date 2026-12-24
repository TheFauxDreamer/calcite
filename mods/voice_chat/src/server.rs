//! The voice server (`Server`, `PlayerStateManager`, `ServerGroupManager`, `PingManager`): the UDP socket and its
//! two threads, the players' states and groups, and the relay of their voices.
//!
//! All of it sits behind one lock, which the game thread takes for the game's events and the processing thread for
//! each datagram. What the processing thread needs from the game it reads from [`Snapshot`]s the game thread refreshes
//! every tick, as Java reads players from another thread without a lock.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calcite_java::uuid::uuid_to_string;
use calcite_mod_api::{LogLevel, PlayerId, Remote, Text};

use crate::chm::ChmMap;
use crate::config::{ServerConfig, Translations};
use crate::protocol::{self, Group, PlayerState};
use crate::voice::{self, Packet, Secret, Sound};

pub const GAME_THREAD: &str = "Server thread";
pub const RECEIVE_THREAD: &str = "VoiceChatServerThread";
pub const PROCESS_THREAD: &str = "VoiceChatPacketProcessingThread";
/// `Voicechat.COMPATIBILITY_VERSION`.
pub const COMPATIBILITY_VERSION: i32 = 20;
/// `VoicechatSocketBase.BUFFER`: a datagram this long or longer is refused.
const BUFFER: usize = 4096;
const POLL: Duration = Duration::from_millis(10);
const READ_TIMEOUT: Duration = Duration::from_millis(100);
/// `CooldownTimer.run` without a time.
const COOLDOWN: i64 = 10_000;
/// The cooldown of the permission overlays.
const PERMISSION_COOLDOWN: i64 = 30_000;

/// `System.currentTimeMillis`.
pub fn now_millis() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// What the voice server needs to know of a player in the game, as of the end of the last tick.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub uuid: u128,
    pub name: String,
    pub level: String,
    pub position: [f64; 3],
    pub eye: [f64; 3],
    pub spectator: bool,
    /// The other player the camera follows, for a spectator.
    pub camera: Option<u128>,
    pub listen: bool,
    pub speak: bool,
}

/// `ClientConnection`.
#[derive(Debug, Clone)]
pub struct Connection {
    pub player: u128,
    pub address: SocketAddr,
    pub last_keep_alive: i64,
}

/// Who asked for a ping with `/voicechat test`, to hear how it went.
#[derive(Debug, Clone)]
pub struct Ping {
    id: u128,
    connection: Connection,
    timestamp: i64,
    attempt: i32,
    asker: PlayerId,
}

/// `Ping.timeout` and `maxAttempts` as `/voicechat test` sends them.
const PING_TIMEOUT: i64 = 500;
const PING_ATTEMPTS: i32 = 10;

/// The voice server while it runs.
pub struct VoiceServer {
    socket: Option<Arc<UdpSocket>>,
    running: Arc<AtomicBool>,
    pub connections: ChmMap<Connection>,
    unchecked: ChmMap<Connection>,
    secrets: HashMap<u128, Secret>,
    pub states: ChmMap<PlayerState>,
    pub groups: ChmMap<Group>,
    pings: ChmMap<Ping>,
    last_keep_alive: i64,
}

/// A datagram as the receiving thread took it.
struct Raw {
    data: Vec<u8>,
    address: SocketAddr,
    timestamp: i64,
}

/// The mod's state, behind [`Shared::lock`].
#[derive(Default)]
pub struct Core {
    /// `ServerVoiceEvents.clientCompatibilities`: the version each player's client asked for a secret with.
    pub compatibilities: HashMap<u128, i32>,
    pub server: Option<VoiceServer>,
    /// The players in the game, in the game's order.
    pub players: Vec<Snapshot>,
    /// `CooldownTimer`: when each kind of message last went out.
    cooldowns: HashMap<String, i64>,
    /// `PacketRateLimiter`.
    pub rate_limits: HashMap<u128, RateLimiter>,
    /// `force_voice_chat`: when each player who joined must have asked for a secret.
    pub login_deadlines: Vec<(u128, i64)>,
}

/// Everything the game thread and the voice threads share.
pub struct Shared {
    pub config: ServerConfig,
    pub translations: Translations,
    remote: OnceLock<Arc<dyn Remote>>,
    core: Mutex<Core>,
    queued: AtomicUsize,
}

impl Shared {
    pub fn new(config: ServerConfig, translations: Translations) -> Shared {
        Shared { config, translations, remote: OnceLock::new(), core: Mutex::new(Core::default()), queued: AtomicUsize::new(0) }
    }

    pub fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the server's [`Remote`], which every callback can hand over.
    pub fn attach(&self, remote: impl FnOnce() -> Arc<dyn Remote>) {
        self.remote.get_or_init(remote);
    }

    pub fn remote(&self) -> Option<&Arc<dyn Remote>> {
        self.remote.get()
    }

    /// The mod's logger, `[voicechat]` in front, from a named thread.
    pub fn log(&self, thread: &str, level: LogLevel, message: &str) {
        if let Some(remote) = self.remote() {
            remote.log(thread, level, &format!("[voicechat] {message}"));
        }
    }

    fn payload(&self, core: &Core, to: u128, channel: &str, data: &[u8]) {
        if core.compatible(to)
            && let Some(remote) = self.remote()
        {
            remote.send_payload(PlayerId(to), channel, data);
        }
    }

    fn overlay(&self, to: u128, text: &Text) {
        if let Some(remote) = self.remote() {
            remote.send_action_bar(PlayerId(to), text);
        }
    }

    fn feedback(&self, to: PlayerId, text: Text) {
        if let Some(remote) = self.remote() {
            remote.send_message(to, &text, true);
        }
    }
}

impl Core {
    /// `ServerVoiceEvents.isCompatible`.
    pub fn compatible(&self, player: u128) -> bool {
        self.compatibilities.get(&player) == Some(&COMPATIBILITY_VERSION)
    }

    pub fn player(&self, uuid: u128) -> Option<&Snapshot> {
        self.players.iter().find(|player| player.uuid == uuid)
    }

    /// `CooldownTimer.run`: whether the message may go out now, and if so the clock restarts.
    fn cooldown(&mut self, id: &str, time: i64) -> bool {
        let now = now_millis();
        if now - self.cooldowns.get(id).copied().unwrap_or(0) > time {
            self.cooldowns.insert(id.to_owned(), now);
            return true;
        }
        false
    }
}

/// `PacketRateLimiter.RateLimiter`: a leaking bucket of `rate * 5` packets over five seconds.
pub struct RateLimiter {
    threshold: i64,
    per_token: u128,
    last_leak: Instant,
    amount: i64,
}

impl RateLimiter {
    pub fn new(rate: i32) -> RateLimiter {
        let threshold = i64::from(rate) * 5;
        RateLimiter { threshold, per_token: 5_000_000_000 / threshold.max(1) as u128, last_leak: Instant::now(), amount: 0 }
    }

    /// `tryAcquire`.
    pub fn try_acquire(&mut self) -> bool {
        let elapsed = self.last_leak.elapsed().as_nanos();
        let leaked = elapsed / self.per_token;
        if leaked > 0 {
            self.amount = (self.amount - leaked.min(i64::MAX as u128) as i64).max(0);
            self.last_leak += Duration::from_nanos((leaked * self.per_token).min(u128::from(u64::MAX)) as u64);
        }
        if self.amount >= self.threshold {
            return false;
        }
        self.amount += 1;
        true
    }
}

// The voice server's lifetime.

/// `ServerVoiceEvents.serverStarting` and `new Server(...).start()`: logs, then the processing thread, then the
/// receiving thread, which binds the socket.
pub fn start(shared: &Arc<Shared>, online: bool, game_port: u16, server_ip: String) {
    stop(shared);
    if !online {
        shared.log(GAME_THREAD, LogLevel::Warn, "Running in offline mode - Voice chat encryption is not secure!");
    }
    let port = if shared.config.port < 0 {
        shared.log(GAME_THREAD, LogLevel::Info, "Using the Minecraft servers port as voice chat port");
        i32::from(game_port)
    } else {
        shared.config.port
    };
    let running = Arc::new(AtomicBool::new(true));
    shared.lock().server = Some(VoiceServer {
        socket: None,
        running: running.clone(),
        connections: ChmMap::default(),
        unchecked: ChmMap::default(),
        secrets: HashMap::new(),
        states: ChmMap::default(),
        groups: ChmMap::default(),
        pings: ChmMap::default(),
        last_keep_alive: 0,
    });
    let (sender, receiver) = channel();
    let processing = shared.clone();
    let processing_running = running.clone();
    std::thread::Builder::new()
        .name(PROCESS_THREAD.to_owned())
        .spawn(move || process(&processing, &receiver, &processing_running))
        .expect("the voice chat can start a thread");
    let receiving = shared.clone();
    std::thread::Builder::new()
        .name(RECEIVE_THREAD.to_owned())
        .spawn(move || receive(&receiving, &sender, &running, port, &server_ip))
        .expect("the voice chat can start a thread");
}

/// `ServerVoiceEvents.serverStopping`: the socket closes and the threads end.
pub fn stop(shared: &Shared) {
    if let Some(server) = shared.lock().server.take() {
        server.running.store(false, Ordering::SeqCst);
    }
}

/// `Server.getBindAddress`, on the receiving thread.
fn bind_address(shared: &Shared, server_ip: &str) -> String {
    let configured = shared.config.bind_address.trim();
    if configured == "*" {
        return String::new();
    }
    if !configured.is_empty() {
        return shared.config.bind_address.clone();
    }
    let ip = server_ip.trim();
    if ip.is_empty() {
        return server_ip.to_owned();
    }
    match resolve(server_ip) {
        Ok(address) if address.is_loopback() => String::new(),
        Ok(_) => {
            shared.log(RECEIVE_THREAD, LogLevel::Info, &format!("Using server-ip as bind address: {server_ip}"));
            server_ip.to_owned()
        }
        Err(error) => {
            shared.log(RECEIVE_THREAD, LogLevel::Warn, &format!("Invalid server-ip\n{error}"));
            String::new()
        }
    }
}

/// `InetAddress.getByName`: a literal, or the first address the name resolves to. An empty name is the loopback
/// address.
fn resolve(host: &str) -> Result<IpAddr, String> {
    if host.is_empty() {
        return Ok(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    }
    let literal = host.strip_prefix('[').and_then(|inner| inner.strip_suffix(']')).unwrap_or(host);
    if let Ok(address) = literal.parse::<IpAddr>() {
        return Ok(address);
    }
    (host, 0)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addresses| addresses.next())
        .map(|address| address.ip())
        .ok_or_else(|| format!("java.net.UnknownHostException: {host}: {}", unknown_host_reason()))
}

fn unknown_host_reason() -> &'static str {
    if cfg!(target_os = "macos") { "nodename nor servname provided, or not known" } else { "Name or service not known" }
}

/// `VoicechatSocketImpl.checkCorrectHost`: what `voice_host` says, or the server stops for a host that is no URI.
fn check_voice_host(shared: &Shared) {
    let host = &shared.config.voice_host;
    if host.is_empty() {
        return;
    }
    match calcite_java::parse_decimal_int(host) {
        Some(port) if port > 0 && port <= 65535 => shared.log(RECEIVE_THREAD, LogLevel::Info, &format!("Voice host port is {port}")),
        Some(port) => shared.log(RECEIVE_THREAD, LogLevel::Warn, &format!("Invalid voice host port: {port}")),
        None if uri_parses(host) => shared.log(RECEIVE_THREAD, LogLevel::Info, &format!("Voice host is '{host}'")),
        None => {
            shared.log(RECEIVE_THREAD, LogLevel::Warn, &format!("Failed to parse voice host\njava.net.URISyntaxException: Illegal character in authority at index 12: voicechat://{host}"));
            std::process::exit(1);
        }
    }
}

/// Whether `new URI("voicechat://" + host)` takes the host: characters a URI may hold, escapes that are whole, at
/// most one fragment.
fn uri_parses(host: &str) -> bool {
    let bytes: Vec<char> = host.chars().collect();
    let mut fragments = 0;
    let mut index = 0;
    while index < bytes.len() {
        let character = bytes[index];
        match character {
            '%' => {
                if !(bytes.get(index + 1).is_some_and(char::is_ascii_hexdigit) && bytes.get(index + 2).is_some_and(char::is_ascii_hexdigit)) {
                    return false;
                }
                index += 2;
            }
            '#' => fragments += 1,
            _ if character.is_ascii_alphanumeric() || "-_.!~*'();/?:@&=+$,[]".contains(character) => {}
            _ if !character.is_ascii() && !character.is_control() && !character.is_whitespace() => {}
            _ => return false,
        }
        index += 1;
    }
    fragments <= 1
}

/// The address to bind: the given one, or every address, IPv6 and IPv4 both where the system allows, as Java binds.
fn bind(port: u16, address: Option<IpAddr>) -> std::io::Result<UdpSocket> {
    match address {
        Some(address) => UdpSocket::bind(SocketAddr::new(address, port)),
        None => UdpSocket::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port)).or_else(|_| UdpSocket::bind(SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), port))),
    }
}

/// `Server.run`: binds the socket, then reads datagrams into the queue until the server stops.
fn receive(shared: &Arc<Shared>, queue: &Sender<Raw>, running: &AtomicBool, port: i32, server_ip: &str) {
    let mut address = bind_address(shared, server_ip);
    if let Err(error) = resolve(&address) {
        shared.log(RECEIVE_THREAD, LogLevel::Error, &format!("Failed to parse bind IP address '{address}'\n{error}"));
        shared.log(RECEIVE_THREAD, LogLevel::Info, "Binding to wildcard IP address");
        address = String::new();
    }
    check_voice_host(shared);
    let parsed = if address.is_empty() { None } else { resolve(&address).ok() };
    let port_number = u16::try_from(port).unwrap_or(0);
    let socket = match bind(port_number, parsed) {
        Ok(socket) => socket,
        Err(_) if parsed.is_some() && address != "0.0.0.0" => {
            shared.log(RECEIVE_THREAD, LogLevel::Error, &format!("Failed to bind to address '{address}', binding to wildcard IP instead"));
            match bind(port_number, None) {
                Ok(socket) => socket,
                Err(error) => return failed_to_bind(shared, port, &error),
            }
        }
        Err(error) => return failed_to_bind(shared, port, &error),
    };
    let _ = socket.set_read_timeout(Some(READ_TIMEOUT));
    let socket = Arc::new(socket);
    let local_port = socket.local_addr().map_or(-1, |local| i32::from(local.port()));
    {
        let mut core = shared.lock();
        match core.server.as_mut() {
            Some(server) if server.running.load(Ordering::SeqCst) => server.socket = Some(socket.clone()),
            _ => return,
        }
    }
    if address.is_empty() {
        shared.log(RECEIVE_THREAD, LogLevel::Info, &format!("Voice chat server started at port {local_port}"));
    } else {
        shared.log(RECEIVE_THREAD, LogLevel::Info, &format!("Voice chat server started at {address}:{local_port}"));
    }
    let mut buffer = vec![0; BUFFER];
    while running.load(Ordering::SeqCst) {
        match socket.recv_from(&mut buffer) {
            Ok((length, from)) => {
                if length >= BUFFER {
                    if shared.lock().cooldown("socket_protocol_error", COOLDOWN) {
                        shared.log(RECEIVE_THREAD, LogLevel::Warn, &format!("Failed to read packet: Packet from {} is too large", java_address(from)));
                    }
                    continue;
                }
                shared.queued.fetch_add(1, Ordering::SeqCst);
                if queue.send(Raw { data: buffer[..length].to_vec(), address: from, timestamp: now_millis() }).is_err() {
                    return;
                }
            }
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            // A datagram the other side refused, which some systems report on the next read.
            Err(_) => {}
        }
    }
}

/// A port taken: the mod stops the dedicated server.
fn failed_to_bind(shared: &Shared, port: i32, error: &std::io::Error) {
    shared.log(RECEIVE_THREAD, LogLevel::Error, &format!("Failed to run voice chat at UDP port {port}, make sure no other application is running at that port"));
    shared.log(RECEIVE_THREAD, LogLevel::Error, &format!("Voice chat server error\njava.net.BindException: {}", bind_reason(error)));
    shared.log(RECEIVE_THREAD, LogLevel::Error, "Shutting down server");
    std::process::exit(1);
}

fn bind_reason(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => "Address already in use",
        std::io::ErrorKind::AddrNotAvailable => "Cannot assign requested address",
        std::io::ErrorKind::PermissionDenied => "Permission denied",
        _ => "Cannot bind",
    }
}

/// `InetSocketAddress.toString` for an address with no host name: `/1.2.3.4:5`, IPv6 in brackets and in full.
pub fn java_address(address: SocketAddr) -> String {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => format!("/{ip}:{}", address.port()),
        IpAddr::V6(ip) => {
            let segments: Vec<String> = ip.segments().iter().map(|segment| format!("{segment:x}")).collect();
            format!("/[{}]:{}", segments.join(":"), address.port())
        }
    }
}

/// `Server.ProcessThread.run`.
fn process(shared: &Arc<Shared>, queue: &Receiver<Raw>, running: &AtomicBool) {
    while running.load(Ordering::SeqCst) {
        {
            let mut core = shared.lock();
            if !running.load(Ordering::SeqCst) {
                return;
            }
            check_ping_timeouts(shared, &mut core);
            let now = now_millis();
            let due = core.server.as_ref().is_some_and(|server| now - server.last_keep_alive > i64::from(shared.config.keep_alive));
            if due {
                send_keep_alives(shared, &mut core);
                if let Some(server) = core.server.as_mut() {
                    server.last_keep_alive = now;
                }
            }
        }
        let raw = match queue.recv_timeout(POLL) {
            Ok(raw) => raw,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        shared.queued.fetch_sub(1, Ordering::SeqCst);
        let mut core = shared.lock();
        if !running.load(Ordering::SeqCst) {
            return;
        }
        handle(shared, &mut core, &raw);
    }
}

/// One datagram: `NetworkMessage.readPacketServer`, then the processing thread's answer to it.
fn handle(shared: &Shared, core: &mut Core, raw: &Raw) {
    let Some(mut datagram) = voice::unframe(&raw.data) else {
        return;
    };
    let Some(server) = core.server.as_ref() else {
        return;
    };
    let Some(secret) = server.secrets.get(&datagram.player).copied() else {
        external_ping(shared, server, raw, datagram);
        return;
    };
    let Ok(payload) = datagram.rest.byte_array(voice::MAX_PAYLOAD) else {
        return;
    };
    let Some(plain) = secret.decrypt(&payload) else {
        return;
    };
    let Ok(Some(packet)) = Packet::read(&plain) else {
        return;
    };
    if now_millis() - raw.timestamp > packet.ttl() as i64 {
        if core.cooldown("ttl", COOLDOWN) {
            shared.log(PROCESS_THREAD, LogLevel::Warn, "Dropping voice chat packets! Your Server might be overloaded!");
            shared.log(PROCESS_THREAD, LogLevel::Warn, &format!("Packet queue has {} packets", shared.queued.load(Ordering::SeqCst)));
        }
        return;
    }
    if let Packet::Authenticate { player, secret: offered } = &packet {
        authenticate(shared, core, *player, offered, raw.address);
    }
    if matches!(packet, Packet::ConnectionCheck) {
        connection_check(shared, core, raw.address);
        return;
    }
    let Some(sender) = sender(core, raw.address) else {
        return;
    };
    match packet {
        Packet::Mic { data, sequence, whispering } => mic(shared, core, sender, data, sequence, whispering),
        Packet::Ping { id, timestamp } => pong(shared, core, id, timestamp),
        Packet::KeepAlive => {
            if let Some(connection) = core.server.as_mut().and_then(|server| server.connections.get_mut(sender)) {
                connection.last_keep_alive = now_millis();
            }
        }
        _ => {}
    }
}

/// `PingHandler.onPacket`: an outside tool's ping, answered with the same 24 bytes, unencrypted.
fn external_ping(shared: &Shared, server: &VoiceServer, raw: &Raw, mut datagram: voice::Datagram) {
    if !shared.config.allow_pings || datagram.player != voice::PING_V1 {
        return;
    }
    let Ok(payload) = datagram.rest.byte_array(voice::PING_PAYLOAD) else {
        return;
    };
    if payload.len() < voice::PING_PAYLOAD {
        return;
    }
    if let Some(socket) = &server.socket {
        let _ = socket.send_to(&payload[..voice::PING_PAYLOAD], raw.address);
    }
}

/// An `AuthenticatePacket` with the right secret: the connection waits for its check, and is acknowledged.
fn authenticate(shared: &Shared, core: &mut Core, player: u128, offered: &Secret, address: SocketAddr) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    if server.secrets.get(&player) != Some(offered) {
        return;
    }
    let connection = match server.unchecked.get(player).or_else(|| server.connections.get(player)) {
        Some(connection) => connection.clone(),
        None => {
            let connection = Connection { player, address, last_keep_alive: now_millis() };
            server.unchecked.insert(player, connection.clone());
            shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Successfully authenticated player {}", uuid_to_string(player)));
            connection
        }
    };
    send_packet(shared, server, &Packet::AuthenticateAck, &connection);
}

/// `getSender`: the connected player at this address.
fn sender(core: &Core, address: SocketAddr) -> Option<u128> {
    core.server.as_ref()?.connections.values().find(|connection| connection.address == address).map(|connection| connection.player)
}

/// A `ConnectionCheckPacket`: an authenticated connection is now connected, and the player's state says so.
fn connection_check(shared: &Shared, core: &mut Core, address: SocketAddr) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let unchecked = server.unchecked.values().find(|connection| connection.address == address).cloned();
    let Some(mut connection) = unchecked else {
        let connected = server.connections.values().find(|connection| connection.address == address).cloned();
        if let Some(connection) = connected {
            send_packet(shared, server, &Packet::ConnectionCheckAck, &connection);
        }
        return;
    };
    connection.last_keep_alive = now_millis();
    server.connections.insert(connection.player, connection.clone());
    server.unchecked.remove(connection.player);
    shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Successfully validated connection of player {}", uuid_to_string(connection.player)));
    if let Some(name) = core.player(connection.player).map(|player| player.name.clone()) {
        voice_chat_connected(shared, core, connection.player, &name);
        shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Player {name} ({}) successfully connected to voice chat", uuid_to_string(connection.player)));
    }
    if let Some(server) = core.server.as_mut() {
        send_packet(shared, server, &Packet::ConnectionCheckAck, &connection);
    }
}

/// `Server.sendPacket`: the packet under the player's secret, a new one if they have none.
fn send_packet(shared: &Shared, server: &mut VoiceServer, packet: &Packet, connection: &Connection) {
    if send_raw(server, packet, connection).is_err() {
        shared.log(PROCESS_THREAD, LogLevel::Error, &format!("Failed to send voice chat packet to {}", uuid_to_string(connection.player)));
    }
}

/// `Server.sendPacketRaw`.
fn send_raw(server: &mut VoiceServer, packet: &Packet, connection: &Connection) -> std::io::Result<()> {
    let secret = *server.secrets.entry(connection.player).or_insert_with(Secret::random);
    let Some(socket) = &server.socket else {
        return Ok(());
    };
    socket.send_to(&voice::frame(packet, &secret), connection.address).map(|_| ())
}

/// `sendKeepAlives`: connections silent for ten keep-alive periods are dropped and their players asked to connect
/// again; the rest get a keep-alive.
fn send_keep_alives(shared: &Shared, core: &mut Core) {
    let now = now_millis();
    let limit = i64::from(shared.config.keep_alive) * 10;
    let Some(server) = core.server.as_ref() else {
        return;
    };
    let timed_out: Vec<u128> = server.connections.values().filter(|connection| now - connection.last_keep_alive >= limit).map(|connection| connection.player).collect();
    for player in &timed_out {
        if let Some(server) = core.server.as_mut() {
            server.secrets.remove(player);
        }
        shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Player {} timed out", uuid_to_string(*player)));
        match core.player(*player).map(|snapshot| snapshot.name.clone()) {
            Some(name) => {
                shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Reconnecting player {name}"));
                initialize_connection(shared, core, *player, &name, PROCESS_THREAD);
            }
            None => shared.log(PROCESS_THREAD, LogLevel::Warn, &format!("Reconnecting player {} failed (Could not find player)", uuid_to_string(*player))),
        }
        voice_chat_disconnected(shared, core, *player);
        if let Some(server) = core.server.as_mut() {
            server.connections.remove(*player);
        }
    }
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let connections: Vec<Connection> = server.connections.values().cloned().collect();
    for connection in connections {
        send_packet(shared, server, &Packet::KeepAlive, &connection);
    }
}

// Players' states (`PlayerStateManager`).

/// `broadcastState`: the state to every player whose client has the mod.
fn broadcast_state(shared: &Shared, core: &Core, state: &PlayerState) {
    let data = protocol::state(state);
    for player in &core.players {
        shared.payload(core, player.uuid, protocol::STATE, &data);
    }
}

/// `onPlayerLoggedIn`: a fresh, disconnected state for everyone.
pub fn logged_in(shared: &Shared, core: &mut Core, uuid: u128, name: &str) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let state = PlayerState::disconnected(uuid, name);
    server.states.insert(uuid, state.clone());
    broadcast_state(shared, core, &state);
}

/// `ServerVoiceEvents.playerLoggedOut` and `Server.onPlayerLoggedOut`.
pub fn logged_out(shared: &Shared, core: &mut Core, uuid: u128, name: &str) {
    core.compatibilities.remove(&uuid);
    core.rate_limits.remove(&uuid);
    core.login_deadlines.retain(|(player, _)| *player != uuid);
    let Some(server) = core.server.as_mut() else {
        return;
    };
    server.connections.remove(uuid);
    server.unchecked.remove(uuid);
    server.secrets.remove(&uuid);
    server.states.remove(uuid);
    let data = protocol::uuid(uuid);
    for player in &core.players {
        shared.payload(core, player.uuid, protocol::REMOVE_STATE, &data);
    }
    cleanup_groups(shared, core);
    shared.log(GAME_THREAD, LogLevel::Info, &format!("Disconnecting client {name}"));
}

/// `onPlayerVoicechatConnect`.
fn voice_chat_connected(shared: &Shared, core: &mut Core, uuid: u128, name: &str) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let mut state = server.states.get(uuid).cloned().unwrap_or_else(|| PlayerState::disconnected(uuid, name));
    state.disconnected = false;
    server.states.insert(uuid, state.clone());
    broadcast_state(shared, core, &state);
}

/// `onPlayerVoicechatDisconnect`.
fn voice_chat_disconnected(shared: &Shared, core: &mut Core, uuid: u128) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let Some(state) = server.states.get_mut(uuid) else {
        return;
    };
    state.disconnected = true;
    let state = state.clone();
    broadcast_state(shared, core, &state);
}

/// The `update_state` listener: the player turned their voice chat on or off.
pub fn update_state(shared: &Shared, core: &mut Core, uuid: u128, name: &str, disabled: bool) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let mut state = server.states.get(uuid).cloned().unwrap_or_else(|| PlayerState::disconnected(uuid, name));
    state.disabled = disabled;
    server.states.insert(uuid, state.clone());
    broadcast_state(shared, core, &state);
}

/// `setGroup`.
fn set_group(shared: &Shared, core: &mut Core, uuid: u128, name: &str, group: Option<u128>) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let mut state = server.states.get(uuid).cloned().unwrap_or_else(|| PlayerState::disconnected(uuid, name));
    state.group = group;
    server.states.insert(uuid, state.clone());
    broadcast_state(shared, core, &state);
}

/// `initializePlayerConnection`: everything the client needs, then a secret if the player has none yet.
pub fn initialize_connection(shared: &Shared, core: &mut Core, uuid: u128, name: &str, thread: &str) {
    let Some(server) = core.server.as_ref() else {
        return;
    };
    let states: Vec<PlayerState> = server.states.values().filter(|state| core.player(state.uuid).is_some()).cloned().collect();
    shared.payload(core, uuid, protocol::STATES, &protocol::states(&states));
    let groups: Vec<Vec<u8>> = server.groups.values().map(protocol::add_group).collect();
    for group in groups {
        shared.payload(core, uuid, protocol::ADD_GROUP, &group);
    }
    let Some(server) = core.server.as_mut() else {
        return;
    };
    if server.secrets.contains_key(&uuid) {
        shared.log(thread, LogLevel::Warn, "Player already requested secret - ignoring");
        return;
    }
    let secret = Secret::random();
    server.secrets.insert(uuid, secret);
    let port = server.socket.as_ref().and_then(|socket| socket.local_addr().ok()).map_or(-1, |local| i32::from(local.port()));
    let data = protocol::secret(&secret.0, port, uuid, &shared.config, &shared.config.voice_host);
    shared.payload(core, uuid, protocol::SECRET, &data);
    shared.log(thread, LogLevel::Info, &format!("Sent secret to {name}"));
}

// Groups (`ServerGroupManager`).

/// `addGroup`: the group for everyone, and its creator in it.
pub fn add_group(shared: &Shared, core: &mut Core, group: Group, creator: Option<(u128, &str)>) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let id = group.id;
    let data = protocol::add_group(&group);
    server.groups.insert(id, group);
    for player in &core.players {
        shared.payload(core, player.uuid, protocol::ADD_GROUP, &data);
    }
    if let Some((uuid, name)) = creator {
        set_group(shared, core, uuid, name, Some(id));
        shared.payload(core, uuid, protocol::JOINED_GROUP, &protocol::joined_group(Some(id), false));
    }
}

/// `joinGroup`: in, unless the password is wrong.
pub fn join_group(shared: &Shared, core: &mut Core, group: u128, uuid: u128, name: &str, password: Option<&str>) {
    let Some(known) = core.server.as_ref().and_then(|server| server.groups.get(group)) else {
        return;
    };
    if known.password.is_some() && known.password.as_deref() != password {
        shared.payload(core, uuid, protocol::JOINED_GROUP, &protocol::joined_group(None, true));
        return;
    }
    set_group(shared, core, uuid, name, Some(group));
    shared.payload(core, uuid, protocol::JOINED_GROUP, &protocol::joined_group(Some(group), false));
}

/// `leaveGroup`.
pub fn leave_group(shared: &Shared, core: &mut Core, uuid: u128, name: &str) {
    set_group(shared, core, uuid, name, None);
    shared.payload(core, uuid, protocol::JOINED_GROUP, &protocol::joined_group(None, false));
    cleanup_groups(shared, core);
}

/// `cleanupGroups`: groups nobody is in go, unless they are persistent.
fn cleanup_groups(shared: &Shared, core: &mut Core) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    let used: Vec<u128> = server.states.values().filter_map(|state| state.group).collect();
    let unused: Vec<u128> = server.groups.iter().filter(|(id, group)| !group.persistent && !used.contains(id)).map(|(id, _)| id).collect();
    for id in unused {
        if let Some(server) = core.server.as_mut() {
            server.groups.remove(id);
        }
        let data = protocol::uuid(id);
        for player in &core.players {
            shared.payload(core, player.uuid, protocol::REMOVE_GROUP, &data);
        }
    }
}

// The relay.

/// `onMicPacket`.
fn mic(shared: &Shared, core: &mut Core, sender: u128, data: Vec<u8>, sequence: i64, whispering: bool) {
    let Some(player) = core.player(sender).cloned() else {
        return;
    };
    if !player.speak {
        if core.cooldown(&format!("no-speak-{}", uuid_to_string(sender)), PERMISSION_COOLDOWN) {
            shared.overlay(sender, &Text::translatable("message.voicechat.no_speak_permission", Vec::new()));
        }
        return;
    }
    let Some(state) = core.server.as_ref().and_then(|server| server.states.get(sender)).cloned() else {
        return;
    };
    match state.group {
        None => proximity(shared, core, &state, &player, data, sequence, whispering),
        Some(group) => {
            let open = core.server.as_ref().and_then(|server| server.groups.get(group)).is_none_or(|group| group.kind == protocol::GroupType::Open);
            group_sound(shared, core, &state, data.clone(), sequence);
            if open {
                proximity(shared, core, &state, &player, data, sequence, whispering);
            }
        }
    }
}

/// `processGroupPacket`: to the sender's group.
fn group_sound(shared: &Shared, core: &mut Core, sender: &PlayerState, data: Vec<u8>, sequence: i64) {
    let Some(group) = sender.group else {
        return;
    };
    let packet = Packet::GroupSound { sound: Sound { channel: sender.uuid, sender: sender.uuid, data, sequence, category: None } };
    let receivers: Vec<PlayerState> = core
        .server
        .as_ref()
        .map(|server| server.states.values().filter(|state| state.group == Some(group) && state.uuid != sender.uuid).cloned().collect())
        .unwrap_or_default();
    for receiver in receivers {
        if core.player(receiver.uuid).is_some() {
            send_sound(shared, core, &receiver, &packet);
        }
    }
}

/// `processProximityPacket`: to those near the sender, or for a spectator, to the player they watch.
fn proximity(shared: &Shared, core: &mut Core, sender: &PlayerState, player: &Snapshot, data: Vec<u8>, sequence: i64, whispering: bool) {
    let distance = if whispering { shared.config.whisper_distance as f32 } else { shared.config.max_voice_distance as f32 };
    let sound = Sound { channel: player.uuid, sender: player.uuid, data, sequence, category: None };
    let mut packet = None;
    if player.spectator {
        if shared.config.spectator_player_possession
            && let Some(watched) = player.camera
        {
            let Some(receiver) = core.server.as_ref().and_then(|server| server.states.get(watched)).cloned() else {
                return;
            };
            let packet = Packet::GroupSound { sound: Sound { channel: sender.uuid, sender: sender.uuid, ..sound } };
            send_sound(shared, core, &receiver, &packet);
            return;
        }
        if shared.config.spectator_interaction {
            packet = Some(Packet::LocationSound { sound: sound.clone(), location: player.eye, distance });
        }
    }
    let packet = packet.unwrap_or(Packet::PlayerSound { sound, whispering, distance });
    let range = broadcast_range(&shared.config, distance);
    let receivers: Vec<u128> = core
        .players
        .iter()
        .filter(|other| other.level == player.level && other.uuid != player.uuid && distance_squared(other.position, player.position) <= range * range)
        .map(|other| other.uuid)
        .collect();
    for receiver in receivers {
        let Some(server) = core.server.as_ref() else {
            return;
        };
        let Some(state) = server.states.get(receiver).cloned() else {
            continue;
        };
        if state.group.is_some() && state.group == sender.group {
            continue;
        }
        let isolated = state.group.and_then(|group| server.groups.get(group)).is_some_and(|group| group.kind == protocol::GroupType::Isolated);
        if !isolated {
            send_sound(shared, core, &state, &packet);
        }
    }
}

/// `getBroadcastRange`.
fn broadcast_range(config: &ServerConfig, distance: f32) -> f64 {
    let range = if config.broadcast_range < 0.0 { config.max_voice_distance + 1.0 } else { config.broadcast_range };
    range.max(f64::from(distance))
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}

/// `sendSoundPacket`: to a connected, listening receiver who has voice chat on.
fn send_sound(shared: &Shared, core: &mut Core, receiver: &PlayerState, packet: &Packet) {
    let Some(connection) = core.server.as_ref().and_then(|server| server.connections.get(receiver.uuid)).cloned() else {
        return;
    };
    if receiver.disabled || receiver.disconnected {
        return;
    }
    if !core.player(receiver.uuid).is_some_and(|player| player.listen) {
        if core.cooldown(&format!("no-listen-{}", uuid_to_string(receiver.uuid)), PERMISSION_COOLDOWN) {
            shared.overlay(receiver.uuid, &Text::translatable("message.voicechat.no_listen_permission", Vec::new()));
        }
        return;
    }
    if let Some(server) = core.server.as_mut() {
        send_packet(shared, server, packet, &connection);
    }
}

// Pings (`PingManager`) for `/voicechat test`.

/// `sendPing`.
pub fn send_ping(shared: &Shared, core: &mut Core, target: u128, asker: PlayerId) -> std::io::Result<()> {
    let Some(server) = core.server.as_mut() else {
        return Ok(());
    };
    let Some(connection) = server.connections.get(target).cloned() else {
        return Ok(());
    };
    let id = calcite_java::uuid::random_uuid().unwrap_or_default();
    server.pings.insert(id, Ping { id, connection, timestamp: 0, attempt: 0, asker });
    send_ping_attempt(shared, server, id, GAME_THREAD)
}

/// `Ping.send`.
fn send_ping_attempt(shared: &Shared, server: &mut VoiceServer, id: u128, thread: &str) -> std::io::Result<()> {
    let Some(ping) = server.pings.get_mut(id) else {
        return Ok(());
    };
    ping.timestamp = now_millis();
    ping.attempt += 1;
    let (packet, connection, attempt) = (Packet::Ping { id, timestamp: ping.timestamp }, ping.connection.clone(), ping.attempt);
    send_raw(server, &packet, &connection)?;
    shared.log(thread, LogLevel::Info, &format!("Sent ping {} attempt {attempt}", uuid_to_string(id)));
    Ok(())
}

/// `onPongPacket`.
fn pong(shared: &Shared, core: &mut Core, id: u128, timestamp: i64) {
    shared.log(PROCESS_THREAD, LogLevel::Info, &format!("Received pong {}", uuid_to_string(id)));
    let Some(ping) = core.server.as_mut().and_then(|server| server.pings.remove(id)) else {
        return;
    };
    let millis = now_millis() - timestamp;
    let text = if ping.attempt <= 1 {
        Text::translatable("message.voicechat.ping_received", vec![Text::long(millis)])
    } else {
        Text::translatable("message.voicechat.ping_received_attempt", vec![Text::long(millis), Text::int(ping.attempt)])
    };
    shared.feedback(ping.asker, text);
}

/// `checkTimeouts`: a ping not answered in time is sent again, until the last attempt times out.
fn check_ping_timeouts(shared: &Shared, core: &mut Core) {
    let Some(server) = core.server.as_mut() else {
        return;
    };
    if server.pings.is_empty() {
        return;
    }
    let now = now_millis();
    let timed_out: Vec<Ping> = server.pings.values().filter(|ping| now - ping.timestamp >= PING_TIMEOUT).cloned().collect();
    for ping in timed_out {
        if ping.attempt >= PING_ATTEMPTS {
            server.pings.remove(ping.id);
            shared.feedback(ping.asker, Text::translatable("message.voicechat.ping_timed_out", vec![Text::int(ping.attempt)]));
            continue;
        }
        shared.feedback(ping.asker, Text::translatable("message.voicechat.ping_retry", Vec::new()));
        if send_ping_attempt(shared, server, ping.id, PROCESS_THREAD).is_err() {
            shared.feedback(ping.asker, Text::translatable("message.voicechat.ping_timed_out", vec![Text::int(ping.attempt)]));
            shared.log(PROCESS_THREAD, LogLevel::Warn, &format!("Failed to send ping {} after attempt {}", uuid_to_string(ping.id), ping.attempt));
        }
    }
}

