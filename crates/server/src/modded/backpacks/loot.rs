//! `FabricLootInjection`: one more pool in two of the game's chests, unless a data pack replaces the table.

use calcite_data::registry;
use calcite_loot::{EntryKind, IntProvider, LootEntry, LootFloat, LootPool, LootTable};

use super::config::{Weights, config};
use super::{ITEMS, TIERS};

const TABLES: &str = "minecraft:loot_table";
/// How the names of data packs in the world folder start: `LootTableSource.DATA_PACK` rather than a built-in table.
const WORLD_PACK: &str = "file/";
const QUALITIES: [i32; 3] = [0, 0, 2];

fn entry(kind: EntryKind, weight: i32, quality: i32) -> Option<LootEntry> {
    (weight > 0).then(|| LootEntry { kind, weight, quality, condition: None, modifier: Box::default() })
}

fn pool(weights: &Weights) -> LootPool {
    let items = registry(ITEMS);
    let backpacks = TIERS.iter().zip([weights.small, weights.medium, weights.big]).zip(QUALITIES).filter_map(|(((name, _), weight), quality)| {
        let item = u32::try_from(items?.id_of(name)?).ok()?;
        entry(EntryKind::Item(item), weight, quality)
    });
    LootPool {
        condition: None,
        modifier: Box::default(),
        rolls: IntProvider::Constant(1),
        bonus_rolls: LootFloat::Constant(0.0),
        entries: entry(EntryKind::Empty, weights.empty, 0).into_iter().chain(backpacks).collect(),
    }
}

/// Adds the backpacks to a table just read from `pack`, if it is one that has them.
pub fn extend(registry: &str, table: Option<&mut LootTable>, pack: &str) {
    let loot = &config().loot;
    if registry != TABLES || !super::present() || !loot.structure_loot || pack.starts_with(WORLD_PACK) {
        return;
    }
    let Some(table) = table else {
        return;
    };
    let weights = match &*table.name {
        "minecraft:chests/desert_pyramid" => &loot.desert_pyramid,
        "minecraft:chests/jungle_temple" => &loot.jungle_temple,
        _ => return,
    };
    table.pools = std::mem::take(&mut table.pools).into_vec().into_iter().chain([pool(weights)]).collect();
}
