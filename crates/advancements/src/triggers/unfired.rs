use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields};
use calcite_loot::decode::{LootDecoder, int_bounds, tool_test};

pub const NAMES: [&str; 66] = [
    "impossible", "player_killed_entity", "entity_killed_player", "enter_block", "inventory_changed", "recipe_unlocked",
    "player_hurt_entity", "entity_hurt_player", "enchanted_item", "filled_bucket", "brewed_potion", "construct_beacon",
    "used_ender_eye", "summoned_entity", "bred_animals", "location", "slept_in_bed", "cured_zombie_villager",
    "villager_trade", "item_durability_changed", "levitation", "changed_dimension", "tick", "tame_animal", "placed_block",
    "consume_item", "effects_changed", "used_totem", "nether_travel", "fishing_rod_hooked", "channeled_lightning",
    "shot_crossbow", "spear_mobs", "killed_by_arrow", "hero_of_the_village", "voluntary_exile", "slide_down_block",
    "bee_nest_destroyed", "target_hit", "item_used_on_block", "default_block_use", "any_block_use",
    "player_generates_container_loot", "thrown_item_picked_up_by_entity", "thrown_item_picked_up_by_player",
    "player_interacted_with_entity", "player_sheared_equipment", "started_riding", "lightning_strike", "using_item",
    "fall_from_height", "ride_entity_in_lava", "kill_mob_near_sculk_catalyst", "allay_drop_item_on_block",
    "avoid_vibration", "recipe_crafted", "crafter_recipe_crafted", "fall_after_explosion",
    // Friends & Foes', for a modpack build that has it.
    "friendsandfoes:tame_glare", "friendsandfoes:activate_zombie_horse_trap", "friendsandfoes:complete_hide_and_seek_game",
    // The Aether's.
    "aether:incubation_trigger", "aether:lore_entry",
    // Better End's.
    "betterend:portal_on", "betterend:portal_travel", "betterend:infusion_finished",
];

const UNFIRED: [&str; 0] = [];

const UNPORTED: &str = "Calcite has not ported";

struct Shape {
    conditions: &'static [&'static str],
    items: &'static [&'static str],
    bounds: &'static [&'static str],
}

const NONE: Shape = Shape { conditions: &[], items: &[], bounds: &[] };

pub fn static_name(name: &str) -> &'static str {
    NAMES.iter().copied().find(|known| *known == name).unwrap_or("trigger")
}

fn shape(name: &str) -> Shape {
    match name {
        "summoned_entity" | "tame_animal" => Shape { conditions: &["entity"], ..NONE },
        "villager_trade" => Shape { conditions: &["villager"], items: &["item"], ..NONE },
        _ => NONE,
    }
}

pub fn unfired<'a>(fields: &mut Fields<'a>, members: &'a Members, decoder: &LootDecoder, name: &'static str) -> Option<&'static str> {
    let shape = shape(name);
    for field in shape.conditions {
        validate_condition(fields, members, field, decoder);
    }
    for field in shape.items {
        validate(fields, json::optional_field(members, field, tool_test));
    }
    for field in shape.bounds {
        validate(fields, json::optional_field(members, field, int_bounds));
    }
    Some(name)
}

pub fn is_unfired(name: &str) -> bool {
    UNFIRED.contains(&name)
}

pub fn validate_condition<'a>(fields: &mut Fields<'a>, members: &'a Members, field: &str, decoder: &LootDecoder) {
    validate(fields, json::optional_field(members, field, |input| decoder.condition(input)));
}

fn validate<'a, T>(fields: &mut Fields<'a>, decoded: DataResult<'a, T>) {
    if let DataResult::Error(message, _) = decoded {
        let message = message.render();
        if !message.contains(UNPORTED) {
            fields.take::<()>(DataResult::error(move || message));
        }
    }
}
