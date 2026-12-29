//! `config/betterend/portals.json` (`EndPortals`), read once at startup: which item opens an eternal portal in the End to
//! which dimension. A portal block remembers the row it was opened with.

use std::path::Path;
use std::sync::OnceLock;

use calcite_java::json::{JsonElement, parse_lenient};

use crate::modded::wunder_config::{int_of, pretty};
use crate::world::World;
use crate::world::portal_kind::OVERWORLD;

const FILE: &str = "config/betterend/portals.json";
const PORTALS: &str = "portals";
const DIMENSION: &str = "dimension";
const ITEM: &str = "item";
const COLORS: [&str; 3] = ["colorRed", "colorGreen", "colorBlue"];
const WHITE: i32 = 255;
const ETERNAL_CRYSTAL: &str = "betterend:eternal_crystal";

#[derive(Clone, Debug, PartialEq)]
pub struct EndPortal {
    pub dimension: String,
    pub item: String,
}

static ROWS: OnceLock<Vec<EndPortal>> = OnceLock::new();

fn default_row() -> EndPortal {
    EndPortal { dimension: OVERWORLD.to_owned(), item: ETERNAL_CRYSTAL.to_owned() }
}

fn rows() -> &'static [EndPortal] {
    ROWS.get_or_init(|| vec![default_row()])
}

fn text(value: &str) -> JsonElement {
    JsonElement::String(value.to_owned())
}

fn default_file() -> JsonElement {
    let row = default_row();
    let mut members = vec![(DIMENSION.to_owned(), text(&row.dimension)), (ITEM.to_owned(), text(&row.item))];
    members.extend(COLORS.map(|color| (color.to_owned(), JsonElement::Number(WHITE.to_string()))));
    JsonElement::Object(vec![(PORTALS.to_owned(), JsonElement::Array(vec![JsonElement::Object(members)]))])
}

fn read_row(row: &JsonElement) -> EndPortal {
    let name = |key: &str, default: &str| {
        let written = match row.get(key) {
            Some(JsonElement::String(written)) => written.as_str(),
            _ => default,
        };
        if written.contains(':') { written.to_owned() } else { format!("minecraft:{written}") }
    };
    // Only clients use the colours, from their own file.
    COLORS.iter().filter_map(|color| row.get(color)).filter(|color| int_of(color).is_none()).for_each(|color| {
        crate::log::warn(&format!("{FILE}: {color} is no colour"));
    });
    EndPortal { dimension: name(DIMENSION, OVERWORLD), item: name(ITEM, ETERNAL_CRYSTAL) }
}

fn read(root: &Path) -> Option<Vec<EndPortal>> {
    let written = std::fs::read_to_string(root.join(FILE)).ok()?;
    match parse_lenient(&written).ok()?.get(PORTALS)? {
        JsonElement::Array(rows) if !rows.is_empty() => Some(rows.iter().map(read_row).collect()),
        _ => None,
    }
}

/// `EndPortals.loadPortals`, under the server folder: a file without portals is written anew.
pub fn load(root: &Path) {
    let read = read(root).unwrap_or_else(|| {
        let path = root.join(FILE);
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, pretty(&default_file())));
        if let Err(error) = written {
            crate::log::error(&format!("Unable to store Config File at '{}': {error}", path.display()));
        }
        vec![default_row()]
    });
    ROWS.set(read).expect("the settings are read once, before anything uses them");
}

/// `EndPortals.isAvailableItem`.
pub fn opens_portals(item: &str) -> bool {
    rows().iter().any(|row| row.item == item)
}

/// `EndPortals.getPortalIdByItem`.
pub fn id_by_item(item: &str) -> usize {
    rows().iter().position(|row| row.item == item).unwrap_or(0)
}

/// `EndPortals.getPortalIdByWorld`.
pub fn id_by_world(dimension: &str) -> usize {
    rows().iter().position(|row| row.dimension == dimension).unwrap_or(0)
}

/// `EndPortals.getWorld`.
pub fn level(world: &World, id: usize) -> usize {
    rows().get(id).and_then(|row| world.level_index(&row.dimension)).or_else(|| world.level_index(OVERWORLD)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_opens_the_overworld_with_an_eternal_crystal() {
        let root = std::env::temp_dir().join(format!("calcite-betterend-portals-{}", std::process::id()));
        assert_eq!(read(&root), None);
        let path = root.join(FILE);
        std::fs::create_dir_all(path.parent().expect("the file is in a folder")).expect("writable");
        let written = pretty(&default_file());
        std::fs::write(&path, &written).expect("writable");
        assert_eq!(read(&root), Some(vec![default_row()]));
        std::fs::remove_dir_all(&root).expect("removable");
        let modpack = calcite_vanilla::modpack_dir().and_then(|modpack| std::fs::read_to_string(modpack.join("server").join(FILE)).ok());
        if let Some(fabric) = modpack {
            assert_eq!(written, fabric);
        }
    }

    #[test]
    fn a_row_names_its_dimension_and_item() {
        let row = parse_lenient(r#"{"dimension": "the_nether", "item": "mod:key", "colorRed": 3}"#).expect("json");
        assert_eq!(read_row(&row), EndPortal { dimension: "minecraft:the_nether".to_owned(), item: "mod:key".to_owned() });
    }
}
