//! Friends & Foes' `StrongholdGeneratorMixin`: a stronghold library may hold a tuff golem asleep with an enchanted book.
//! The structure draws where it stands; the book is drawn here, where enchanting is known.

use calcite_items::enchanting::{EnchantRandom, select_enchantments};
use calcite_items::{ItemStack, Patch, registry_tag};
use calcite_nbt::Tag;
use calcite_structures::place::{LIBRARY_TUFF_GOLEM_BOOK, LibraryRandom};

const ITEMS: &str = "minecraft:item";
const BOOK: &str = "minecraft:book";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const ENCHANTMENTS: &str = "minecraft:enchantment";
const IN_ENCHANTING_TABLE: &str = "minecraft:in_enchanting_table";
/// `enchantmentLevel`.
const BOOK_COST: i32 = 30;

/// Lets the structure place library golems, if the config has them.
pub fn install() {
    if super::config::config().generate_tuff_golem_in_stronghold {
        let _ = LIBRARY_TUFF_GOLEM_BOOK.set(library_book);
    }
}

struct Draws<'a>(&'a mut dyn LibraryRandom);

impl EnchantRandom for Draws<'_> {
    fn roll(&mut self, bound: i32) -> i32 {
        self.0.next_int_bounded(bound)
    }

    fn roll_float(&mut self) -> f32 {
        self.0.next_float()
    }
}

fn item(name: &str) -> Option<ItemStack> {
    let id = calcite_data::registry(ITEMS)?.id_of(name)? as u32;
    Some(ItemStack::new(id, 1, Patch::default()))
}

/// `getEnchantmentList` and `EnchantmentHelper.enchantItem`: the enchanting table's choice for a book at level 30,
/// then the choice again among those, on an enchanted book. With nothing chosen at first, a plain book.
fn library_book(random: &mut dyn LibraryRandom) -> Tag {
    let Some(book) = item(BOOK) else {
        return Tag::Compound(calcite_nbt::Compound::new());
    };
    let mut draws = Draws(random);
    let table = registry_tag(ENCHANTMENTS, IN_ENCHANTING_TABLE).unwrap_or_default();
    let first = select_enchantments(&mut draws, &book, BOOK_COST, &table);
    if first.is_empty() {
        return book.encode();
    }
    let source: Vec<u32> = first.iter().map(|&(enchantment, _)| enchantment).collect();
    let chosen = select_enchantments(&mut draws, &book, BOOK_COST, &source);
    let mut enchanted = item(ENCHANTED_BOOK).unwrap_or(book);
    for (enchantment, level) in chosen {
        enchanted.enchant(enchantment, level);
    }
    enchanted.encode()
}
