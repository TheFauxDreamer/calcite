//! Friends & Foes' beekeeper areas in villages (`FriendsAndFoesStructurePoolElements.init` on `SERVER_STARTING`, with
//! `StructurePoolHelper.addLegacyElementToPool`).
//!
//! F&F adds a legacy single pool element, rigid and with no processors, to the plains house pool, and to the savanna
//! and taiga house pools when their beehives are on. It goes at the end of the pool, `weight` times in its templates,
//! which is what an entry of that weight at the end of the pool's elements gives here.

use calcite_registries::LoadedRegistry;
use calcite_registries::value::Value;

use super::config::config;

const TEMPLATE_POOLS: &str = "minecraft:worldgen/template_pool";
/// `minecraft:legacy_single_pool_element`, as a case of `codecs::pools::POOL_ELEMENT`.
const LEGACY_SINGLE: u16 = 2;
const RIGID: &str = "rigid";

/// Adds the beekeeper areas to the loaded template pools, if the config asks for them.
pub fn modify(world: &mut [LoadedRegistry]) {
    let config = config();
    if !config.generate_beekeeper_area_structure_in_villages {
        return;
    }
    let Some(pools) = world.iter_mut().find(|registry| registry.data.name == TEMPLATE_POOLS) else {
        return;
    };
    let areas = [
        (true, "minecraft:village/plains/houses", "friendsandfoes:village/plains/houses/plains_beekeeper_area"),
        (config.enable_acacia_beehive, "minecraft:village/savanna/houses", "friendsandfoes:village/savanna/houses/savanna_beekeeper_area"),
        (config.enable_spruce_beehive, "minecraft:village/taiga/houses", "friendsandfoes:village/taiga/houses/taiga_beekeeper_area"),
    ];
    for (enabled, pool, template) in areas {
        if !enabled {
            continue;
        }
        if let Some(entry) = pools.entries.iter_mut().find(|entry| entry.id == pool) {
            add_legacy_element(&mut entry.value, template, config.beekeeper_area_structure_weight);
        }
    }
}

fn add_legacy_element(pool: &mut Value, template: &str, weight: i32) {
    let Value::Record(fields) = pool else {
        panic!("a template pool decodes to a record");
    };
    let Some(Value::List(elements)) = fields[1].as_mut() else {
        panic!("a template pool's elements decode to a list");
    };
    let no_processors = Value::Inline(Box::new(Value::List(Vec::new())));
    let element = Value::Record(vec![Some(Value::String(template.to_owned())), Some(no_processors), Some(Value::String(RIGID.to_owned())), None, None]);
    elements.push(Value::Record(vec![Some(Value::Case(LEGACY_SINGLE, Box::new(element))), Some(Value::Int(weight))]));
}
