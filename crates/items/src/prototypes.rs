use std::sync::OnceLock;

use calcite_data::{item_components, item_count};
use calcite_nbt::{Accounter, Compound, Tag, read_any};

use crate::patch;
use crate::registries;
use crate::decode::BuiltIn;
use crate::value::{Patch, Value};
use calcite_codec::DataResult;

const ITEMS: &str = "minecraft:item";

static PROTOTYPES: OnceLock<Vec<Patch>> = OnceLock::new();

pub fn check() -> Result<(), String> {
    if PROTOTYPES.get().is_none() {
        let _ = PROTOTYPES.set(decode_all()?);
    }
    Ok(())
}

pub fn prototype(item: u32) -> &'static Patch {
    &PROTOTYPES.get_or_init(|| decode_all().unwrap_or_else(|problem| panic!("{problem}")))
        [item as usize]
}

fn decode_all() -> Result<Vec<Patch>, String> {
    (0..item_count() as u32).map(decode_one).collect()
}

fn decode_one(item: u32) -> Result<Patch, String> {
    let name = registries::name_of(ITEMS, item);
    let tag = read_any(item_components(item), &mut Accounter::unlimited())
        .ok()
        .flatten()
        .ok_or_else(|| format!("the default components of {name} are not NBT"))?;
    if let DataResult::Success(Value::Patch(patch)) = patch::decode(&BuiltIn, &tag, true) {
        return Ok(patch);
    }
    let Tag::Compound(components) = &tag else {
        return Err(format!("the default components of {name} are not a compound"));
    };
    let failing = components
        .iter()
        .find(|(key, value)| {
            let mut single = Compound::new();
            single.insert((*key).to_owned(), (*value).clone());
            !patch::decode(&BuiltIn, &Tag::Compound(single), true).is_success()
        })
        .map_or("its components", |(key, _)| key);
    Err(format!("the default {failing} of {name} doesn't decode"))
}
