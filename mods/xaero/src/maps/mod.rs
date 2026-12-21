//! What Xaero's Minimap and World Map each do on the server, on their own channels (`xaerominimap:main`,
//! `xaeroworldmap:main`): a handshake and the server's rules each time a player enters a level, the world's map id from
//! `xaeromap.txt`, and players tracked on each other's maps. The two mods carry the same code, with small differences
//! the [`Map`] says.

pub mod minimap_options;
pub mod world_map_options;

use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use calcite_mod_api::nbt::{Compound, Tag};
use calcite_mod_api::{LevelId, LogLevel, PlayerId, PlayerInfo, Server, Text};

use crate::Journal;
use crate::config::large::{InfoDisplays, RadarCategory};
use crate::config::{Large, Value, shared_default};
use crate::packets::with_nbt;

/// The map mods' packet indices (`MinimapPacketRegister`, `WorldMapMessageRegister`).
const LEVEL_PROPERTIES: u8 = 0;
const HANDSHAKE: u8 = 1;
const TRACKED_PLAYER: u8 = 2;
const TRACKER_RESET: u8 = 3;
const RULES: u8 = 4;
/// `HandshakePacket.NETWORK_COMPATIBILITY`.
const NETWORK_VERSION: i32 = 3;
/// `LevelMapPropertiesIO.FILE_NAME`, in the world's folder.
pub const PROPERTIES_FILE: &str = "xaeromap.txt";
/// How often a player's tracked positions are synced, in milliseconds of wall time.
const TRACKER_INTERVAL: u64 = 250;

/// The radar categories' default, `EntityRadarCategoryConstants.NULL_DATA`: one object, kept out of profile files.
pub fn radar_default() -> Value {
    static DEFAULT: OnceLock<Value> = OnceLock::new();
    shared_default(&DEFAULT, || Large::Radar(RadarCategory::null_data()))
}

/// The info displays' default, `InfoDisplayManagerConfigData.EMPTY`.
pub fn info_default() -> Value {
    static DEFAULT: OnceLock<Value> = OnceLock::new();
    shared_default(&DEFAULT, || Large::InfoDisplays(InfoDisplays::default()))
}

/// Which of the two mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Map {
    Minimap,
    WorldMap,
}

impl Map {
    pub fn channel(self) -> &'static str {
        match self {
            Map::Minimap => "xaerominimap:main",
            Map::WorldMap => "xaeroworldmap:main",
        }
    }

    fn properties_error(self) -> &'static str {
        match self {
            Map::Minimap => "gui.xaero_error_loading_properties",
            Map::WorldMap => "gui.xaero_wm_error_loading_properties",
        }
    }
}

/// `SyncedTrackedPlayer`: where a player was last synced.
#[derive(Debug, Clone, PartialEq)]
struct Synced {
    position: [f64; 3],
    level: Option<String>,
}

/// A player's side of a map mod (`ServerPlayerData`).
#[derive(Debug, Default)]
pub struct MapPlayer {
    last_synced: Option<Synced>,
    /// The players whose positions this player's client has, in the order a Java `HashSet<UUID>` holds them.
    synced: Option<Vec<PlayerId>>,
    last_sync: u64,
    client_version: i32,
}

impl MapPlayer {
    pub fn has_mod(&self) -> bool {
        self.client_version != 0
    }
}

/// `LevelMapProperties`: the world's map id, which tells the client which of its saved maps this world is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Properties {
    id: i32,
    usable: bool,
}

/// One map mod's server state (`MinecraftServerData` and its players).
#[derive(Debug)]
pub struct MapSide {
    pub map: Map,
    pub players: HashMap<PlayerId, MapPlayer>,
    properties: HashMap<PathBuf, Properties>,
}

/// `new Random().nextInt()`: any int.
fn random_int() -> i32 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64));
    hasher.finish() as i32
}

fn int_packet(index: u8, value: i32) -> Vec<u8> {
    let mut data = vec![index];
    data.extend_from_slice(&value.to_be_bytes());
    data
}

/// `UUIDUtil.uuidToIntArray`.
fn uuid_ints(id: PlayerId) -> Vec<i32> {
    (0..4).map(|part| (id.0 >> (96 - 32 * part)) as u32 as i32).collect()
}

impl MapSide {
    pub fn new(map: Map) -> MapSide {
        MapSide { map, players: HashMap::new(), properties: HashMap::new() }
    }

    fn send(&self, server: &mut dyn Server, player: PlayerId, data: &[u8]) {
        server.send_payload(player, self.map.channel(), data);
    }

    /// The end of `placeNewPlayer`: the client forgets the players it tracked.
    pub fn logged_in(&self, server: &mut dyn Server, player: PlayerId) {
        self.send(server, player, &[TRACKER_RESET]);
    }

    /// The start of `sendLevelInfo` (`onPlayerWorldJoin`): the handshake, the server's rules from the default enforced
    /// profile, and the world's map id. A broken `xaeromap.txt` disconnects the player, as it does on Fabric.
    pub fn send_level_info(&mut self, server: &mut dyn Server, journal: &mut Journal, player: PlayerId, rules: Rules) {
        self.send(server, player, &int_packet(HANDSHAKE, NETWORK_VERSION));
        let mut compound = Compound::new();
        compound.insert("cm".to_owned(), Tag::Byte(i8::from(rules.overworld_caves)));
        compound.insert("ncm".to_owned(), Tag::Byte(i8::from(rules.nether_caves)));
        if let Some(radar) = rules.radar {
            compound.insert("r".to_owned(), Tag::Byte(i8::from(radar)));
        }
        self.send(server, player, &with_nbt(RULES, compound));
        let path = server.world_dir().join(PROPERTIES_FILE);
        match self.level_properties(&path, journal) {
            Ok(properties) => {
                if properties.usable || self.map == Map::Minimap {
                    self.send(server, player, &int_packet(LEVEL_PROPERTIES, properties.id));
                }
            }
            Err(error) => {
                journal.push((LogLevel::Error, format!("suppressed exception {error}")));
                server.kick(player, &Text::translatable(self.map.properties_error(), Vec::new()));
            }
        }
    }

    /// `MinecraftServerData.getLevelProperties`: read once per world, written with a new id when missing.
    fn level_properties(&mut self, path: &Path, journal: &mut Journal) -> Result<Properties, String> {
        if let Some(known) = self.properties.get(path) {
            return Ok(*known);
        }
        let mut properties = Properties { id: random_int(), usable: true };
        match fs::read(path) {
            Ok(bytes) => {
                for line in String::from_utf8_lossy(&bytes).lines() {
                    let args = crate::java::split(line, ':');
                    if args[0] == "id" {
                        let value = args.get(1).ok_or_else(|| "java.lang.ArrayIndexOutOfBoundsException: Index 1 out of bounds for length 1".to_owned())?;
                        if let Ok(id) = crate::java::parse_int(value) {
                            properties.id = id;
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = fs::write(path, format!("id:{}", properties.id)) {
                    properties.usable = false;
                    journal.push((
                        LogLevel::Warn,
                        format!("Failed to initialize map properties for a world due to an IO exception. This shouldn't be a problem if it's not a \"real\" world. Message: {error}"),
                    ));
                }
            }
            Err(error) => return Err(error.to_string()),
        }
        self.properties.insert(path.to_owned(), properties);
        Ok(properties)
    }

    /// A client's packet on the mod's channel: only its handshake reply means anything to the server.
    pub fn receive(&mut self, player: PlayerId, data: &[u8]) {
        if let [HANDSHAKE, a, b, c, d, ..] = data {
            self.players.entry(player).or_default().client_version = i32::from_be_bytes([*a, *b, *c, *d]);
        }
    }

    pub fn left(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }

    pub fn has_mod(&self, player: PlayerId) -> bool {
        self.players.get(&player).is_some_and(MapPlayer::has_mod)
    }

    fn tracked_packet(&self, receiver: PlayerId, tracked: PlayerId, synced: Option<&Synced>) -> Vec<u8> {
        let version = self.players.get(&receiver).map_or(0, |player| player.client_version);
        let mut compound = Compound::new();
        compound.insert("r".to_owned(), Tag::Byte(i8::from(synced.is_none())));
        let id = if version < NETWORK_VERSION {
            Tag::LongArray(vec![(tracked.0 >> 64) as i64, tracked.0 as i64])
        } else {
            Tag::IntArray(uuid_ints(tracked))
        };
        compound.insert("i".to_owned(), id);
        if let Some(synced) = synced {
            let [x, y, z] = synced.position;
            compound.insert("x".to_owned(), Tag::Double(x));
            compound.insert("y".to_owned(), Tag::Double(y));
            compound.insert("z".to_owned(), Tag::Double(z));
            compound.insert("d".to_owned(), Tag::String(synced.level.clone().unwrap_or_default()));
        }
        with_nbt(TRACKED_PLAYER, compound)
    }

    /// `SyncedPlayerTracker.onTick`, at the start of a player's tick, at most every 250 ms of wall time: the player's
    /// position goes to every client tracking them, and their client hears of the players it may track, which with no
    /// party mod on the server means everyone when `everyone_tracks_everyone` is on, else no one.
    ///
    /// The original compares the level of a player with an `Identifier` against a `ResourceKey`, which never match, so
    /// positions are sent every time whether the player moved or not.
    ///
    /// The world map steps aside for a player whose client has the minimap, which tracks players itself.
    pub fn track(&mut self, server: &mut dyn Server, player: &PlayerInfo, now: u64, everyone: bool, minimap_has_player: bool) {
        {
            let state = self.players.entry(player.id).or_default();
            if now.saturating_sub(state.last_sync) < TRACKER_INTERVAL {
                return;
            }
            state.last_sync = now;
        }
        let mut to_player = self.has_mod(player.id);
        if self.map == Map::WorldMap && minimap_has_player {
            let state = self.players.get_mut(&player.id).expect("added above");
            let old = state.synced.replace(Vec::new()).unwrap_or_default();
            for id in java_uuid_set(old) {
                let packet = self.tracked_packet(player.id, id, None);
                self.send(server, player.id, &packet);
            }
            to_player = false;
        }
        let own = Synced { position: player.position, level: Some(player.level.0.clone()) };
        let mut synced = {
            let state = self.players.get_mut(&player.id).expect("added above");
            state.last_synced = Some(own.clone());
            state.synced.get_or_insert_with(Vec::new).clone()
        };
        let mut leftover = java_uuid_set(synced.clone());
        for other in server.players() {
            if other.id == player.id {
                continue;
            }
            leftover.retain(|id| *id != other.id);
            let tracking_us = self.players.get(&other.id).and_then(|state| state.synced.as_ref()).is_some_and(|theirs| theirs.contains(&player.id));
            if tracking_us {
                let packet = self.tracked_packet(other.id, player.id, Some(&own));
                self.send(server, other.id, &packet);
            }
            if !to_player {
                continue;
            }
            let already = synced.contains(&other.id);
            if !everyone {
                if already {
                    synced.retain(|id| *id != other.id);
                    let packet = self.tracked_packet(player.id, other.id, None);
                    self.send(server, player.id, &packet);
                }
            } else if !already && let Some(theirs) = self.players.get(&other.id).and_then(|state| state.last_synced.clone()) {
                synced.push(other.id);
                let packet = self.tracked_packet(player.id, other.id, Some(&theirs));
                self.send(server, player.id, &packet);
            }
        }
        for gone in leftover {
            synced.retain(|id| *id != gone);
            let packet = self.tracked_packet(player.id, gone, None);
            self.send(server, player.id, &packet);
        }
        self.players.get_mut(&player.id).expect("added above").synced = Some(synced);
    }
}

/// UUIDs in the order a Java `HashSet<UUID>` copied from them iterates.
fn java_uuid_set(ids: Vec<PlayerId>) -> Vec<PlayerId> {
    let hashes: Vec<i32> = ids.iter().map(|id| calcite_java::uuid_hash(id.0)).collect();
    let capacity = calcite_java::collection_set_capacity(ids.len());
    calcite_java::hash_map_order_in(&hashes, capacity).into_iter().map(|index| ids[index]).collect()
}

/// What a map mod tells a client it may do (`ClientboundRulesPacket`). The world map leaves the radar out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub overworld_caves: bool,
    pub nether_caves: bool,
    pub radar: Option<bool>,
}

impl Rules {
    /// The rules from the default enforced profile's values: cave mode unless switched off, in the listed dimensions
    /// or all of them when none are listed.
    pub fn from_profile(cave_mode: Option<&Value>, dimensions: Option<&Value>, radar: Option<Option<&Value>>) -> Rules {
        let not_false = |value: Option<&Value>| value.and_then(Value::as_bool) != Some(false);
        let caves = not_false(cave_mode);
        let allowed = |level: &str| match dimensions {
            Some(Value::IdSet(ids)) if !ids.is_empty() => ids.iter().any(|id| id == level),
            _ => true,
        };
        Rules {
            overworld_caves: caves && allowed(LevelId::OVERWORLD),
            nether_caves: caves && allowed(LevelId::NETHER),
            radar: radar.map(not_false),
        }
    }
}

/// `LegacyCommonConfigInit`: an old `<name>` settings file in `config` (or, on a dedicated server, the server folder)
/// is read into the new configs once, then moved aside.
pub fn legacy_file(root: &Path, name: &str) -> Option<PathBuf> {
    let configured = root.join(calcite_mod_api::config::FOLDER).join(name);
    if configured.exists() {
        return Some(configured);
    }
    let old = root.join(name);
    old.exists().then_some(old)
}

/// What an old settings file said (`LegacyCommonConfigIO.readLine`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Legacy {
    pub overworld_caves: bool,
    pub nether_caves: bool,
    /// `allowRadarOnServer`, which only the minimap reads.
    pub radar_off: bool,
    pub register_effects: Option<bool>,
    pub everyone_tracks_everyone: bool,
}

impl Legacy {
    pub fn read(text: &str, minimap: bool) -> Legacy {
        let mut legacy = Legacy::default();
        for line in text.lines() {
            let args = crate::java::split(line, ':');
            let value = || args.get(1).is_some_and(|value| *value == "true");
            match args[0] {
                "allowCaveModeOnServer" => legacy.overworld_caves = value(),
                "allowNetherCaveModeOnServer" => legacy.nether_caves = value(),
                "allowRadarOnServer" if minimap => legacy.radar_off = !value(),
                "registerStatusEffects" => legacy.register_effects = Some(value()),
                "everyoneTracksEveryone" if value() => legacy.everyone_tracks_everyone = true,
                _ => {}
            }
        }
        legacy
    }

    /// The cave mode the old file allows: off, or limited to some dimensions, or unchanged when both were allowed.
    pub fn cave_mode(&self) -> Option<Result<(), Vec<String>>> {
        match (self.overworld_caves, self.nether_caves) {
            (true, true) => None,
            (false, false) => Some(Ok(())),
            (true, false) => Some(Err(vec![LevelId::OVERWORLD.to_owned(), LevelId::END.to_owned()])),
            (false, true) => Some(Err(vec![LevelId::NETHER.to_owned()])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::testing::FakeServer;

    #[test]
    fn rules_follow_the_profile() {
        let none = Rules::from_profile(None, None, Some(None));
        assert_eq!(none, Rules { overworld_caves: true, nether_caves: true, radar: Some(true) });
        let nether = Value::IdSet(vec![LevelId::NETHER.to_owned()]);
        let limited = Rules::from_profile(Some(&Value::Bool(true)), Some(&nether), None);
        assert_eq!(limited, Rules { overworld_caves: false, nether_caves: true, radar: None });
        let off = Rules::from_profile(Some(&Value::Bool(false)), None, Some(Some(&Value::Bool(false))));
        assert_eq!(off, Rules { overworld_caves: false, nether_caves: false, radar: Some(false) });
    }

    #[test]
    fn the_rules_packet_matches_fabric() {
        let mut server = FakeServer::default();
        let player = server.add_player("Mapper");
        let dir = std::env::temp_dir().join(format!("xaero-rules-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PROPERTIES_FILE), "id:20261221").unwrap();
        server.world_dir = dir.clone();
        let mut side = MapSide::new(Map::Minimap);
        side.send_level_info(&mut server, &mut Journal::new(), player, Rules::from_profile(None, None, Some(None)));
        let hex: Vec<String> = server.payloads.iter().map(|(_, _, data)| data.iter().map(|byte| format!("{byte:02x}")).collect()).collect();
        assert_eq!(hex, vec!["0100000003", "040a01000172010100036e636d01010002636d0100", "0001352965"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn everyone_tracks_everyone() {
        let mut server = FakeServer::default();
        let a = server.add_player("A");
        let b = server.add_player("B");
        let mut side = MapSide::new(Map::Minimap);
        side.receive(a, &[HANDSHAKE, 0, 0, 0, 3]);
        let info = |server: &FakeServer, id| server.players.iter().find(|player| player.id == id).cloned().unwrap();
        let player = info(&server, b);
        side.track(&mut server, &player, 1000, true, false);
        let player = info(&server, a);
        side.track(&mut server, &player, 1000, true, false);
        assert_eq!(server.payloads.len(), 1, "A starts tracking B");
        let player = info(&server, a);
        side.track(&mut server, &player, 1100, true, false);
        assert_eq!(server.payloads.len(), 1, "a quarter second has not passed");
        let player = info(&server, b);
        side.track(&mut server, &player, 1300, true, false);
        assert_eq!(server.payloads.len(), 2, "B's position goes to A");
        server.players.retain(|player| player.id != b);
        let player = info(&server, a);
        side.track(&mut server, &player, 1300, true, false);
        assert_eq!(server.payloads.last().map(|(to, _, data)| (*to, data[0], data.len() > 20)), Some((a, TRACKED_PLAYER, true)));
    }
}
