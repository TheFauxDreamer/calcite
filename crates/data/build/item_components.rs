use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use calcite_nbt::{Compound, Tag, write_any};

use crate::read_json;
use crate::wire::registry_ids;

pub fn generate(
    reports: &Path,
    registries: &Map<String, Value>,
    out_dir: &Path,
    out: &mut String,
) -> PathBuf {
    let dir = reports.join("minecraft/components/item");
    let mut items: Vec<(String, u32)> = registry_ids(registries, "minecraft:item")
        .into_iter()
        .collect();
    items.sort_by_key(|(_, id)| *id);
    let mut bytes = Vec::new();
    let mut ranges = Vec::new();
    for (index, (name, id)) in items.iter().enumerate() {
        assert_eq!(*id as usize, index, "item ids are contiguous");
        // Items from mods, in a modpack build, are reported under their own namespace.
        let (namespace, path) = name.split_once(':').unwrap_or_else(|| panic!("{name} has no namespace"));
        let file = read_json(&reports.join(namespace).join("components/item").join(format!("{path}.json")));
        let components = file
            .get("components")
            .unwrap_or_else(|| panic!("{name} has no components report"));
        let start = bytes.len();
        write_any(Some(&tag(components)), &mut bytes);
        ranges.push((start as u32, bytes.len() as u32));
    }
    fs::write(out_dir.join("item_components.bin"), &bytes).expect("OUT_DIR is writable");
    writeln!(
        out,
        "pub static ITEM_COMPONENT_RANGES: [(u32, u32); {}] = {ranges:?};",
        ranges.len()
    )
    .unwrap();
    writeln!(
        out,
        "pub static ITEM_COMPONENT_BYTES: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/item_components.bin\"));"
    )
    .unwrap();
    dir
}

fn tag(value: &Value) -> Tag {
    match value {
        Value::Bool(flag) => Tag::Byte(i8::from(*flag)),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => match i32::try_from(whole) {
                Ok(int) => Tag::Int(int),
                Err(_) => Tag::Long(whole),
            },
            None => Tag::Double(number.as_f64().expect("JSON numbers are finite")),
        },
        Value::String(text) => Tag::String(text.clone()),
        Value::Array(list) => Tag::List(list.iter().map(tag).collect()),
        Value::Object(fields) => {
            let mut compound = Compound::new();
            for (key, field) in fields {
                compound.insert(key.clone(), tag(field));
            }
            Tag::Compound(compound)
        }
        Value::Null => panic!("component reports have no nulls"),
    }
}
