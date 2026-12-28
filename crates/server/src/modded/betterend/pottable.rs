//! WunderLib's pottable registries (`PottableSoilRegistry`, `PottablePlantRegistry`): what goes in Better End's flower
//! pots. Data packs fill them as the server starts, and a reload leaves them alone.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use calcite_data::{Block, identifier};
use serde_json::Value;

use crate::game::Resources;
use crate::log;
use crate::world::interaction::has_tag;

const SOILS: &str = "wunder/pottable_soil";
const PLANTS: &str = "wunder/pottable_plant";
const SUFFIX: &str = ".json";

#[derive(Default)]
struct Pottable {
    soils: HashSet<String>,
    /// Each plant, and the tag of the soils it takes when not every one will do.
    plants: HashMap<String, Option<String>>,
}

static POTTABLE: OnceLock<Pottable> = OnceLock::new();

pub fn is_soil(block: Block) -> bool {
    POTTABLE.get().is_some_and(|pottable| pottable.soils.contains(block.name()))
}

/// Whether the plant grows in a pot with the soil.
pub fn grows_on(plant: Block, soil: Block) -> bool {
    match POTTABLE.get().and_then(|pottable| pottable.plants.get(plant.name())) {
        Some(Some(soils)) => has_tag(soil.default_state(), soils),
        Some(None) => true,
        None => false,
    }
}

pub fn load(resources: &Resources, thread: &str) {
    let mut pottable = Pottable::default();
    for (block, _) in entries(resources, SOILS, thread) {
        pottable.soils.insert(block);
    }
    for (block, soils) in entries(resources, PLANTS, thread) {
        pottable.plants.entry(block).or_insert(soils);
    }
    let _ = POTTABLE.set(pottable);
}

fn entries(resources: &Resources, folder: &str, thread: &str) -> Vec<(String, Option<String>)> {
    let mut entries = Vec::new();
    for (location, resource) in resources.list(folder, SUFFIX, thread) {
        let parsed = resource.bytes().map_err(|error| error.to_string()).and_then(|bytes| parse(&String::from_utf8_lossy(&bytes)));
        match parsed {
            Ok(entry) => entries.push(entry),
            Err(error) => log::error_from(thread, &format!("Failed to parse {location} from pack: {error}")),
        }
    }
    entries
}

/// `PottablePlantImpl.CODEC` and `PottableSoilImpl.CODEC`.
fn parse(text: &str) -> Result<(String, Option<String>), String> {
    let json: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let read = |id: &str| identifier::read(id).map_err(|error| error.to_string());
    let block = json.get("block").and_then(Value::as_str).ok_or_else(|| format!("No key block in MapLike[{json}]"))?;
    let soils = json.get("valid_soils").and_then(Value::as_str).map(read).transpose()?;
    Ok((read(block)?, soils))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn reads_plants_with_and_without_their_soils() {
        assert_eq!(parse(r#"{"block":"betterend:aeridium"}"#), Ok(("betterend:aeridium".to_owned(), None)));
        assert_eq!(
            parse(r#"{"block":"allium","valid_soils":"betterend:survives_on/dirt"}"#),
            Ok(("minecraft:allium".to_owned(), Some("betterend:survives_on/dirt".to_owned())))
        );
        assert!(parse("{}").is_err());
    }
}
