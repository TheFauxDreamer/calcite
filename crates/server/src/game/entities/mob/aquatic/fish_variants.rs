use calcite_data::entity_data_ids::{SALMON_DATA_TYPE, TROPICAL_FISH_DATA_ID_TYPE_VARIANT};
use calcite_items::{ItemStack, Stored, Value, component_id, decode_component};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::fish::{Fish, FishKind};
use crate::game::entities::data::SynchedData;

const SALMON_TYPE: &str = "type";
const SALMON_SIZE: &str = "minecraft:salmon/size";
const SALMON_SIZES: [(&str, f32, i32); 3] = [("small", 0.5, 30), ("medium", 1.0, 50), ("large", 1.5, 15)];
const MEDIUM: i32 = 1;
const TROPICAL_VARIANT: &str = "Variant";
const PATTERN: &str = "minecraft:tropical_fish/pattern";
const BASE_COLOR: &str = "minecraft:tropical_fish/base_color";
const PATTERN_COLOR: &str = "minecraft:tropical_fish/pattern_color";
const PATTERNS: [(&str, i32); 12] = [
    ("kob", 0),
    ("sunstreak", 256),
    ("snooper", 512),
    ("dasher", 768),
    ("brinely", 1024),
    ("spotty", 1280),
    ("flopper", 1),
    ("stripey", 257),
    ("glitter", 513),
    ("blockfish", 769),
    ("betty", 1025),
    ("clayfish", 1281),
];
const COMMON_VARIANTS: [(usize, i32, i32); 22] = [
    (7, 1, 7),
    (6, 7, 7),
    (6, 7, 11),
    (11, 0, 7),
    (1, 11, 7),
    (0, 1, 0),
    (5, 6, 3),
    (9, 10, 4),
    (11, 0, 14),
    (5, 0, 4),
    (8, 0, 7),
    (11, 0, 1),
    (3, 9, 6),
    (4, 5, 3),
    (10, 14, 0),
    (2, 7, 14),
    (9, 14, 0),
    (6, 0, 4),
    (0, 14, 0),
    (1, 7, 0),
    (3, 9, 4),
    (6, 4, 4),
];
const DYE_COUNT: i32 = 16;

type Replace = fn(&mut (usize, i32, i32), i32);
const COMMON_CHANCE: f32 = 0.9;

fn salmon_size(data: &SynchedData) -> usize {
    data.int(SALMON_DATA_TYPE).clamp(0, SALMON_SIZES.len() as i32 - 1) as usize
}

fn set_salmon_size(data: &mut SynchedData, size: i32) {
    data.set(SALMON_DATA_TYPE, EntityValue::Int(size));
}

pub fn salmon_scale(data: &SynchedData) -> f32 {
    SALMON_SIZES[salmon_size(data)].1
}

pub fn save_salmon(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(SALMON_TYPE, Tag::String(SALMON_SIZES[salmon_size(data)].0.to_owned()));
}

pub fn load_salmon(tag: &Compound, data: &mut SynchedData) {
    let size = tag.string(SALMON_TYPE).and_then(|name| SALMON_SIZES.iter().position(|(known, _, _)| *known == name));
    set_salmon_size(data, size.map_or(MEDIUM, |size| size as i32));
}

pub fn draw_salmon_size(data: &mut SynchedData, random: &mut impl RandomSource) {
    let total: i32 = SALMON_SIZES.iter().map(|(_, _, weight)| weight).sum();
    let mut selection = random.next_int_bounded(total);
    for (index, (_, _, weight)) in SALMON_SIZES.iter().enumerate() {
        selection -= weight;
        if selection < 0 {
            set_salmon_size(data, index as i32);
            return;
        }
    }
}

fn pattern_of(packed: i32) -> usize {
    PATTERNS.iter().position(|(_, id)| *id == packed & 0xFFFF).unwrap_or(0)
}

fn dye_of(id: i32) -> i32 {
    if (0..DYE_COUNT).contains(&id) { id } else { 0 }
}

fn pack(pattern: usize, base: i32, pattern_color: i32) -> i32 {
    PATTERNS[pattern].1 & 0xFFFF | (base & 0xFF) << 16 | (pattern_color & 0xFF) << 24
}

fn unpack(packed: i32) -> (usize, i32, i32) {
    (pattern_of(packed), dye_of(packed >> 16 & 0xFF), dye_of(packed >> 24 & 0xFF))
}

fn tropical_variant(data: &SynchedData) -> i32 {
    data.int(TROPICAL_FISH_DATA_ID_TYPE_VARIANT)
}

fn set_tropical_variant(data: &mut SynchedData, packed: i32) {
    data.set(TROPICAL_FISH_DATA_ID_TYPE_VARIANT, EntityValue::Int(packed));
}

fn normalized(packed: i32) -> i32 {
    let (pattern, base, pattern_color) = unpack(packed);
    pack(pattern, base, pattern_color)
}

pub fn save_tropical(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(TROPICAL_VARIANT, Tag::Int(normalized(tropical_variant(data))));
}

pub fn load_tropical(tag: &Compound, data: &mut SynchedData) {
    set_tropical_variant(data, normalized(tag.int(TROPICAL_VARIANT).unwrap_or(0)));
}

pub fn draw_tropical_variant(fish: &mut Fish, data: &mut SynchedData, grouped: Option<i32>, random: &mut impl RandomSource) -> Option<i32> {
    let (variant, shared) = match grouped {
        Some(variant) => (variant, Some(variant)),
        None if random.next_float() < COMMON_CHANCE => {
            let (pattern, base, pattern_color) = COMMON_VARIANTS[random.next_int_bounded(COMMON_VARIANTS.len() as i32) as usize];
            let variant = pack(pattern, base, pattern_color);
            (variant, Some(variant))
        }
        None => {
            fish.school = false;
            let pattern = random.next_int_bounded(PATTERNS.len() as i32) as usize;
            let base = random.next_int_bounded(DYE_COUNT);
            let pattern_color = random.next_int_bounded(DYE_COUNT);
            (pack(pattern, base, pattern_color), None)
        }
    };
    set_tropical_variant(data, variant);
    shared
}

fn named(component: &str, name: &str) -> Option<(u16, Value)> {
    let id = component_id(component)?;
    decode_component(&Stored, id, &Tag::String(name.to_owned())).into_result().ok().map(|value| (id, value))
}

pub fn implicit_components(fish: &Fish, data: &SynchedData) -> Vec<(u16, Value)> {
    match fish.kind {
        FishKind::Salmon => named(SALMON_SIZE, SALMON_SIZES[salmon_size(data)].0).into_iter().collect(),
        FishKind::TropicalFish => {
            let (pattern, base, pattern_color) = unpack(tropical_variant(data));
            let dye = |id: i32| calcite_data::dye_name(id as usize);
            [named(PATTERN, PATTERNS[pattern].0), dye(base).and_then(|name| named(BASE_COLOR, name)), dye(pattern_color).and_then(|name| named(PATTERN_COLOR, name))]
                .into_iter()
                .flatten()
                .collect()
        }
        FishKind::Cod | FishKind::Pufferfish | FishKind::Tadpole(_) | FishKind::EndFish | FishKind::Cubozoa => Vec::new(),
    }
}

fn enum_index(stack: &ItemStack, component: &str) -> Option<i32> {
    match stack.component(component) {
        Some(Value::Enum(index)) => Some(i32::from(*index)),
        _ => None,
    }
}

pub fn apply_components(fish: &Fish, data: &mut SynchedData, stack: &ItemStack) {
    match fish.kind {
        FishKind::Salmon => {
            if let Some(size) = enum_index(stack, SALMON_SIZE) {
                set_salmon_size(data, size);
            }
        }
        FishKind::TropicalFish => {
            let parts: [(&str, Replace); 3] = [
                (PATTERN, |parts, index| parts.0 = index as usize),
                (BASE_COLOR, |parts, color| parts.1 = color),
                (PATTERN_COLOR, |parts, color| parts.2 = color),
            ];
            for (component, replace) in parts {
                if let Some(index) = enum_index(stack, component) {
                    let mut unpacked = unpack(tropical_variant(data));
                    replace(&mut unpacked, index);
                    set_tropical_variant(data, pack(unpacked.0, unpacked.1, unpacked.2));
                }
            }
        }
        FishKind::Cod | FishKind::Pufferfish | FishKind::Tadpole(_) | FishKind::EndFish | FishKind::Cubozoa => {}
    }
}
