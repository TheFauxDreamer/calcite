//! Holds the mods compiled into this build and runs their callbacks, one mod at a time.
//!
//! The mods are loaded on the main thread before the server thread starts, because the command tree, which includes
//! their commands, is built while datapacks load. After that only the server thread touches them. A mod is taken out of
//! its slot while one of its callbacks runs, so an event that the callback itself causes reaches the other mods but not
//! the one that is busy.

pub mod content;
pub mod permissions;

use std::any::Any;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use calcite_loot::Escaped;
use calcite_mod_api::{CommandSpec, LogLevel};
use calcite_mod_api::host::{Kind, Loaded, valid_id};

use crate::log;
use crate::world::Relayed;
use permissions::Permissions;

/// Where saved data goes, under the world's `data` folder.
pub const SAVED_FOLDER: &str = "calcite_mods";
const SAVED_EXTENSION: &str = "json";

struct Host {
    slots: Vec<Option<Box<dyn Loaded>>>,
    ids: Vec<&'static str>,
    listening: Vec<Vec<usize>>,
    written: Vec<Option<String>>,
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);
static LISTENING: AtomicU32 = AtomicU32::new(0);
static COMMANDS: OnceLock<Vec<(usize, CommandSpec)>> = OnceLock::new();
static PERMISSIONS: OnceLock<Permissions> = OnceLock::new();
static CHANNELS: OnceLock<Vec<String>> = OnceLock::new();
static STATUS_FIELDS: OnceLock<Vec<(String, serde_json::Value)>> = OnceLock::new();
static DEFERRED: Mutex<Vec<Deferred>> = Mutex::new(Vec::new());
/// Set once the saved data is read: the save right after startup comes before that and must not write the empty
/// defaults over the files.
static LOADED: AtomicBool = AtomicBool::new(false);
/// Whether a mod keeps all chat unsigned (`Registrar::unsigned_chat_only`).
static UNSIGNED_CHAT_ONLY: AtomicBool = AtomicBool::new(false);
static STATUS_LOGS: OnceLock<Vec<String>> = OnceLock::new();

/// The mods' lines for each status ping answered, logged as the connection's Netty thread, which writes the answer.
pub fn log_status_reply(thread: &str) {
    for line in STATUS_LOGS.get().map_or(&[][..], Vec::as_slice) {
        log::info_from(thread, line);
    }
}

/// Whether a mod keeps all chat unsigned: chat session updates ignored, signatures taken off as chat arrives, all chat
/// trusted.
pub fn unsigned_chat_only() -> bool {
    UNSIGNED_CHAT_ONLY.load(Ordering::Acquire)
}

/// An event that happened where the game cannot reach the mods, to run once it can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deferred {
    BlockBroken { player: u128, level: usize, pos: [i32; 3], state: u16 },
}

/// Loads the mods of this build and reads `permissions.toml`. Runs once, before the server thread starts and before
/// anything reads the settings a mod may change.
pub fn install(properties: &mut crate::properties::ServerProperties) {
    let permissions = Permissions::load(Path::new(permissions::FILE)).unwrap_or_else(|error| {
        log::error(&format!("{} is not valid, so it grants no permission nodes: {error}", permissions::FILE));
        Permissions::default()
    });
    let _ = PERMISSIONS.set(permissions);
    let choice = Choice::read();
    let wanted: Vec<(&'static str, calcite_mods::Constructor)> = calcite_mods::all()
        .into_iter()
        .filter(|(id, _)| {
            let wanted = choice.wants(id);
            if !wanted {
                log::info(&format!("Not loading the mod {id}: {}", choice.why_not(id)));
            }
            wanted
        })
        .collect();
    calcite_mod_api::host::set_mod_list(wanted.iter().map(|(id, _)| (*id).to_owned()).collect());
    let chosen = wanted
        .into_iter()
        .map(|(id, construct)| {
            let mut loaded = construct();
            if loaded.id() != id {
                log::warn(&format!("The mod listed as {id} calls itself {}", loaded.id()));
            }
            for (level, line) in loaded.take_startup_log() {
                match level {
                    LogLevel::Info => log::info_from(log::MAIN_THREAD, &line),
                    LogLevel::Warn => log::warn_from(log::MAIN_THREAD, &line),
                    LogLevel::Error => log::error_from(log::MAIN_THREAD, &line),
                }
            }
            loaded
        })
        .collect();
    install_mods(chosen);
    if listens(Kind::ChunkLoad) || listens(Kind::ChunkSave) {
        crate::world::WATCH_CHUNKS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let mut unsigned = Vec::new();
    let mut status_logs = Vec::new();
    let mut fields = Vec::new();
    let mut contents = Vec::new();
    if let Some(host) = lock().as_ref() {
        for loaded in host.slots.iter().flatten() {
            contents.push((loaded.id(), loaded.content().clone()));
            if loaded.allows_unsigned_chat() {
                unsigned.push(loaded.id());
            }
            if loaded.unsigned_chat_only() {
                UNSIGNED_CHAT_ONLY.store(true, Ordering::Release);
            }
            status_logs.extend(loaded.status_logs().iter().cloned());
            for (name, value) in loaded.status_fields() {
                if VANILLA_STATUS_FIELDS.contains(&name.as_str()) || fields.iter().any(|(known, _)| known == name) {
                    log::warn(&format!("The mod {} cannot add the status field {name}: it is already there", loaded.id()));
                    continue;
                }
                fields.push((name.clone(), value.clone()));
            }
        }
    }
    if !unsigned.is_empty() && properties.enforce_secure_profile {
        log::info(&format!("enforce-secure-profile is off while the server runs, because the mod {} lets players send unsigned chat", unsigned.join(", ")));
        properties.enforce_secure_profile = false;
    }
    let _ = STATUS_FIELDS.set(fields);
    let _ = STATUS_LOGS.set(status_logs);
    content::install(&contents);
}

/// Which of the compiled-in mods to load: `config/calcite-mods.toml` can turn mods off, and the `CALCITE_MODS`
/// environment variable, a comma-separated list of ids, names the only ones to load.
struct Choice {
    disabled: Vec<String>,
    enabled: Vec<String>,
    only: Option<Vec<String>>,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ModsFile {
    #[serde(default)]
    disabled: Vec<String>,
    /// The example mods to load (`calcite_mods::EXAMPLES`), which otherwise stay off.
    #[serde(default)]
    enabled: Vec<String>,
}

const MODS_FILE: &str = "config/calcite-mods.toml";
const MODS_VARIABLE: &str = "CALCITE_MODS";

impl Choice {
    fn read() -> Choice {
        let file = match fs::read_to_string(MODS_FILE) {
            Ok(text) => toml::from_str::<ModsFile>(&text).unwrap_or_else(|error| {
                log::error(&format!("{MODS_FILE} is not valid, so every mod but the examples loads: {error}"));
                ModsFile::default()
            }),
            Err(_) => ModsFile::default(),
        };
        let only = std::env::var(MODS_VARIABLE).ok().map(|ids| ids.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect());
        Choice { disabled: file.disabled, enabled: file.enabled, only }
    }

    fn example(id: &str) -> bool {
        calcite_mods::EXAMPLES.contains(&id)
    }

    /// Every listed mod but those `disabled` names, or only those `CALCITE_MODS` names; an example only when `enabled`
    /// or `CALCITE_MODS` asks for it.
    fn wants(&self, id: &str) -> bool {
        if self.disabled.iter().any(|known| known == id) {
            return false;
        }
        match &self.only {
            Some(only) => only.iter().any(|known| known == id),
            None => !Choice::example(id) || self.enabled.iter().any(|known| known == id),
        }
    }

    fn why_not(&self, id: &str) -> String {
        if self.disabled.iter().any(|known| known == id) {
            format!("it is disabled in {MODS_FILE}")
        } else if self.only.is_some() {
            format!("{MODS_VARIABLE} leaves it out")
        } else {
            format!("it is an example; enable it in {MODS_FILE}")
        }
    }
}

const VANILLA_STATUS_FIELDS: [&str; 7] = ["description", "players", "version", "favicon", "enforcesSecureChat", "contact", "previewsChat"];

/// Adds the mods' status fields to the status JSON, before its closing brace.
pub fn push_status_fields(json: &mut String) {
    for (name, value) in STATUS_FIELDS.get().map_or(&[][..], Vec::as_slice) {
        if let (Ok(name), Ok(value)) = (serde_json::to_string(name), serde_json::to_string(value)) {
            json.push(',');
            json.push_str(&name);
            json.push(':');
            json.push_str(&value);
        }
    }
}

fn install_mods(all: Vec<Box<dyn Loaded>>) {
    let mut slots: Vec<Option<Box<dyn Loaded>>> = Vec::new();
    let mut ids: Vec<&'static str> = Vec::new();
    for loaded in all {
        let id = loaded.id();
        if !valid_id(id) {
            log::error(&format!("Not loading the mod \"{id}\": an id is lowercase letters, digits, '_', '-' and '.'"));
            continue;
        }
        if ids.contains(&id) {
            log::error(&format!("Not loading a second mod with the id {id}"));
            continue;
        }
        ids.push(id);
        slots.push(Some(loaded));
    }
    let listening: Vec<Vec<usize>> = Kind::ALL
        .iter()
        .map(|&kind| (0..slots.len()).filter(|&index| slots[index].as_ref().is_some_and(|loaded| loaded.listens(kind))).collect())
        .collect();
    let mask = listening.iter().enumerate().filter(|(_, mods)| !mods.is_empty()).fold(0, |mask, (bit, _)| mask | 1 << bit);
    let commands = slots
        .iter()
        .enumerate()
        .flat_map(|(index, loaded)| loaded.iter().flat_map(move |loaded| loaded.commands().iter().cloned().map(move |spec| (index, spec))))
        .collect();
    let _ = COMMANDS.set(commands);
    let mut global: Vec<String> = Vec::new();
    if crate::modded::aircraft::present() {
        global.extend(crate::modded::aircraft::messages::SERVERBOUND.map(str::to_owned));
    }
    let mut connection: Vec<String> = Vec::new();
    for loaded in slots.iter().flatten() {
        let own = loaded.connection_channels();
        for channel in loaded.channels() {
            let list = if own.contains(&channel) { &mut connection } else { &mut global };
            if !list.contains(&channel) {
                list.push(channel);
            }
        }
    }
    connection.retain(|channel| !global.contains(channel));
    let _ = CHANNELS.set(registered_order(&global, &connection));
    let mut channels: Vec<String> = global.into_iter().chain(connection).collect();
    channels.sort();
    calcite_protocol::custom_payload::keep_channels(channels);
    if !ids.is_empty() {
        log::info(&format!("Loaded {} mod{}: {}", ids.len(), if ids.len() == 1 { "" } else { "s" }, ids.join(", ")));
    }
    let written = vec![None; slots.len()];
    *lock() = Some(Host { slots, ids, listening, written });
    LISTENING.store(mask, Ordering::Release);
}

fn lock() -> MutexGuard<'static, Option<Host>> {
    HOST.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn bit(kind: Kind) -> u32 {
    1 << Kind::ALL.iter().position(|&known| known == kind).unwrap_or(0)
}

/// Whether any mod listens for `kind`: cheap enough to ask on every packet.
pub fn listens(kind: Kind) -> bool {
    LISTENING.load(Ordering::Acquire) & bit(kind) != 0
}

pub fn installed() -> bool {
    lock().as_ref().is_some_and(|host| !host.ids.is_empty())
}

/// The commands the mods registered, with the index of the mod each belongs to.
pub fn commands() -> &'static [(usize, CommandSpec)] {
    COMMANDS.get().map_or(&[], Vec::as_slice)
}

/// The custom payload channels the mods receive on.
/// The order `minecraft:register` lists the channels in, as Fabric API builds it: the global receivers go into
/// `GlobalReceiverRegistry`'s `HashMap` in the order the mods register them, are copied in that map's order into the
/// connection's own `HashMap`, which then takes the receivers registered at `INIT`, and `getReceivableChannels` copies
/// that map's keys into a `HashSet`.
fn registered_order(global: &[String], connection: &[String]) -> Vec<String> {
    fn hash(channel: &str) -> i32 {
        let (namespace, path) = channel.split_once(':').unwrap_or(("minecraft", channel));
        calcite_java::string_hash(namespace).wrapping_mul(31).wrapping_add(calcite_java::string_hash(path))
    }
    let in_order = |channels: &[String], order: Vec<usize>| -> Vec<String> { order.into_iter().map(|index| channels[index].clone()).collect() };
    let hashes = |channels: &[String]| -> Vec<i32> { channels.iter().map(|channel| hash(channel)).collect() };
    let registry = in_order(global, calcite_java::hash_map_order(&hashes(global)));
    let handlers: Vec<String> = registry.into_iter().chain(connection.iter().cloned()).collect();
    let handlers = in_order(&handlers, calcite_java::hash_map_order(&hashes(&handlers)));
    let capacity = calcite_java::collection_set_capacity(handlers.len());
    in_order(&handlers, calcite_java::hash_map_order_in(&hashes(&handlers), capacity))
}

/// The mods' channels, in the order `minecraft:register` lists them.
pub fn channels() -> &'static [String] {
    CHANNELS.get().map_or(&[], Vec::as_slice)
}

pub fn permissions() -> Option<&'static Permissions> {
    PERMISSIONS.get()
}

pub fn mod_id(index: usize) -> Option<&'static str> {
    lock().as_ref().and_then(|host| host.ids.get(index).copied())
}

/// Runs `visit` on each mod that listens for `kind`, in load order, until one gives an answer.
pub fn each<R>(kind: Kind, what: &str, mut visit: impl FnMut(&mut dyn Loaded) -> Option<R>) -> Option<R> {
    if !listens(kind) {
        return None;
    }
    let index = Kind::ALL.iter().position(|&known| known == kind).unwrap_or(0);
    let order = lock().as_ref().map(|host| host.listening[index].clone()).unwrap_or_default();
    for slot in order {
        if let Some(answer) = with_mod(slot, what, &mut visit).flatten() {
            return Some(answer);
        }
    }
    None
}

/// Runs `visit` on every mod, as for saving.
pub fn every(what: &str, mut visit: impl FnMut(usize, &mut dyn Loaded)) {
    let count = lock().as_ref().map_or(0, |host| host.slots.len());
    for slot in 0..count {
        with_mod(slot, what, |loaded| visit(slot, loaded));
    }
}

/// Runs `visit` on one mod, taken out of its slot meanwhile. `None` when the mod is busy further up the stack, or when it
/// panicked: a mod's panic is logged and the server goes on.
pub fn with_mod<R>(slot: usize, what: &str, visit: impl FnOnce(&mut dyn Loaded) -> R) -> Option<R> {
    let (mut loaded, id) = {
        let mut host = lock();
        let host = host.as_mut()?;
        (host.slots.get_mut(slot)?.take()?, host.ids[slot])
    };
    let result = panic::catch_unwind(AssertUnwindSafe(|| visit(loaded.as_mut())));
    if let Some(host) = lock().as_mut() {
        host.slots[slot] = Some(loaded);
    }
    match result {
        Ok(answer) => Some(answer),
        Err(payload) if payload.is::<Escaped>() || payload.is::<Relayed>() => panic::resume_unwind(payload),
        Err(payload) => {
            log::error(&format!("The mod {id} failed while {what}: {}", panic_text(payload.as_ref())));
            None
        }
    }
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".to_owned())
}

/// Queues an event for the game to hand to the mods when it can.
pub fn defer(event: Deferred) {
    if installed() {
        DEFERRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(event);
    }
}

pub fn take_deferred() -> Vec<Deferred> {
    let mut deferred = DEFERRED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if deferred.is_empty() { Vec::new() } else { std::mem::take(&mut *deferred) }
}

fn saved_file(folder: &Path, id: &str) -> PathBuf {
    folder.join(format!("{id}.{SAVED_EXTENSION}"))
}

/// Reads each mod's saved data from `folder`. A file that cannot be read is moved aside, so the next save does not
/// overwrite it.
pub fn load_saved(folder: &Path) {
    every("loading its saved data", |slot, loaded| {
        if !loaded.has_saved_data() {
            return;
        }
        let path = saved_file(folder, loaded.id());
        let text = match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                log::error(&format!("Cannot read {}: {error}", path.display()));
                None
            }
        };
        if let Err(error) = loaded.load_saved(text.as_deref()) {
            let aside = path.with_extension(format!("{SAVED_EXTENSION}.unreadable"));
            log::error(&format!("The saved data of the mod {} is not valid, so it starts empty and the file moves to {}: {error}", loaded.id(), aside.display()));
            if let Err(error) = fs::rename(&path, &aside) {
                log::error(&format!("Cannot move {} aside: {error}", path.display()));
            }
            return;
        }
        if let Some(host) = lock().as_mut() {
            host.written[slot] = text;
        }
    });
    LOADED.store(true, Ordering::Release);
}

/// Writes the saved data of every mod whose data changed since it was last read or written.
pub fn save(folder: &Path) {
    if !LOADED.load(Ordering::Acquire) {
        return;
    }
    let mut changed: Vec<(usize, &'static str, String)> = Vec::new();
    every("saving its data", |slot, loaded| match loaded.save() {
        Some(Ok(json)) => changed.push((slot, loaded.id(), json)),
        Some(Err(error)) => log::error(&format!("Cannot save the data of the mod {}: {error}", loaded.id())),
        None => {}
    });
    let mut host = lock();
    let Some(host) = host.as_mut() else {
        return;
    };
    for (slot, id, json) in changed {
        if host.written[slot].as_ref() == Some(&json) {
            continue;
        }
        let path = saved_file(folder, id);
        match write_atomically(&path, &json) {
            Ok(()) => host.written[slot] = Some(json),
            Err(error) => log::error(&format!("Cannot write {}: {error}", path.display())),
        }
    }
}

fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let staged = path.with_extension(format!("{SAVED_EXTENSION}.tmp"));
    fs::write(&staged, text)?;
    fs::rename(&staged, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::{Mod, Registrar};

    #[derive(Default)]
    struct Notes {
        lines: Vec<String>,
    }

    impl Mod for Notes {
        fn id(&self) -> &'static str {
            "notes"
        }

        fn init(&mut self, registrar: &mut Registrar<Notes>) {
            registrar.saved_data(|notes| &mut notes.lines);
            registrar.on_end_server_tick(|_, _| panic!("broken on purpose"));
        }
    }

    #[test]
    fn saved_data_is_written_when_it_changes_and_panics_are_contained() {
        install_mods(vec![calcite_mod_api::load(Notes::default())]);
        assert!(listens(Kind::EndTick));
        assert!(!listens(Kind::Chat));
        let answered: Option<()> = each(Kind::EndTick, "ticking", |_| None);
        assert_eq!(answered, None);
        let world = std::env::temp_dir().join(format!("calcite-mods-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&world);
        load_saved(&world);
        save(&world);
        let file = saved_file(&world, "notes");
        assert_eq!(fs::read_to_string(&file).unwrap(), "[]");
        fs::write(&file, "[\"a\"").unwrap();
        load_saved(&world);
        assert!(!file.exists());
        assert!(file.with_extension("json.unreadable").exists());
        let _ = fs::remove_dir_all(&world);
    }

    #[test]
    fn examples_load_only_when_asked_for() {
        let plain = Choice { disabled: Vec::new(), enabled: Vec::new(), only: None };
        assert!(plain.wants("homes"));
        assert!(!plain.wants("welcome") && !plain.wants("claims"));
        let enabled = Choice { disabled: Vec::new(), enabled: vec!["welcome".to_owned()], only: None };
        assert!(enabled.wants("welcome") && !enabled.wants("claims"));
        let only = Choice { disabled: Vec::new(), enabled: Vec::new(), only: Some(vec!["claims".to_owned()]) };
        assert!(only.wants("claims") && !only.wants("homes"));
        let disabled = Choice { disabled: vec!["homes".to_owned()], enabled: Vec::new(), only: None };
        assert!(!disabled.wants("homes"));
    }
}
