use calcite_codec::{self as codec, DataResult, Either, either};
use calcite_data::identifier as identifiers;
use calcite_nbt::Tag;

use super::{Context, decode};
use crate::registries;
use crate::schema::Schema;
use crate::value::Value;

const ITEMS: &str = "minecraft:item";
const AIR: &str = "minecraft:air";
const TAG_PREFIX: char = '#';

pub fn identifier(tag: &Tag) -> DataResult<'_, String> {
    codec::string(tag).flat_map(read)
}

fn read<'a>(text: String) -> DataResult<'a, String> {
    match identifiers::read(&text) {
        Ok(id) => DataResult::Success(id),
        Err(reason) => DataResult::error(move || format!("Not a valid resource location: {text} {reason}")),
    }
}

pub fn lookup_built_in<'a>(registry: &'static str, name: String) -> DataResult<'a, u32> {
    match registries::id_of(registry, &name) {
        Some(id) => DataResult::Success(id),
        None => DataResult::error(move || format!("Unknown registry key in ResourceKey[minecraft:root / {registry}]: {name}")),
    }
}

fn lookup_element<'a>(registry: &'static str, name: String) -> DataResult<'a, u32> {
    match registries::id_of(registry, &name) {
        Some(id) => DataResult::Success(id),
        None => DataResult::error(move || format!("Failed to get element {name} from registry {registry}")),
    }
}

pub fn item(tag: &Tag) -> DataResult<'_, Value> {
    identifier(tag).flat_map(|name| {
        let air = name == AIR;
        lookup_built_in(ITEMS, name).flat_map(move |id| {
            if air {
                DataResult::fixed("Item must not be minecraft:air")
            } else {
                DataResult::Success(Value::Reference(id))
            }
        })
    })
}

pub fn reference<'a>(registry: &'static str, tag: &'a Tag) -> DataResult<'a, Value> {
    let built_in = calcite_data::registry(registry).is_some();
    identifier(tag)
        .flat_map(move |name| {
            if built_in {
                lookup_built_in(registry, name)
            } else {
                lookup_element(registry, name)
            }
        })
        .map(Value::Reference)
}

pub fn holder<'a>(context: &dyn Context, registry: &'static str, inline: &Schema, tag: &'a Tag) -> DataResult<'a, Value> {
    match identifier(tag) {
        DataResult::Success(name) => lookup_element(registry, name).map(Value::Reference),
        DataResult::Error(..) => decode(context, inline, tag).map(|value| Value::Inline(Box::new(value))),
    }
}

pub fn holder_set<'a>(context: &dyn Context, registry: &'static str, tag: &'a Tag) -> DataResult<'a, Value> {
    let direct = || {
        either(codec::list(tag, |tag| set_element(registry, tag)), || set_element(registry, tag))
            .map(|entries| match entries {
                Either::Left(entries) => Value::List(entries),
                Either::Right(entry) => Value::List(vec![entry]),
            })
    };
    let unfilled = context.allows_unfilled_tags();
    either(tag_name(tag), direct).flat_map(move |set| match set {
        Either::Left(name) => {
            if unfilled || registries::tag_exists(registry, &name) {
                DataResult::Success(Value::Named(name))
            } else {
                DataResult::error(move || format!("Missing tag: '{name}' in '{registry}'"))
            }
        }
        Either::Right(entries) => DataResult::Success(entries),
    })
}

fn set_element<'a>(registry: &'static str, tag: &'a Tag) -> DataResult<'a, Value> {
    identifier(tag)
        .flat_map(move |name| lookup_element(registry, name))
        .map(Value::Reference)
}

fn tag_name(tag: &Tag) -> DataResult<'_, String> {
    codec::string(tag).flat_map(|text| match text.strip_prefix(TAG_PREFIX) {
        Some(name) => read(name.to_owned()),
        None => DataResult::fixed("Not a tag id"),
    })
}
