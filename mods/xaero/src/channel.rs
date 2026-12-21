//! Config channels and what the server does with them (`ConfigChannel`, `ConfigChannelCommonInit`,
//! `ServerConfigManager`, `ConfigProfileManagerIO`, `ServerConfigChannelSynchronizer`, `ServerPlayerConfigSynchronizer`,
//! `ServerConfigChangeListener`).
//!
//! Each mod keeps its options on a channel: a common config (`common.cfg`), and server config profiles
//! (`server_profiles/<id>.cfg`), one of which the server enforces on players. Players allowed to edit server profiles
//! (operators of level 2 and up: no permission mod Xaero knows runs on Calcite) see every profile and can change them
//! from the client; every player gets the values of the profile enforced on them, and hears when they change.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use calcite_mod_api::nbt::{Compound, Tag};
use calcite_mod_api::{LogLevel, PlayerId, PlayerInfo, Server};

use crate::config::{self, Config, DEFAULT_ENFORCED_PROFILE, DEFAULT_PROFILE_ID, Invalid, Kind, OptionDef, Options, PROFILE_NAME, Set, Value, cfg};
use crate::packets::{self, Serverbound};
use crate::{Journal, java};

/// `ConfigConstants.PRIMARY_COMMON_CONFIG`: the common config's file name, without its extension.
const COMMON: &str = "common";
const EXTENSION: &str = ".cfg";
const SERVER_PROFILES: &str = "server_profiles";
/// The `configType` server profile files name in their header.
const SERVER_CONFIG: &str = "Server Config";
/// The option holding the permission node that picks a player's enforced profile.
pub const ENFORCED_PROFILE_NODE: &str = "enforced_profile_permission_node";
/// `CommandPermissionLevels.LEVEL_GAMEMASTERS`, which lets a player edit server profiles.
const EDITOR_LEVEL: u8 = 2;

/// What the profile Xaero last synchronized as the default enforced one was. Java holds the profile object itself, so
/// one deleted since keeps the values it had.
#[derive(Debug, Clone)]
enum LastSynced {
    None,
    Live(String),
    Detached(Box<Config>),
}

/// A `ConfigChannel`, server side.
#[derive(Debug)]
pub struct Channel {
    pub id: &'static str,
    pub options: Options,
    pub primary_options: Options,
    pub primary: Config,
    /// The server profiles, in the manager's order.
    profiles: Vec<Config>,
    config_path: PathBuf,
    default_configs_path: PathBuf,
    last_synced: LastSynced,
}

/// How a channel is built: its id, folders and the mod's own options.
pub struct ChannelSpec {
    pub id: &'static str,
    /// Under `config/`, such as `xaero/lib`.
    pub folder: &'static str,
    /// The default of the permission node option, such as `xaero.lib.enforced_server_profile`.
    pub enforced_node: &'static str,
    pub primary: Vec<OptionDef>,
    pub profiled: Vec<OptionDef>,
}

impl Channel {
    /// `ConfigChannel.Builder.build` and `ConfigChannelCommonInit.handle`: registers the options, loads the common
    /// config and the server profiles, makes the default profile when the enforced one is missing, and saves them all.
    pub fn register(spec: ChannelSpec, root: &Path, journal: &mut Journal) -> Channel {
        let config_path = root.join(calcite_mod_api::config::FOLDER).join(spec.folder);
        let default_configs_path = root.join("defaultconfigs").join(spec.folder);
        journal.push((LogLevel::Info, format!("Registering common data for channel {}!", spec.id)));
        let mut primary_options = Options::default();
        primary_options.register(config::primary_builtin());
        primary_options.register(OptionDef::plain(ENFORCED_PROFILE_NODE, Kind::Text(500), Value::Text(spec.enforced_node.to_owned())).build());
        for option in spec.primary {
            primary_options.register(option);
        }
        let mut options = Options::default();
        for option in config::profiled_builtins() {
            options.register(option);
        }
        for option in spec.profiled {
            options.register(option);
        }
        journal.push((LogLevel::Info, format!("Loading primary common config for channel {}!", spec.id)));
        let common_file = config_path.join(format!("{COMMON}{EXTENSION}"));
        let loaded = if common_file.exists() {
            cfg::load(&common_file, &primary_options, false, false, journal)
        } else {
            cfg::load(&default_configs_path.join(format!("{COMMON}{EXTENSION}")), &primary_options, false, false, journal)
        };
        let primary = loaded.unwrap_or_else(|| Config::new(&primary_options, false));
        let mut channel = Channel { id: spec.id, options, primary_options, primary, profiles: Vec::new(), config_path, default_configs_path, last_synced: LastSynced::None };
        channel.save_primary(journal);
        journal.push((LogLevel::Info, format!("Loading server config profiles for channel {}!", spec.id)));
        channel.load_profiles(journal);
        if channel.default_enforced().is_none() {
            if channel.profile(DEFAULT_PROFILE_ID).is_none() {
                let mut profile = Config::profile(DEFAULT_PROFILE_ID, &channel.options, true);
                let name = channel.options.get(PROFILE_NAME).expect("built in").clone();
                let _ = profile.set(&name, Some(Value::Text("Default".to_owned())));
                channel.profiles.push(profile);
            }
            let option = channel.primary_options.get(DEFAULT_ENFORCED_PROFILE).expect("built in").clone();
            let _ = channel.primary.set(&option, Some(Value::Text(DEFAULT_PROFILE_ID.to_owned())));
        }
        let ids: Vec<String> = channel.profiles.iter().filter_map(|profile| profile.profile_id.clone()).collect();
        for id in ids {
            channel.save_profile(&id, journal);
        }
        channel.last_synced = channel.default_enforced().and_then(|profile| profile.profile_id.clone()).map_or(LastSynced::None, LastSynced::Live);
        channel
    }

    fn profiles_path(&self) -> PathBuf {
        self.config_path.join(SERVER_PROFILES)
    }

    /// `ConfigProfileManagerIO.load`: every `.cfg` file in the folder, or in `defaultconfigs` when the folder is missing.
    fn load_profiles(&mut self, journal: &mut Journal) {
        self.profiles.clear();
        let mut folder = self.profiles_path();
        if !folder.exists() {
            folder = self.default_configs_path.join(SERVER_PROFILES);
            if !folder.exists() {
                return;
            }
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() || !path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(EXTENSION)) {
                continue;
            }
            if let Some(profile) = cfg::load(&path, &self.options, true, true, journal) {
                if self.profile(profile.profile_id.as_deref().unwrap_or_default()).is_some() {
                    journal.push((LogLevel::Error, format!("Duplicate server config profile {} in {}. Skipping.", profile.profile_id.unwrap_or_default(), folder.display())));
                    continue;
                }
                self.profiles.push(profile);
            }
        }
    }

    pub fn profile(&self, id: &str) -> Option<&Config> {
        self.profiles.iter().find(|profile| profile.profile_id.as_deref() == Some(id))
    }

    fn profile_mut(&mut self, id: &str) -> Option<&mut Config> {
        self.profiles.iter_mut().find(|profile| profile.profile_id.as_deref() == Some(id))
    }

    /// The id the common config names as the default enforced profile.
    pub fn default_enforced_id(&self) -> Option<&str> {
        self.primary.get(DEFAULT_ENFORCED_PROFILE).and_then(Value::as_text)
    }

    /// `ServerConfigManager.getDefaultEnforcedProfile`: missing when the common config names no profile that exists.
    pub fn default_enforced(&self) -> Option<&Config> {
        self.default_enforced_id().and_then(|id| self.profile(id))
    }

    /// The value the profile enforced on every player holds for an option, as `ConfigProfile.get` gives it.
    pub fn enforced_value(&self, option: &str) -> Option<&Value> {
        self.default_enforced()?.get(option)
    }

    /// `SingleConfigManager.getEffective` on the common config: no server redirectors are registered.
    pub fn primary_value(&self, option: &str) -> Option<&Value> {
        self.primary.get(option)
    }

    pub fn save_primary(&mut self, journal: &mut Journal) {
        if let Err(error) = fs::create_dir_all(&self.config_path) {
            journal.push((LogLevel::Error, format!("Failed to create {}: {error}", self.config_path.display())));
            return;
        }
        cfg::save(&mut self.primary, &self.primary_options, &self.config_path.join(format!("{COMMON}{EXTENSION}")), None, journal);
    }

    /// `ConfigProfileManagerIO.save`.
    pub fn save_profile(&mut self, id: &str, journal: &mut Journal) {
        let folder = self.profiles_path();
        if let Err(error) = fs::create_dir_all(&folder) {
            journal.push((LogLevel::Error, format!("Failed to create config profile directory! {error}")));
            return;
        }
        let file = folder.join(format!("{id}{EXTENSION}"));
        let options = self.options.clone();
        if let Some(profile) = self.profile_mut(id) {
            cfg::save(profile, &options, &file, Some(SERVER_CONFIG), journal);
        }
    }

    /// Sets an option on the default enforced profile at startup, as the legacy settings file does.
    pub fn set_enforced(&mut self, option: &str, value: Value) -> Result<Set, Invalid> {
        let option = self.options.get(option).expect("an option of this channel").clone();
        let id = self.default_enforced_id().map(str::to_owned);
        match id.and_then(|id| self.profile_mut(&id)) {
            Some(profile) => profile.set(&option, Some(value)),
            None => Err(Invalid("no default enforced profile".to_owned())),
        }
    }

    pub fn set_primary(&mut self, option: &str, value: Value) -> Result<Set, Invalid> {
        let option = self.primary_options.get(option).expect("an option of this channel").clone();
        self.primary.set(&option, Some(value))
    }

    pub fn save_enforced(&mut self, journal: &mut Journal) {
        if let Some(id) = self.default_enforced_id().map(str::to_owned) {
            self.save_profile(&id, journal);
        }
    }

    /// `AbstractConfigPacket.OptionEntry.of` for an option of a profile.
    fn entry(&self, profile: &Config, option: &'static str) -> (&'static str, Option<Tag>) {
        let kind = self.options.get(option).map_or(Kind::Bool, |option| option.kind);
        (option, profile.get(option).map(|value| kind.encode_tag(value)))
    }

    /// `CommonConfigChannelSynchronizer.getAllConfigEntries`.
    fn all_entries(&self, profile: &Config) -> Compound {
        packets::option_entries(profile.used().map(|option| self.entry(profile, option)).collect())
    }

    /// `getConfigDifferenceEntries`: every option, in registration order, whose value differs between the profiles.
    fn difference_entries(&self, from: &Config, to: &Config) -> Compound {
        let entries = self
            .options
            .iter()
            .filter(|option| match (from.get(option.id), to.get(option.id)) {
                (Some(a), Some(b)) => !a.same(b),
                (None, None) => false,
                _ => true,
            })
            .map(|option| (option.id, to.get(option.id).map(|value| option.kind.encode_tag(value))))
            .collect();
        packets::option_entries(entries)
    }

    fn last_synced(&self) -> Option<Config> {
        match &self.last_synced {
            LastSynced::None => None,
            LastSynced::Live(id) => self.profile(id).cloned(),
            LastSynced::Detached(profile) => Some((**profile).clone()),
        }
    }
}

/// A player's side of XaeroLib (`ServerPlayerData`, `ServerPlayerConfigSynchronizer`, the cached permissions).
#[derive(Debug, Default)]
struct LibPlayer {
    /// The channel the client was last told the packets are about.
    output: Option<&'static str>,
    /// The channel the client last said its packets are about.
    input: Option<&'static str>,
    /// Whether the player may edit server profiles, as last checked.
    editor: bool,
    /// Set when the player was opped or deopped, to check again on their next tick.
    update_permissions: bool,
}

/// XaeroLib's state on the server: every channel the mods registered, and what it knows of each player.
#[derive(Debug, Default)]
pub struct Lib {
    channels: Vec<Channel>,
    players: HashMap<PlayerId, LibPlayer>,
}

/// The game a sync works through: the players and where to send packets. The server answers in the game; tests stand
/// in for it.
pub struct Game<'a> {
    pub server: &'a mut dyn Server,
    pub journal: &'a mut Journal,
}

impl Game<'_> {
    fn send(&mut self, player: PlayerId, data: &[u8]) {
        self.server.send_payload(player, packets::CHANNEL, data);
    }
}

impl Lib {
    pub fn add_channel(&mut self, channel: Channel) {
        assert!(self.channel(channel.id).is_none(), "Attempted to register a duplicate config channel: {}", channel.id);
        self.channels.push(channel);
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    pub fn channel_mut(&mut self, id: &str) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|channel| channel.id == id)
    }

    /// The channels in the order `ConfigChannelRegistry`'s `HashMap<Identifier, ConfigChannel>` iterates them.
    fn registry_order(&self) -> Vec<&'static str> {
        let ids: Vec<&'static str> = self.channels.iter().map(|channel| channel.id).collect();
        java::identifier_map_order(&ids)
    }

    fn player(&mut self, id: PlayerId) -> &mut LibPlayer {
        self.players.entry(id).or_default()
    }

    fn editor(&self, id: PlayerId) -> bool {
        self.players.get(&id).is_some_and(|player| player.editor)
    }

    /// `ServerPlayerConfigSynchronizer.send`: a packet about a channel, told first if it is not the last one.
    fn send(&mut self, game: &mut Game<'_>, player: PlayerId, channel: &'static str, data: &[u8]) {
        let state = self.player(player);
        if state.output != Some(channel) {
            state.output = Some(channel);
            game.send(player, &packets::config_channel(channel));
        }
        game.send(player, data);
    }

    /// The players to sync to, in the order they joined, with the channel's enforced profile: on Calcite, always the
    /// default enforced one.
    fn players(game: &Game<'_>) -> Vec<PlayerInfo> {
        game.server.players()
    }

    /// `PlayerConfigChannelPermissionUpdater.handle`: whether the player may edit profiles, and, after an op change,
    /// what they may see of the profiles now.
    fn update_permissions(&mut self, game: &mut Game<'_>, player: &PlayerInfo, resync: bool) {
        self.player(player.id).editor = player.op_level >= EDITOR_LEVEL;
        if resync {
            for channel in self.registry_order() {
                self.sync_editing_info(game, player.id, channel);
            }
        }
    }

    /// The end of `placeNewPlayer` (`ServerPlayerLoginHandler`): the player's permissions, the handshake, then each
    /// channel's profiles and enforced values.
    pub fn logged_in(&mut self, game: &mut Game<'_>, player: &PlayerInfo) {
        self.update_permissions(game, player, false);
        game.send(player.id, &packets::byte_packet(packets::SERVER_HANDSHAKE));
        for channel in self.registry_order() {
            self.sync_editing_info(game, player.id, channel);
            self.sync_enforced_on_login(game, player.id, channel);
        }
    }

    /// The start of `sendLevelInfo`.
    pub fn send_level_info(game: &mut Game<'_>, player: PlayerId) {
        game.send(player, &packets::byte_packet(packets::DIMENSION_HANDSHAKE));
    }

    /// `PlayerList.op` and `deop`: the player's permissions are checked again on their next tick.
    pub fn op_changed(&mut self, player: PlayerId) {
        self.player(player).update_permissions = true;
    }

    /// The start of `Player.tick` (`ServerPlayerTickHandler`).
    pub fn player_tick(&mut self, game: &mut Game<'_>, player: &PlayerInfo) {
        if std::mem::take(&mut self.player(player.id).update_permissions) {
            self.update_permissions(game, player, true);
        }
    }

    /// The player left: the next join starts from scratch, as a new `ServerPlayer` does.
    pub fn left(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }

    /// `syncServerProfileEditingInfo`: editors get every profile and the default enforced one, others an empty list.
    fn sync_editing_info(&mut self, game: &mut Game<'_>, player: PlayerId, channel_id: &'static str) {
        let packet = {
            let channel = self.channel(channel_id).expect("registered");
            if self.editor(player) {
                let entries: Vec<(String, String)> = channel.profiles.iter().map(|profile| (profile.profile_id.clone().unwrap_or_default(), profile.name())).collect();
                packets::profile_info(&entries, channel.default_enforced_id(), true)
            } else {
                packets::profile_info(&[], None, true)
            }
        };
        self.send(game, player, channel_id, &packet);
    }

    /// `syncEnforcedConfigOnLogin`: every value of the profile enforced on the player.
    fn sync_enforced_on_login(&mut self, game: &mut Game<'_>, player: PlayerId, channel_id: &'static str) {
        let packet = {
            let channel = self.channel(channel_id).expect("registered");
            let Some(profile) = channel.default_enforced() else {
                game.journal.push((LogLevel::Error, format!("Channel {channel_id} has no default enforced profile to sync to {player}.")));
                return;
            };
            packets::enforced_config(channel.all_entries(profile), true)
        };
        self.send(game, player, channel_id, &packet);
    }

    /// A client's packet on `xaerolib:main`.
    pub fn receive(&mut self, game: &mut Game<'_>, player: &PlayerInfo, data: &[u8]) {
        let Some(packet) = packets::read(data) else {
            return;
        };
        let input = self.players.get(&player.id).and_then(|state| state.input);
        match packet {
            Serverbound::ClientOnly => {}
            Serverbound::ConfigChannel(channel) => {
                let known = channel.and_then(|id| self.channel(&id).map(|channel| channel.id));
                self.player(player.id).input = known;
            }
            Serverbound::ProfileRequest(Some(profile)) => {
                if let Some(channel) = input {
                    self.profile_requested(game, player, channel, &profile);
                }
            }
            Serverbound::ProfileEdit(Some((profile, entries))) => {
                if let Some(channel) = input {
                    self.profile_edited(game, player, channel, &profile, &entries);
                }
            }
            Serverbound::ProfileInfo(Some((entries, default))) => {
                if let Some(channel) = input {
                    self.profile_info(game, player, channel, &entries, default.as_deref());
                }
            }
            Serverbound::ProfileDelete(Some(profile)) => {
                if let Some(channel) = input {
                    self.profile_deleted(game, player, channel, &profile);
                }
            }
            Serverbound::ProfileCreate(Some((profile, name, copied))) => {
                if let Some(channel) = input {
                    self.profile_created(game, player, channel, &profile, &name, &copied);
                }
            }
            Serverbound::ProfileRequest(None) | Serverbound::ProfileEdit(None) | Serverbound::ProfileInfo(None) | Serverbound::ProfileDelete(None) | Serverbound::ProfileCreate(None) => {}
        }
    }

    /// `onProfileRequestPacket`.
    fn profile_requested(&mut self, game: &mut Game<'_>, player: &PlayerInfo, channel_id: &'static str, profile: &str) {
        if !self.editor(player.id) {
            return;
        }
        let channel = self.channel(channel_id).expect("registered");
        let packet = match channel.profile(profile) {
            Some(found) => packets::profile_edit(profile, channel.all_entries(found)),
            None => {
                game.journal.push((LogLevel::Error, format!("Requested a non-existent server config profile: {profile}")));
                return;
            }
        };
        self.send(game, player.id, channel_id, &packet);
    }

    /// `onEditProfilePacket`: each value in turn, in the order the packet's compound iterates; a value the option
    /// rejects stops the rest, and the profile is then not saved.
    fn profile_edited(&mut self, game: &mut Game<'_>, player: &PlayerInfo, channel_id: &'static str, profile: &str, entries: &Compound) {
        if !self.editor(player.id) {
            return;
        }
        if self.channel(channel_id).expect("registered").profile(profile).is_none() {
            game.journal.push((LogLevel::Error, format!("Attempted to edit a non-existent server config profile: {profile}")));
            return;
        }
        if self.set_values(game, channel_id, profile, entries).is_err() {
            return;
        }
        self.channel_mut(channel_id).expect("registered").save_profile(profile, game.journal);
    }

    /// `CommonConfigChannelSynchronizer.setConfigValues` on a profile.
    fn set_values(&mut self, game: &mut Game<'_>, channel_id: &'static str, profile: &str, entries: &Compound) -> Result<(), Invalid> {
        for (option_id, tag) in entries.iter_java_order() {
            let channel = self.channel(channel_id).expect("registered");
            let Some(option) = channel.options.get(option_id).cloned() else {
                game.journal.push((LogLevel::Warn, format!("Received invalid config option ID {option_id} for channel {channel_id}. Skipping.")));
                continue;
            };
            let value = match tag {
                Tag::Compound(compound) if compound.is_empty() => None,
                tag => match option.kind.decode_tag(tag) {
                    Some(value) => Some(value),
                    None => {
                        game.journal.push((LogLevel::Warn, format!("Failed to decode received value for option {option_id} of channel {channel_id}. Skipping.")));
                        continue;
                    }
                },
            };
            self.set_profile_value(game, channel_id, profile, &option, value)?;
        }
        Ok(())
    }

    /// `Config.set` on a profile, and what `ServerConfigChangeListener` does when it changed: the name goes to
    /// editors, and the value to the players the profile is enforced on.
    fn set_profile_value(&mut self, game: &mut Game<'_>, channel_id: &'static str, profile: &str, option: &OptionDef, value: Option<Value>) -> Result<Set, Invalid> {
        let channel = self.channel_mut(channel_id).expect("registered");
        let Some(config) = channel.profile_mut(profile) else {
            return Ok(Set::Unchanged);
        };
        let set = config.set(option, value)?;
        if set == Set::Changed {
            if option.id == PROFILE_NAME {
                self.sync_profile_info_change(game, channel_id, profile);
            }
            self.sync_option_value_change(game, channel_id, profile, option.id);
        }
        Ok(set)
    }

    /// `syncProfileInfoChange`: a profile's new name, to editors.
    fn sync_profile_info_change(&mut self, game: &mut Game<'_>, channel_id: &'static str, profile: &str) {
        let Some(name) = self.channel(channel_id).and_then(|channel| channel.profile(profile)).map(Config::name) else {
            return;
        };
        let packet = packets::profile_info(&[(profile.to_owned(), name)], None, false);
        for player in Self::players(game) {
            if self.editor(player.id) {
                self.send(game, player.id, channel_id, &packet);
            }
        }
    }

    /// `syncOptionValueChange`: an option's new value, to the players the profile is enforced on.
    fn sync_option_value_change(&mut self, game: &mut Game<'_>, channel_id: &'static str, profile: &str, option: &'static str) {
        let packet = {
            let channel = self.channel(channel_id).expect("registered");
            if channel.default_enforced_id() != Some(profile) {
                return;
            }
            let Some(config) = channel.profile(profile) else {
                return;
            };
            packets::enforced_config(packets::option_entries(vec![channel.entry(config, option)]), false)
        };
        for player in Self::players(game) {
            self.send(game, player.id, channel_id, &packet);
        }
    }

    /// `onConfigProfileInfoPacket`: renames, then maybe a new default enforced profile.
    fn profile_info(&mut self, game: &mut Game<'_>, player: &PlayerInfo, channel_id: &'static str, entries: &[(String, String)], default: Option<&str>) {
        if !self.editor(player.id) {
            return;
        }
        let name_option = self.channel(channel_id).expect("registered").options.get(PROFILE_NAME).expect("built in").clone();
        for (id, name) in entries {
            if !name_option.is_valid(&Value::Text(id.clone())) || !name_option.is_valid(&Value::Text(name.clone())) {
                continue;
            }
            if self.channel(channel_id).expect("registered").profile(id).is_none() {
                continue;
            }
            if self.set_profile_value(game, channel_id, id, &name_option, Some(Value::Text(name.clone()))).is_err() {
                return;
            }
            self.channel_mut(channel_id).expect("registered").save_profile(id, game.journal);
        }
        if let Some(default) = default {
            let _ = self.set_default_enforced(game, channel_id, default);
        }
    }

    /// `ServerConfigManager.setDefaultEnforcedProfileId`, and the switch it syncs when the value changed.
    fn set_default_enforced(&mut self, game: &mut Game<'_>, channel_id: &'static str, profile: &str) -> Result<(), Invalid> {
        let channel = self.channel_mut(channel_id).expect("registered");
        let option = channel.primary_options.get(DEFAULT_ENFORCED_PROFILE).expect("built in").clone();
        let set = channel.primary.set(&option, Some(Value::Text(profile.to_owned())))?;
        if set == Set::Changed && !self.sync_default_switch(game, channel_id) {
            // The original's switch throws on a profile that does not exist, after the value changed and before the
            // common config is saved.
            return Err(Invalid(format!("No server config profile {profile}")));
        }
        self.channel_mut(channel_id).expect("registered").save_primary(game.journal);
        Ok(())
    }

    /// `syncDefaultEnforcedConfigProfileSwitch`: editors hear the new default; players on the default profile get
    /// what differs between the profile they had and the new one.
    fn sync_default_switch(&mut self, game: &mut Game<'_>, channel_id: &'static str) -> bool {
        let (info, difference) = {
            let channel = self.channel_mut(channel_id).expect("registered");
            let Some(to) = channel.default_enforced().cloned() else {
                return false;
            };
            let from = channel.last_synced();
            let to_id = to.profile_id.clone().unwrap_or_default();
            channel.last_synced = LastSynced::Live(to_id.clone());
            let difference = from.map(|from| channel.difference_entries(&from, &to)).unwrap_or_default();
            (packets::profile_info(&[], Some(&to_id), false), packets::enforced_config(difference, false))
        };
        for player in Self::players(game) {
            if self.editor(player.id) {
                self.send(game, player.id, channel_id, &info);
            }
            self.send(game, player.id, channel_id, &difference);
        }
        true
    }

    /// `onDeleteConfigProfilePacket`. The default profile cannot go. When the default enforced profile goes, `default`
    /// takes its place first.
    fn profile_deleted(&mut self, game: &mut Game<'_>, player: &PlayerInfo, channel_id: &'static str, profile: &str) {
        if !self.editor(player.id) {
            return;
        }
        if profile == DEFAULT_PROFILE_ID {
            game.journal.push((LogLevel::Error, format!("Player {} attempted to delete the default server config profile. Very strange!", player.name)));
            return;
        }
        if self.channel(channel_id).expect("registered").profile(profile).is_none() {
            return;
        }
        if self.channel(channel_id).expect("registered").default_enforced_id() == Some(profile) && self.set_default_enforced(game, channel_id, DEFAULT_PROFILE_ID).is_err() {
            return;
        }
        // syncEnforcedConfigProfileDeletion finds no player on the deleted profile: every player is on the default one,
        // which is never the deleted one by now.
        let channel = self.channel_mut(channel_id).expect("registered");
        let index = channel.profiles.iter().position(|config| config.profile_id.as_deref() == Some(profile)).expect("found above");
        let removed = channel.profiles.remove(index);
        if matches!(&channel.last_synced, LastSynced::Live(id) if id == profile) {
            channel.last_synced = LastSynced::Detached(Box::new(removed.clone()));
        }
        let packet = packets::profile_delete(profile);
        for other in Self::players(game) {
            if self.editor(other.id) {
                self.send(game, other.id, channel_id, &packet);
            }
        }
        let channel = self.channel(channel_id).expect("registered");
        let file = channel.profiles_path().join(format!("{profile}{EXTENSION}"));
        cfg::delete(&removed, &channel.options, &file, game.journal);
    }

    /// `onCreateConfigProfilePacket`: a profile, maybe copying another's values, then named. The original lets any
    /// client do this, with any id as a file name; here only editors can, and only with ids that are plain file names.
    fn profile_created(&mut self, game: &mut Game<'_>, player: &PlayerInfo, channel_id: &'static str, profile: &str, name: &str, copied: &str) {
        if !self.editor(player.id) || !plain_file_name(profile) {
            return;
        }
        let channel = self.channel_mut(channel_id).expect("registered");
        let existed = channel.profile(profile).is_some();
        let base = channel.profile(copied).cloned();
        if !existed {
            let mut created = Config::profile(profile, &channel.options, true);
            if let Some(base) = &base {
                for option in channel.options.iter() {
                    let _ = created.set(option, base.get(option.id).cloned());
                }
            }
            channel.profiles.push(created);
        } else if let Some(base) = &base {
            for option in channel.options.clone().iter() {
                if self.set_profile_value(game, channel_id, profile, option, base.get(option.id).cloned()).is_err() {
                    return;
                }
            }
        }
        let name_option = self.channel(channel_id).expect("registered").options.get(PROFILE_NAME).expect("built in").clone();
        if self.set_profile_value(game, channel_id, profile, &name_option, Some(Value::Text(name.to_owned()))).is_err() {
            return;
        }
        self.channel_mut(channel_id).expect("registered").save_profile(profile, game.journal);
    }
}

/// An id that names a file in the profiles folder and nothing else.
fn plain_file_name(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\', '\0'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::testing::FakeServer;

    fn lib(root: &Path) -> Lib {
        let mut journal = Journal::new();
        let mut lib = Lib::default();
        let spec = ChannelSpec { id: "xaerominimap:main", folder: "xaero/minimap", enforced_node: "xaero.minimap.enforced_server_profile", primary: Vec::new(), profiled: Vec::new() };
        lib.add_channel(Channel::register(spec, root, &mut journal));
        lib
    }

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xaero-channel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn packet(index: u8, fields: Vec<(&str, &str)>) -> Vec<u8> {
        packets::with_nbt(index, fields.into_iter().map(|(key, value)| (key.to_owned(), Tag::String(value.to_owned()))).collect())
    }

    #[test]
    fn a_new_channel_writes_its_files() {
        let root = root("files");
        lib(&root);
        let folder = root.join("config/xaero/minimap");
        assert_eq!(fs::read_to_string(folder.join("common.cfg")).unwrap(), "default_enforced_profile = default\nenforced_profile_permission_node = xaero.minimap.enforced_server_profile\n");
        assert_eq!(fs::read_to_string(folder.join("server_profiles/default.cfg")).unwrap(), "############\n## Server Config Profile \"default\"\n##\n\nprofile_name = Default\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_editors_see_the_profiles() {
        let root = root("login");
        let mut lib = lib(&root);
        let mut server = FakeServer::default();
        let operator = server.add_player("Operator");
        server.player_mut(operator).op_level = 2;
        let player = server.add_player("Player");
        let mut journal = Journal::new();
        for id in [operator, player] {
            let info = server.player(id).unwrap();
            lib.logged_in(&mut Game { server: &mut server, journal: &mut journal }, &info);
        }
        let to = |id| server.payloads.iter().filter(|(to, _, _)| *to == id).map(|(_, _, data)| data.clone()).collect::<Vec<_>>();
        assert_eq!(to(operator)[2], packets::profile_info(&[("default".to_owned(), "Default".to_owned())], Some("default"), true));
        assert_eq!(to(player)[2], packets::profile_info(&[], None, true));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profiles_are_created_by_editors_only_and_only_in_their_folder() {
        let root = root("create");
        let mut lib = lib(&root);
        let mut server = FakeServer::default();
        let operator = server.add_player("Operator");
        server.player_mut(operator).op_level = 2;
        let player = server.add_player("Player");
        let mut journal = Journal::new();
        let channel = packets::config_channel("xaerominimap:main");
        for (id, profile) in [(player, "mine"), (operator, "../escaped"), (operator, "strict")] {
            let info = server.player(id).unwrap();
            let mut game = Game { server: &mut server, journal: &mut journal };
            lib.logged_in(&mut game, &info);
            lib.receive(&mut game, &info, &channel);
            lib.receive(&mut game, &info, &packet(packets::PROFILE_CREATE, vec![("i", profile), ("n", "Named"), ("c", "default")]));
        }
        let profiles = root.join("config/xaero/minimap/server_profiles");
        assert!(!profiles.join("mine.cfg").exists());
        assert!(!root.join("config/xaero/minimap/escaped.cfg").exists());
        assert_eq!(fs::read_to_string(profiles.join("strict.cfg")).unwrap(), "############\n## Server Config Profile \"strict\"\n##\n\nprofile_name = Named\n");
        fs::remove_dir_all(root).unwrap();
    }
}
