use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use calcite_data::game_rule_ids::PVP;
use calcite_java::OpenHashMap;
use calcite_loot::StoredNumber;
use calcite_nbt::{Compound, Tag};
use calcite_world::{COMMAND_STORAGE_FILE, ClockTicks, CommandStorage};

use super::saved_reads::{read_saved, report_invalid};
use crate::log::SERVER_THREAD;

type HeldScores = OpenHashMap<String, Vec<(String, i32)>>;

#[derive(Default)]
struct Roster {
    names: HashMap<u128, String>,
    truces: HashSet<String>,
}

#[derive(Clone, Default)]
pub struct ScoreMirror(Arc<Mutex<HeldScores>>, Arc<Mutex<HashMap<String, String>>>, Arc<Mutex<Roster>>);

pub fn damage_allowed(team: Option<(&str, bool)>, other: Option<&str>) -> bool {
    team.is_none_or(|(name, friendly_fire)| other != Some(name) || friendly_fire)
}

impl ScoreMirror {
    fn roster(&self) -> MutexGuard<'_, Roster> {
        self.2.lock().expect("no thread panics while it mirrors a roster")
    }

    pub fn name_player(&self, uuid: u128, name: &str) {
        self.roster().names.insert(uuid, name.to_owned());
    }

    pub fn forget_player(&self, uuid: u128) {
        self.roster().names.remove(&uuid);
    }

    pub fn online_name(&self, uuid: u128) -> Option<String> {
        self.roster().names.get(&uuid).cloned()
    }

    pub fn set_friendly_fire(&self, team: &str, allowed: bool) {
        let mut roster = self.roster();
        if allowed {
            roster.truces.remove(team);
        } else {
            roster.truces.insert(team.to_owned());
        }
    }

    pub fn teams_allow_damage(&self, source: u128, target: u128) -> bool {
        let team = self.entity_team(source);
        let other = self.entity_team(target);
        let friendly_fire = team.as_ref().is_none_or(|team| !self.roster().truces.contains(team));
        damage_allowed(team.as_deref().map(|team| (team, friendly_fire)), other.as_deref())
    }

    fn scores(&self) -> MutexGuard<'_, HeldScores> {
        self.0.lock().expect("no thread panics while it mirrors a score")
    }

    fn teams(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.1.lock().expect("no thread panics while it mirrors a team")
    }

    pub fn team(&self, holder: &str) -> Option<String> {
        self.teams().get(holder).cloned()
    }

    pub fn entity_team(&self, uuid: u128) -> Option<String> {
        let teams = self.teams();
        if teams.is_empty() {
            return None;
        }
        match self.roster().names.get(&uuid) {
            Some(name) => teams.get(name).cloned(),
            None => teams.get(&calcite_java::uuid::uuid_to_string(uuid)).cloned(),
        }
    }

    pub fn join_team(&self, holder: &str, team: &str) {
        self.teams().insert(holder.to_owned(), team.to_owned());
    }

    pub fn leave_team(&self, holder: &str) {
        self.teams().remove(holder);
    }

    pub fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        let scores = self.scores();
        scores.get(holder)?.iter().find(|(name, _)| name == objective).map(|(_, value)| *value)
    }

    pub fn set(&self, (holder, hash): (&str, i32), objective: &str, value: i32) {
        let mut scores = self.scores();
        let held = scores.get_or_insert_hashed(holder, hash, || (holder.to_owned(), Vec::new()));
        match held.iter_mut().find(|(name, _)| name == objective) {
            Some((_, known)) => *known = value,
            None => held.push((objective.to_owned(), value)),
        }
    }

    pub fn reset(&self, (holder, hash): (&str, i32), objective: &str) {
        let mut scores = self.scores();
        if let Some(held) = scores.get_mut_hashed(holder, hash) {
            held.retain(|(name, _)| name != objective);
            if held.is_empty() {
                scores.remove(holder);
            }
        }
    }

    pub fn reset_all(&self, holder: &str) {
        self.scores().remove(holder);
    }

    pub fn remove_objective(&self, objective: &str) {
        let mut scores = self.scores();
        scores.retain(|_, held| {
            held.retain(|(name, _)| name != objective);
            !held.is_empty()
        });
    }
}

impl super::World {
    pub fn player_can_harm_player(&self, attacker: u128, target: u128) -> bool {
        self.rules.boolean(PVP) && self.loot.scores.teams_allow_damage(attacker, target)
    }
}

#[derive(Clone)]
pub struct SharedStorage(Arc<Mutex<CommandStorage>>);

impl SharedStorage {
    pub fn new(folder: &Path) -> SharedStorage {
        SharedStorage(Arc::new(Mutex::new(CommandStorage::new(folder))))
    }

    pub fn lock(&self) -> MutexGuard<'_, CommandStorage> {
        self.0.lock().expect("no thread panics while it reads command storage")
    }

    pub fn load(&self, namespace: &str) {
        let mut storage = self.lock();
        if storage.was_read(namespace) {
            return;
        }
        let saved = read_saved(SERVER_THREAD, storage.folder(), namespace, COMMAND_STORAGE_FILE);
        if let Some(problem) = storage.load(namespace, saved.as_ref()) {
            report_invalid(SERVER_THREAD, namespace, COMMAND_STORAGE_FILE, &problem);
        }
    }

    fn with_tag<T>(&self, id: &str, read: impl FnOnce(&Tag) -> T) -> T {
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        self.load(namespace);
        let storage = self.lock();
        let empty = Tag::Compound(Compound::new());
        read(storage.get(namespace, path).unwrap_or(&empty))
    }

    pub fn tag(&self, id: &str) -> Tag {
        self.with_tag(id, Tag::clone)
    }

    pub fn number(&self, access: &StoredNumber) -> Option<Tag> {
        self.with_tag(&access.storage, |tag| crate::game::stored_number(tag, &access.path))
    }
}

#[derive(Clone)]
pub struct LootWorld {
    pub scores: ScoreMirror,
    pub storage: SharedStorage,
    pub clocks: ClockTicks,
    /// What rolled loot still has to do to the world.
    pub deeds: crate::modded::aether::loot::Deeds,
}
