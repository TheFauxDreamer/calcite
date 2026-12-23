use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use calcite_data::{RecipeData, recipes};
use calcite_protocol::play::{self, RecipeBookEntry};
use calcite_world::{SavedRecipeBook, SnapshotRecipeBook};

use crate::log;

pub struct RecipeBook {
    settings: [bool; 8],
    known: BTreeSet<Arc<str>>,
    highlight: BTreeSet<Arc<str>>,
}

impl RecipeBook {
    pub fn load(saved: Option<&SavedRecipeBook>) -> RecipeBook {
        let mut book = RecipeBook { settings: [false; 8], known: BTreeSet::new(), highlight: BTreeSet::new() };
        let Some(saved) = saved else {
            return book;
        };
        book.settings = saved.settings;
        let data = recipes();
        for (ids, set) in [(&saved.recipes, &mut book.known), (&saved.to_be_displayed, &mut book.highlight)] {
            for id in ids {
                match data.mapped_id_of(id) {
                    Some(recipe) => {
                        set.insert(data.recipe(recipe).name.clone());
                    }
                    None => log::error(&format!("Tried to load unrecognized recipe: ResourceKey[minecraft:recipe / {id}] removed now.")),
                }
            }
        }
        book
    }

    pub fn unlock<'a>(&mut self, data: &'a RecipeData, id: u16) -> Option<Vec<RecipeBookEntry<'a>>> {
        let definition = data.recipe(id);
        if self.known.contains(&definition.name) || definition.special {
            return None;
        }
        self.known.insert(definition.name.clone());
        self.highlight.insert(definition.name.clone());
        Some(
            definition
                .displays
                .clone()
                .map(|display| RecipeBookEntry {
                    display: data.display_entry(display),
                    notification: definition.show_notification,
                    highlight: true,
                })
                .collect(),
        )
    }

    pub fn learn(&mut self, name: &Arc<str>) -> bool {
        if self.known.contains(name) {
            return false;
        }
        self.known.insert(name.clone());
        self.highlight.insert(name.clone());
        true
    }

    pub fn set_book_setting(&mut self, book: u8, open: bool, filtering: bool) {
        let first = usize::from(book) * 2;
        self.settings[first] = open;
        self.settings[first + 1] = filtering;
    }

    pub fn remove_highlight(&mut self, name: &str) {
        self.highlight.remove(name);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.known.contains(name)
    }

    pub fn lock(&mut self, data: &RecipeData, id: u16) -> Option<Range<u32>> {
        let definition = data.recipe(id);
        if !self.known.remove(&definition.name) {
            return None;
        }
        self.highlight.remove(&definition.name);
        Some(definition.displays.clone())
    }

    pub fn snapshot(&self) -> SnapshotRecipeBook {
        let names = |set: &BTreeSet<Arc<str>>| set.iter().map(|name| name.to_string()).collect();
        SnapshotRecipeBook { settings: self.settings, recipes: names(&self.known), to_be_displayed: names(&self.highlight) }
    }

    pub fn initial_packets(&self) -> [Vec<u8>; 2] {
        let data = recipes();
        let entries: Vec<RecipeBookEntry> = self
            .known
            .iter()
            .filter_map(|name| data.id_of(name))
            .flat_map(|id| {
                let definition = data.recipe(id);
                definition.displays.clone().map(|display| RecipeBookEntry {
                    display: data.display_entry(display),
                    notification: false,
                    highlight: self.highlight.contains(&definition.name),
                })
            })
            .collect();
        [play::recipe_book_settings(self.settings), play::recipe_book_add(&entries, true)]
    }
}
