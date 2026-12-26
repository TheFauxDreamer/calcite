use calcite_data::registry;
use calcite_protocol::Reader;

const STAT_TYPES: &str = "minecraft:stat_type";
const CUSTOM_STATS: &str = "minecraft:custom_stat";
const CUSTOM: &str = "minecraft:custom";
const TICK_COUNTED: [&str; 6] = [
    "immersive_aircraft:time_in_aircraft",
    "minecraft:play_time",
    "minecraft:total_world_time",
    "minecraft:time_since_death",
    "minecraft:time_since_rest",
    "minecraft:sneak_time",
];

pub fn masked_stats(mut reader: Reader) -> String {
    let custom = registry(STAT_TYPES).and_then(|types| types.id_of(CUSTOM)).expect("the custom stat type exists");
    let names = registry(CUSTOM_STATS).expect("custom stats are a registry");
    let count = reader.varint().expect("stat count");
    let stats: Vec<String> = (0..count)
        .map(|_| {
            let kind = reader.varint().expect("stat type") as usize;
            let value = reader.varint().expect("stat value") as usize;
            let amount = reader.varint().expect("stat amount");
            let ticks = kind == custom && names.name_of(value).is_some_and(|name| TICK_COUNTED.contains(&name));
            let shown = if ticks { "ticks".to_owned() } else { amount.to_string() };
            format!("{kind}:{value}={shown}")
        })
        .collect();
    format!("award_stats {}", stats.join(" "))
}

pub fn sorted_rule_values(mut reader: Reader) -> String {
    let count = reader.varint().expect("rule count");
    let mut rules: Vec<String> = (0..count)
        .map(|_| {
            let name = reader.utf(32767).expect("rule name");
            let value = reader.utf(32767).expect("rule value");
            format!("{name}={value}")
        })
        .collect();
    rules.sort();
    format!("game_rule_values {}", rules.join(" "))
}
