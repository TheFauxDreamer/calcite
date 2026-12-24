//! `config/DistantHorizons.toml`: the values the server side reads. DH writes the whole file (client sections
//! included) at startup; reading and rewriting it as DH does is milestone 5.

use std::path::Path;

use crate::dto::Compression;
use crate::protocol::{GeneratorPlan, SessionConfig};
use crate::source::WorldCompression;


/// The server's settings, as `Config.Server` and the common sections the server reads hold them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub send_level_keys: bool,
    pub server_id: i32,
    pub server_key: String,
    pub level_key_prefix: String,
    pub generation_request_rate_limit: i32,
    pub max_generation_request_distance: i32,
    pub saved_lods_only: bool,
    pub real_time_updates: bool,
    pub real_time_update_distance: i32,
    pub synchronize_on_load: bool,
    pub sync_on_load_rate_limit: i32,
    pub max_sync_on_load_distance: i32,
    pub player_bandwidth_limit: i32,
    pub global_bandwidth_limit: i32,
    pub adaptive_transfer_speed: bool,
    pub generator_plan: GeneratorPlan,
    /// `generatorPlan`'s API value, which `get` returns over the file's while set: `DISABLED` while Chunky runs.
    pub api_plan: Option<GeneratorPlan>,
    pub generation_center_chunk_x: i32,
    pub generation_center_chunk_z: i32,
    pub generation_max_chunk_radius: i32,
    pub disable_unchanged_chunk_check: bool,
    pub data_compression: Compression,
    pub world_compression: WorldCompression,
    /// `common.multiThreading.numberOfThreads`: half the processors unless set.
    pub threads: usize,
    /// `generationProgressDisplayIntervalInSeconds`.
    pub generation_log_interval: i64,
}

/// `ThreadPresetConfigEventHandler.getDefaultThreadCount`: half the processors, at least one.
fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |count| (count.get() as f64 * 0.5).ceil() as usize).max(1)
}

impl Default for Config {
    fn default() -> Config {
        Config {
            send_level_keys: true,
            server_id: 0,
            server_key: String::new(),
            level_key_prefix: String::new(),
            generation_request_rate_limit: 20,
            max_generation_request_distance: 4096,
            saved_lods_only: false,
            real_time_updates: true,
            real_time_update_distance: 256,
            synchronize_on_load: true,
            sync_on_load_rate_limit: 50,
            max_sync_on_load_distance: 4096,
            player_bandwidth_limit: 500,
            global_bandwidth_limit: 0,
            adaptive_transfer_speed: false,
            generator_plan: GeneratorPlan::SurfaceThenChunks,
            api_plan: None,
            generation_center_chunk_x: 0,
            generation_center_chunk_z: 0,
            generation_max_chunk_radius: 0,
            disable_unchanged_chunk_check: false,
            data_compression: Compression::ZstdBlock,
            world_compression: WorldCompression::VisuallyEqual,
            threads: default_threads(),
            generation_log_interval: 2,
        }
    }
}

impl Config {
    /// Reads the file as DH does and writes it back whole (`ConfigFileHandler`), with what DH logged doing so.
    pub fn load(config_dir: &Path) -> (Config, Vec<(calcite_mod_api::LogLevel, String)>) {
        let loaded = crate::config_file::load_and_write(config_dir);
        (Config::from_values(&loaded.values), loaded.logs)
    }

    /// The values DH settled on; nothing is clamped, as `ConfigEntry.get` returns what was loaded.
    pub fn from_values(table: &toml::Table) -> Config {
        let defaults = Config::default();
        let section = |path: &[&str]| -> Option<&toml::Table> {
            let mut current = table;
            for part in path {
                current = current.get(*part)?.as_table()?;
            }
            Some(current)
        };
        let server = section(&["server"]);
        let generator = section(&["common", "worldGenerator"]);
        let building = section(&["common", "lodBuilding"]);
        let threading = section(&["common", "multiThreading"]);
        let boolean = |table: Option<&toml::Table>, key: &str, default: bool| table.and_then(|table| table.get(key)).and_then(toml::Value::as_bool).unwrap_or(default);
        let integer = |table: Option<&toml::Table>, key: &str, default: i32| {
            table.and_then(|table| table.get(key)).and_then(toml::Value::as_integer).and_then(|value| i32::try_from(value).ok()).unwrap_or(default)
        };
        let text = |table: Option<&toml::Table>, key: &str| table.and_then(|table| table.get(key)).and_then(toml::Value::as_str).unwrap_or_default().to_owned();
        Config {
            send_level_keys: boolean(server, "sendLevelKeys", defaults.send_level_keys),
            server_id: integer(server, "serverId", defaults.server_id),
            server_key: text(server, "serverKey"),
            level_key_prefix: text(server, "levelKeyPrefix"),
            generation_request_rate_limit: integer(server, "generationRequestRateLimit", 20),
            max_generation_request_distance: integer(server, "maxGenerationRequestDistance", 4096),
            saved_lods_only: boolean(server, "savedLodsOnly", false),
            real_time_updates: boolean(server, "enableRealTimeUpdates", true),
            real_time_update_distance: integer(server, "realTimeUpdateDistanceRadiusInChunks", 256),
            synchronize_on_load: boolean(server, "synchronizeOnLoad", true),
            sync_on_load_rate_limit: integer(server, "syncOnLoadRateLimit", 50),
            max_sync_on_load_distance: integer(server, "maxSyncOnLoadRequestDistance", 4096),
            player_bandwidth_limit: integer(server, "playerBandwidthLimit", 500),
            global_bandwidth_limit: integer(server, "globalBandwidthLimit", 0),
            adaptive_transfer_speed: boolean(server, "enableAdaptiveTransferSpeed", false),
            generator_plan: generator.and_then(|table| table.get("generatorPlan")).and_then(toml::Value::as_str).and_then(GeneratorPlan::parse).unwrap_or(defaults.generator_plan),
            api_plan: None,
            generation_center_chunk_x: integer(generator, "generationCenterChunkX", 0),
            generation_center_chunk_z: integer(generator, "generationCenterChunkZ", 0),
            generation_max_chunk_radius: integer(generator, "generationMaxChunkRadius", 0),
            disable_unchanged_chunk_check: boolean(building, "disableUnchangedChunkCheck", false),
            data_compression: building.and_then(|table| table.get("dataCompression")).and_then(toml::Value::as_str).and_then(Compression::parse).unwrap_or(defaults.data_compression),
            world_compression: building.and_then(|table| table.get("worldCompression")).and_then(toml::Value::as_str).and_then(WorldCompression::parse).unwrap_or(defaults.world_compression),
            threads: usize::try_from(integer(threading, "numberOfThreads", defaults.threads as i32)).unwrap_or(1).max(1),
            generation_log_interval: i64::from(integer(generator, "generationProgressDisplayIntervalInSeconds", 2)),
        }
    }

    /// `generatorPlan.get()`: the API value while one is set, else the file's.
    pub fn plan(&self) -> GeneratorPlan {
        self.api_plan.unwrap_or(self.generator_plan)
    }

    /// The server's own `SessionConfig`, before any client constrains it.
    pub fn session(&self) -> SessionConfig {
        SessionConfig {
            generator_plan: self.plan(),
            max_generation_request_distance: self.max_generation_request_distance,
            generation_center_chunk_x: self.generation_center_chunk_x,
            generation_center_chunk_z: self.generation_center_chunk_z,
            generation_max_chunk_radius: self.generation_max_chunk_radius,
            generation_request_rate_limit: self.generation_request_rate_limit,
            real_time_updates: self.real_time_updates,
            real_time_update_distance: self.real_time_update_distance,
            synchronize_on_load: self.synchronize_on_load,
            max_sync_on_load_distance: self.max_sync_on_load_distance,
            sync_on_load_rate_limit: self.sync_on_load_rate_limit,
            player_bandwidth_limit: self.player_bandwidth_limit,
        }
    }

    /// `ServerPlayerState.serverKey`: empty, or the server id and the trimmed key, with only the allowed characters.
    pub fn sent_server_key(&self) -> String {
        if self.server_key.is_empty() {
            return String::new();
        }
        clean_key(&format!("{}_{}", self.server_id, self.server_key.trim()))
    }

    /// `ServerLevelWrapper.createKeyedLevelDimensionName` on a dedicated server.
    pub fn level_key(&self, dimension: &str, hashed_seed: i64) -> String {
        if !self.send_level_keys {
            return dimension.to_owned();
        }
        let prefix = if self.level_key_prefix.is_empty() { encoded_seed(hashed_seed) } else { self.level_key_prefix.clone() };
        let main = format!("@{dimension}");
        let keep = MAX_KEY_LENGTH.saturating_sub(main.encode_utf16().count()).min(prefix.encode_utf16().count());
        let kept: String = String::from_utf16_lossy(&prefix.encode_utf16().take(keep).collect::<Vec<u16>>());
        format!("{kept}{main}")
    }
}

/// `LevelInitMessage.MAX_LENGTH`.
const MAX_KEY_LENGTH: usize = 150;

/// Removes what `[^a-zA-Z0-9-_ ]` matches, then spaces become underscores.
fn clean_key(text: &str) -> String {
    text.chars().filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | ' ')).map(|character| if character == ' ' { '_' } else { character }).collect()
}

/// `getHashedSeedEncoded`: the hashed seed's eight bytes in Guava's base32hex, the 13 characters before the padding,
/// in lower case.
fn encoded_seed(hashed_seed: i64) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
    let bytes = hashed_seed.to_be_bytes();
    let mut bits: u128 = 0;
    for byte in bytes {
        bits = (bits << 8) | u128::from(byte);
    }
    // 64 bits padded to 65, five at a time.
    bits <<= 1;
    (0..13).rev().map(|group| ALPHABET[((bits >> (group * 5)) & 0x1f) as usize] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_encode_as_guava_does() {
        assert_eq!(encoded_seed(1), "0000000000002");
        assert_eq!(encoded_seed(-1), "vvvvvvvvvvvvu");
    }

    #[test]
    fn level_keys_name_the_dimension() {
        let config = Config::default();
        assert_eq!(config.level_key("minecraft:overworld", 1), "0000000000002@minecraft:overworld");
        let keyed = Config { server_key: " my server!".to_owned(), server_id: 7, ..Config::default() };
        assert_eq!(keyed.sent_server_key(), "7_my_server");
    }
}
