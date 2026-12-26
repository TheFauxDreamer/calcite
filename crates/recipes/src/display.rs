use calcite_data::{CraftedStack, entry_id};
use calcite_items::{Value, write_trim_pattern};
use calcite_protocol::{write_utf, write_varint};

use crate::parts::Source;

const MAX_STRING: usize = 32767;

#[derive(Clone)]
pub enum Slot {
    Empty,
    AnyFuel,
    WithAnyPotion(Box<Slot>),
    OnlyWithComponent(Box<Slot>, u32),
    Item(u32),
    Stack(CraftedStack),
    Tag(Source),
    Dyed(Box<Slot>, Box<Slot>),
    SmithingTrim(Box<Slot>, Box<Slot>, Value),
    Composite(Vec<Slot>),
}

pub enum Display {
    Shapeless {
        ingredients: Vec<Slot>,
        result: Slot,
    },
    Shaped {
        width: usize,
        height: usize,
        ingredients: Vec<Slot>,
        result: Slot,
    },
    Furnace {
        ingredient: Slot,
        fuel: Slot,
        result: Slot,
        station: Slot,
        duration: i32,
        experience: f32,
    },
    Stonecutter {
        input: Slot,
        result: Slot,
    },
    Smithing {
        template: Slot,
        base: Slot,
        addition: Slot,
        result: Slot,
    },
}

pub fn station(name: &str) -> Slot {
    Slot::Item(entry_id("minecraft:item", name).expect("stations are vanilla items"))
}

fn id(registry: &str, name: &str) -> i32 {
    entry_id(registry, &format!("minecraft:{name}")).expect("display types are vanilla's") as i32
}

pub fn holder_set(out: &mut Vec<u8>, ingredient: &Source) {
    match &ingredient.tag {
        Some(tag) => {
            write_varint(out, 0);
            write_utf(out, tag, MAX_STRING).expect("tag names fit a string");
        }
        None => {
            write_varint(out, ingredient.items.len() as i32 + 1);
            for &item in ingredient.items.iter() {
                write_varint(out, item as i32);
            }
        }
    }
}

pub fn stack(out: &mut Vec<u8>, stack: &CraftedStack) {
    write_varint(out, stack.item as i32);
    write_varint(out, stack.count);
    out.extend_from_slice(&stack.patch);
}

fn slot_name(display: &Slot) -> &'static str {
    match display {
        Slot::Empty => "empty",
        Slot::AnyFuel => "any_fuel",
        Slot::WithAnyPotion(_) => "with_any_potion",
        Slot::OnlyWithComponent(..) => "only_with_component",
        Slot::Item(_) => "item",
        Slot::Stack(_) => "item_stack",
        Slot::Tag(_) => "tag",
        Slot::Dyed(..) => "dyed",
        Slot::SmithingTrim(..) => "smithing_trim",
        Slot::Composite(_) => "composite",
    }
}

pub fn slot(out: &mut Vec<u8>, display: &Slot) {
    write_varint(out, id("minecraft:slot_display", slot_name(display)));
    match display {
        Slot::Empty | Slot::AnyFuel => {}
        Slot::WithAnyPotion(contents) => slot(out, contents),
        Slot::OnlyWithComponent(source, component) => {
            slot(out, source);
            write_varint(out, *component as i32);
        }
        Slot::Item(item) => write_varint(out, *item as i32),
        Slot::Stack(contents) => stack(out, contents),
        Slot::Tag(ingredient) => holder_set(out, ingredient),
        Slot::Dyed(dye, target) => {
            slot(out, dye);
            slot(out, target);
        }
        Slot::SmithingTrim(base, material, pattern) => {
            slot(out, base);
            slot(out, material);
            write_trim_pattern(pattern, out);
        }
        Slot::Composite(contents) => slot_list(out, contents),
    }
}

fn slot_list(out: &mut Vec<u8>, displays: &[Slot]) {
    write_varint(out, displays.len() as i32);
    for display in displays {
        slot(out, display);
    }
}

pub fn display(out: &mut Vec<u8>, display: &Display) {
    let table = station("minecraft:crafting_table");
    let kind = |out: &mut Vec<u8>, name: &str| write_varint(out, id("minecraft:recipe_display", name));
    match display {
        Display::Shapeless { ingredients, result } => {
            kind(out, "crafting_shapeless");
            slot_list(out, ingredients);
            [result, &table].into_iter().for_each(|part| slot(out, part));
        }
        Display::Shaped { width, height, ingredients, result } => {
            kind(out, "crafting_shaped");
            write_varint(out, *width as i32);
            write_varint(out, *height as i32);
            slot_list(out, ingredients);
            [result, &table].into_iter().for_each(|part| slot(out, part));
        }
        Display::Furnace { ingredient, fuel, result, station, duration, experience } => {
            kind(out, "furnace");
            [ingredient, fuel, result, station].into_iter().for_each(|part| slot(out, part));
            write_varint(out, *duration);
            out.extend_from_slice(&experience.to_be_bytes());
        }
        Display::Stonecutter { input, result } => {
            kind(out, "stonecutter");
            [input, result, &station("minecraft:stonecutter")].into_iter().for_each(|part| slot(out, part));
        }
        Display::Smithing { template, base, addition, result } => {
            kind(out, "smithing");
            [template, base, addition, result, &station("minecraft:smithing_table")].into_iter().for_each(|part| slot(out, part));
        }
    }
}
