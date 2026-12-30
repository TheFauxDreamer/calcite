mod announcement;
mod grant;
mod hurt;
mod interactions;
mod kills;
mod listener_maps;
mod listeners;
mod pending;
mod places;
mod player_condition;
mod progress;
mod triggers;
mod visibility;

use crate::outbox::Outbox;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use calcite_advancements::{AdvancementDefinition, AdvancementSet, Key, Trigger, advancements};
use calcite_data::recipes;
use calcite_loot::EntityParams;
use calcite_java::{JavaHash, JavaHashSet, hash_map_order_in};
use calcite_protocol::play;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::{AdvancementFile, ProgressSnapshot, SavedProgress, save_advancements};


use super::entity_data::EntityData;
use super::recipe_book::RecipeBook;
use super::vitals::Vitals;
use crate::game::send;
use crate::game::sounds::{LEVEL_UP, LEVEL_UP_PITCH, PlacedSound, sound_packet};
use crate::log;
use crate::world::Level;
use listener_maps::TriggerKind;
use places::Places;
use progress::Progress;

pub use announcement::{Announcer, Broadcast, advancement_name};
pub use hurt::Hurt;
pub use interactions::Interaction;
pub use kills::{KillingBlow, Killing};
pub use listeners::InventoryContents;
pub use triggers::Hooked;
pub use pending::PendingReward;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Advancement(u16, i32);

impl JavaHash for Advancement {
    fn java_hash(&self) -> i32 {
        self.1
    }
}

fn take_ordered(set: &mut JavaHashSet<Advancement>) -> Vec<u16> {
    set.drain().into_iter().map(|Advancement(id, _)| id).collect()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

pub struct Rewards<'a> {
    pub recipe_book: &'a mut RecipeBook,
    pub vitals: &'a mut Vitals,
    pub entity_data: &'a mut EntityData,
    pub age: u32,
    pub level: usize,
    pub position: [f64; 3],
    pub sound_seeds: &'a RefCell<LegacyRandom>,
    pub commands: &'a Outbox,
    pub announcer: Announcer<'a>,
    pub executing: bool,
    pub player: Option<EntityParams>,
    pub here: &'a Level,
}

impl Rewards<'_> {
    fn level_up(&mut self, volume: f32) {
        let seed = self.sound_seeds.borrow_mut().next_long();
        let packet = sound_packet(&LEVEL_UP, self.position, volume, LEVEL_UP_PITCH, seed);
        send(self.commands, packet.clone());
        self.announcer.to_others.push(Broadcast::Sound(PlacedSound { range: None, level: self.level, position: self.position, volume, packet }));
    }
}

#[derive(Default)]
struct Registered {
    inventory: Vec<Key>,
    location: Vec<Key>,
    places: Places,
    consume: Vec<Key>,
    fishing: Vec<Key>,
    crossbow: Vec<Key>,
    used_on_block: Vec<Key>,
    allay_dropped: Vec<Key>,
    placed_block: Vec<Key>,
    enter_block: Vec<Key>,
}

pub struct PlayerAdvancements {
    set: Arc<AdvancementSet>,
    progress: HashMap<u16, Progress>,
    loaded: Vec<u16>,
    visible: Vec<bool>,
    progress_changed: JavaHashSet<Advancement>,
    roots_to_update: JavaHashSet<Advancement>,
    first_packet: bool,
    registered: Registered,
    listener_maps: HashMap<TriggerKind, usize>,
    listeners_stale: bool,
    pending: Vec<PendingReward>,
    queued_functions: Vec<Box<str>>,
    deferred_flush: bool,
    selected_tab: Option<u16>,
}

impl PlayerAdvancements {
    pub fn load(file: Option<AdvancementFile>) -> PlayerAdvancements {
        let set = advancements();
        let mut loaded = PlayerAdvancements {
            visible: vec![false; set.len()],
            set,
            progress: HashMap::new(),
            loaded: Vec::new(),
            progress_changed: JavaHashSet::default(),
            roots_to_update: JavaHashSet::default(),
            first_packet: true,
            registered: Registered::default(),
            listener_maps: HashMap::new(),
            listeners_stale: false,
            pending: Vec::new(),
            queued_functions: Vec::new(),
            deferred_flush: false,
            selected_tab: None,
        };
        if let Some(file) = file {
            loaded.load_progress(&file);
        }
        loaded.open_listener_maps();
        loaded.register_listeners();
        loaded
    }

    fn definition(&self, advancement: u16) -> &AdvancementDefinition {
        self.set.get(advancement)
    }

    fn marked(&self, advancement: u16) -> Advancement {
        Advancement(advancement, self.definition(advancement).hash)
    }

    pub fn open_tab(&mut self, name: &str) -> Option<Vec<u8>> {
        let advancement = self.id_of(name)?;
        let definition = self.definition(advancement);
        let selected = (definition.parent.is_none() && definition.display.is_some()).then_some(advancement);
        let old = std::mem::replace(&mut self.selected_tab, selected);
        (old != selected).then(|| play::select_advancements_tab(selected.map(|tab| &*self.definition(tab).name)))
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.set.id_of(name)
    }

    pub fn refresh_listeners(&mut self) {
        if std::mem::take(&mut self.listeners_stale) {
            self.register_listeners();
        }
    }

    fn register_listeners(&mut self) {
        let all = &self.set.listeners;
        let location = self.registered(&all.location);
        self.registered = Registered {
            inventory: self.registered(&all.inventory_changed),
            places: Places::sort(&self.set, &location),
            location,
            consume: self.registered(&all.consume_item),
            fishing: self.registered(&all.fishing_rod_hooked),
            crossbow: self.registered(&all.shot_crossbow),
            used_on_block: self.registered(&all.item_used_on_block),
            allay_dropped: self.registered(&all.allay_drop_item_on_block),
            placed_block: self.registered(&all.placed_block),
            enter_block: self.registered(&all.enter_block),
        };
    }

    fn load_progress(&mut self, file: &AdvancementFile) {
        let mut saved_entries: Vec<&SavedProgress> = file.progress.iter().collect();
        saved_entries.sort_by_key(|saved| saved.criteria.iter().map(|(_, time)| *time).min().map_or((1, 0), |time| (0, time)));
        for saved in saved_entries {
            let Some(advancement) = self.set.id_of(&saved.id) else {
                log::warn(&format!(
                    "Ignored advancement '{}' in progress file {} - it doesn't exist anymore?",
                    saved.id,
                    file.path.display()
                ));
                continue;
            };
            let progress = Progress::loaded(self.definition(advancement), &saved.criteria);
            if self.progress.insert(advancement, progress).is_none() {
                self.loaded.push(advancement);
            }
            self.progress_changed.insert(self.marked(advancement));
            self.update_root(advancement);
        }
    }

    fn registered(&self, all: &[Key]) -> Vec<Key> {
        let registered: Vec<Key> = all.iter().copied().filter(|&key| self.listening(key)).collect();
        let Some(&first) = registered.first() else {
            return registered;
        };
        let capacity = self.listener_capacity(self.kind_of(first), registered.len());
        let hashes: Vec<i32> = registered.iter().map(|&key| self.set.key_hash(key)).collect();
        hash_map_order_in(&hashes, capacity).into_iter().map(|index| registered[index]).collect()
    }

    fn progress(&mut self, advancement: u16) -> &mut Progress {
        let set = &self.set;
        self.progress.entry(advancement).or_insert_with(|| Progress::fresh(set.get(advancement)))
    }

    pub fn is_done(&self, advancement: u16) -> bool {
        self.progress.get(&advancement).is_some_and(|progress| progress.is_done(self.definition(advancement)))
    }

    fn listening(&self, (advancement, criterion): Key) -> bool {
        match self.progress.get(&advancement) {
            Some(progress) => !progress.is_criterion_done(criterion) && !progress.is_done(self.definition(advancement)),
            None => true,
        }
    }

    fn matching(&self, keys: &[Key], rewards: &Rewards, matches: impl Fn(&Trigger) -> bool) -> Vec<Key> {
        keys.iter().copied().filter(|&key| self.listening(key) && matches(self.set.trigger(key)) && self.player_matches(key, rewards)).collect()
    }

    fn registered_matching(&self, all: &[Key], rewards: &Rewards, matches: impl Fn(&Trigger) -> bool) -> Vec<Key> {
        self.registered(all).into_iter().filter(|&key| matches(self.set.trigger(key)) && self.player_matches(key, rewards)).collect()
    }

    pub fn criterion_done(&self, advancement: u16, criterion: &str) -> Option<bool> {
        let index = self.definition(advancement).criteria.iter().position(|candidate| &*candidate.name == criterion)?;
        Some(self.progress.get(&advancement).is_some_and(|progress| progress.is_criterion_done(index)))
    }

    fn award_all(&mut self, matched: Vec<Key>, rewards: &mut Rewards) {
        for (advancement, criterion) in matched {
            self.award(advancement, criterion, rewards);
        }
    }

    fn award(&mut self, advancement: u16, criterion: usize, rewards: &mut Rewards) -> bool {
        let set = self.set.clone();
        let definition = set.get(advancement);
        let progress = self.progress(advancement);
        let was_done = progress.is_done(definition);
        let granted = progress.grant(criterion, now());
        if granted {
            let done = progress.is_done(definition);
            self.drop_empty_listener_maps(advancement);
            self.progress_changed.insert(self.marked(advancement));
            if !was_done && done {
                self.reward(advancement, rewards);
            }
        }
        if !was_done && self.is_done(advancement) {
            self.update_root(advancement);
        }
        granted
    }

    fn update_root(&mut self, advancement: u16) {
        let definition = self.definition(advancement);
        if definition.in_tree {
            let root = self.marked(definition.root);
            self.roots_to_update.insert(root);
        }
    }

    pub fn unlock_dropped_recipe(&mut self, name: &Arc<str>, rewards: &mut Rewards) {
        if rewards.recipe_book.learn(name) {
            self.recipe_unlocked(name, rewards);
        }
    }

    pub fn unlock_recipes(&mut self, unlocked: &[u16], rewards: &mut Rewards) -> usize {
        let data = recipes();
        let mut entries = Vec::new();
        for &recipe in unlocked {
            if let Some(added) = rewards.recipe_book.unlock(&data, recipe) {
                entries.extend(added);
                self.recipe_unlocked(&data.recipe(recipe).name, rewards);
            }
        }
        if !entries.is_empty() {
            send(rewards.commands, play::recipe_book_add(&entries, false));
        }
        entries.len()
    }

    pub fn save(&self, path: &Path) {
        let count = self.set.len() as u16;
        let rest = (0..count).filter(|advancement| !self.loaded.contains(advancement));
        let snapshots: Vec<ProgressSnapshot> = self
            .loaded
            .iter()
            .copied()
            .chain(rest)
            .filter_map(|advancement| {
                let progress = self.progress.get(&advancement)?;
                let definition = self.definition(advancement);
                let criteria = progress.obtained_criteria(definition);
                (!criteria.is_empty()).then(|| ProgressSnapshot { id: &definition.name, criteria, done: progress.is_done(definition) })
            })
            .collect();
        if let Err(error) = save_advancements(path, &snapshots) {
            log::error(&format!(
                "Couldn't save player advancements to {}
{error}",
                path.display()
            ));
        }
    }
}
