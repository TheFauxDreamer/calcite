//! `SunAltarWhitelist`: who may use the Aether's Sun Altars, in `config/aether/sun_altar_whitelist.json`.

use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use calcite_java::uuid::uuid_to_string;

use super::stored::{self, StoredList};
use super::{name_and_id_of, parse_whitelisted, save, warn_unloaded};
use crate::messages::Profile;

const FILE: &str = "config/aether/sun_altar_whitelist.json";
const WHAT: &str = "Sun Altar whitelist";

static LIST: LazyLock<Mutex<StoredList<Profile>>> = LazyLock::new(|| {
    let path = Path::new(FILE);
    if let Some(folder) = path.parent()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        crate::log::warn(&format!("Couldn't create {}: {error}", folder.display()));
    }
    let (list, error) = stored::load(path, parse_whitelisted);
    warn_unloaded(WHAT, error);
    save(&list, WHAT);
    Mutex::new(list)
});

fn list() -> MutexGuard<'static, StoredList<Profile>> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Loads the list, and writes it back as the mod does when it starts.
pub fn load() {
    drop(list());
}

pub fn reload() {
    warn_unloaded(WHAT, stored::reload(&mut list(), parse_whitelisted));
}

pub fn names() -> Vec<String> {
    list().entries().into_iter().map(|(_, user)| user.name.clone()).collect()
}

pub fn contains(id: u128) -> bool {
    list().contains(&uuid_to_string(id))
}

pub fn add(user: &Profile) -> bool {
    let key = uuid_to_string(user.id);
    let mut list = list();
    if list.contains(&key) {
        return false;
    }
    list.add(key, name_and_id_of(user));
    true
}

pub fn remove(user: &Profile) -> bool {
    list().remove(&uuid_to_string(user.id))
}
