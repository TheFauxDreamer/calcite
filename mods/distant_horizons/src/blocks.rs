//! `BlockStateWrapper` and `BiomeWrapper`: what DH knows about each block state and biome, its serial strings, and
//! how it reads those strings back from stored LODs.

use std::collections::HashMap;

use calcite_mod_api::BlockStateInfo;

/// `LodUtil.BLOCK_FULLY_TRANSPARENT`.
pub const FULLY_TRANSPARENT: u8 = 0;
/// `LodUtil.BLOCK_FULLY_OPAQUE`.
pub const FULLY_OPAQUE: u8 = 16;
/// `BlockStateWrapper.AIR_STRING`.
pub const AIR_SERIAL: &str = "AIR";
/// `BiomeWrapper.EMPTY_BIOME_STRING`.
pub const EMPTY_BIOME_SERIAL: &str = "EMPTY";
/// `BiomeWrapper.PLAINS_RESOURCE_LOCATION_STRING`.
pub const PLAINS: &str = "minecraft:plains";

/// The wrapper id of `BlockStateWrapper.AIR`, which every air state and every unknown block becomes.
pub const AIR: u32 = 0;
/// The wrapper id of `BiomeWrapper.EMPTY_WRAPPER`.
pub const EMPTY_BIOME: u32 = 0;

/// `CommonColors.TEXTURE_TINT_COLORS`, in `DyeColor` order: what `StainedGlassBlock.getColor` and
/// `StainedGlassPaneBlock.getColor` answer.
const DYE_TINTS: [(&str, i32); 16] = [
    ("white", -393_218),
    ("orange", -425_955),
    ("magenta", -3_715_395),
    ("light_blue", -12_930_086),
    ("yellow", -75_715),
    ("lime", -8_337_633),
    ("pink", -816_214),
    ("gray", -12_103_854),
    ("light_gray", -6_447_721),
    ("cyan", -15_295_332),
    ("purple", -7_785_800),
    ("blue", -12_827_478),
    ("brown", -8_170_446),
    ("green", -10_585_066),
    ("red", -5_231_066),
    ("black", -14_869_215),
];

/// Java's `String.hashCode`.
pub fn java_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

/// `Objects.hash(text)`, which both wrappers use as their `hashCode`.
pub fn objects_hash(text: &str) -> i32 {
    31i32.wrapping_add(java_hash(text))
}

/// One `BlockStateWrapper`.
#[derive(Debug, Clone)]
pub struct BlockInfo {
    pub serial: String,
    pub hash: i32,
    pub air: bool,
    pub opacity: u8,
    pub solid: bool,
    pub liquid: bool,
    pub full_block: bool,
    pub light_emission: u8,
    pub beacon: bool,
    pub beacon_base: bool,
    /// `getBeaconTintColor`, as red, green and blue.
    pub beacon_tint: Option<[u8; 3]>,
    pub allows_beacon_beam: bool,
    /// The serial names a Big Globe block, which DH's light baking and chunk hashing pass over.
    pub big_globe: bool,
}

impl BlockInfo {
    fn air() -> BlockInfo {
        BlockInfo {
            serial: AIR_SERIAL.to_owned(),
            hash: objects_hash(AIR_SERIAL),
            air: true,
            opacity: FULLY_TRANSPARENT,
            solid: false,
            liquid: false,
            full_block: false,
            light_emission: 0,
            beacon: false,
            beacon_base: false,
            beacon_tint: None,
            allows_beacon_beam: true,
            big_globe: false,
        }
    }

    fn of(state: &BlockStateInfo) -> BlockInfo {
        let serial = serialize(state);
        let lower = serial.to_lowercase();
        let liquid = state.has_fluid;
        // `calculateOpacity`.
        let opacity = if liquid && !state.can_occlude {
            FULLY_TRANSPARENT + 1
        } else if state.propagates_skylight_down && !state.can_occlude {
            FULLY_TRANSPARENT
        } else {
            FULLY_OPAQUE
        };
        let beacon = lower.contains("minecraft:beacon");
        let beacon_tint = if beacon { None } else { tint(&state.block) };
        let allows_beacon_beam = if lower.contains("minecraft:bedrock") {
            true
        } else if lower.contains("minecraft:tinted_glass") {
            false
        } else if state.propagates_skylight_down || !state.can_occlude {
            true
        } else {
            opacity != FULLY_OPAQUE
        };
        let solid = state.has_collision;
        BlockInfo {
            hash: objects_hash(&serial),
            air: false,
            opacity,
            solid,
            liquid,
            full_block: state.full_block_shape && (solid || state.can_occlude || lower.contains("minecraft:powder_snow")),
            light_emission: state.light_emission,
            beacon,
            beacon_base: state.tags.iter().any(|tag| tag.rsplit(':').next().unwrap_or(tag).to_lowercase().contains("beacon_base_blocks")),
            beacon_tint,
            allows_beacon_beam,
            big_globe: serial.contains("bigglobe"),
            serial,
        }
    }
}

/// `BeaconBeamBlock.getColor` for the vanilla glass, as `ColorUtil.toColorObjRGB` keeps it.
fn tint(block: &str) -> Option<[u8; 3]> {
    let path = block.strip_prefix("minecraft:")?;
    let dye = path.strip_suffix("_stained_glass").or_else(|| path.strip_suffix("_stained_glass_pane"))?;
    let (_, color) = DYE_TINTS.iter().find(|(name, _)| *name == dye)?;
    Some([(color >> 16) as u8, (color >> 8) as u8, *color as u8])
}

/// Whether a property's value prints as its Java enum constant (`toString` not overridden, so `FLOOR` where the
/// saved name is `floor`). Checked against every block state of 26.4.1.
fn prints_constant_name(property: &str, value: &str) -> bool {
    match property {
        "attachment" | "copper_golem_pose" | "face" | "instrument" | "orientation" | "tilt" | "trial_spawner_state" | "vault_state" => true,
        "type" => matches!(value, "single" | "left" | "right"),
        "mode" => matches!(value, "save" | "load" | "corner" | "data" | "start" | "log" | "fail" | "accept"),
        _ => false,
    }
}

/// `serializeBlockStateProperties`: `{name:value}` for each property, sorted by name, values as `toString` gives them.
fn serialize_properties(properties: &[(String, String)]) -> String {
    let mut sorted: Vec<&(String, String)> = properties.iter().collect();
    sorted.sort_by(|first, second| first.0.encode_utf16().cmp(second.0.encode_utf16()));
    let mut out = String::new();
    for (name, value) in sorted {
        let shown = if prints_constant_name(name, value) { value.to_uppercase() } else { value.clone() };
        out.push('{');
        out.push_str(name);
        out.push(':');
        out.push_str(&shown);
        out.push('}');
    }
    out
}

/// `BlockStateWrapper.serialize`: `namespace:path_STATE_{name:value}…`.
fn serialize(state: &BlockStateInfo) -> String {
    format!("{}_STATE_{}", state.block, serialize_properties(&state.properties))
}

/// One `BiomeWrapper`.
#[derive(Debug, Clone)]
pub struct BiomeInfo {
    pub serial: String,
    pub hash: i32,
}

impl BiomeInfo {
    fn of(serial: &str) -> BiomeInfo {
        BiomeInfo { serial: serial.to_owned(), hash: objects_hash(serial) }
    }
}

/// Every wrapper DH can name: one per non-air block state and per biome, plus `AIR` and `EMPTY`.
#[derive(Debug, Default)]
pub struct Palette {
    pub blocks: Vec<BlockInfo>,
    /// The wrapper of each server block state id.
    state_wrappers: Vec<u32>,
    pub biomes: Vec<BiomeInfo>,
    block_by_serial: HashMap<String, u32>,
    /// Each block's states, by block name: the wrapper and the properties string, the default state first.
    states_by_block: HashMap<String, Vec<(u32, String)>>,
    biome_by_serial: HashMap<String, u32>,
}

impl Palette {
    pub fn new(states: &[BlockStateInfo], biomes: &[String]) -> Palette {
        let mut palette = Palette { blocks: vec![BlockInfo::air()], biomes: vec![BiomeInfo::of(EMPTY_BIOME_SERIAL)], ..Palette::default() };
        palette.block_by_serial.insert(AIR_SERIAL.to_owned(), AIR);
        palette.block_by_serial.insert(String::new(), AIR);
        for state in states {
            if state.air {
                palette.state_wrappers.push(AIR);
                continue;
            }
            let id = palette.blocks.len() as u32;
            let info = BlockInfo::of(state);
            palette.block_by_serial.insert(info.serial.clone(), id);
            let entries = palette.states_by_block.entry(state.block.clone()).or_default();
            let entry = (id, serialize_properties(&state.properties));
            if state.default_state {
                entries.insert(0, entry);
            } else {
                entries.push(entry);
            }
            palette.blocks.push(info);
            palette.state_wrappers.push(id);
        }
        for name in biomes {
            let id = palette.biomes.len() as u32;
            palette.biome_by_serial.insert(name.clone(), id);
            palette.biomes.push(BiomeInfo::of(name));
        }
        palette
    }

    /// The wrapper of a server block state.
    pub fn block_of_state(&self, state: u32) -> u32 {
        self.state_wrappers.get(state as usize).copied().unwrap_or(AIR)
    }

    /// The wrapper of a server biome.
    pub fn biome_of(&self, biome: u32) -> u32 {
        if (biome as usize) + 1 < self.biomes.len() { biome + 1 } else { EMPTY_BIOME }
    }

    pub fn block(&self, wrapper: u32) -> &BlockInfo {
        &self.blocks[wrapper as usize]
    }

    pub fn biome(&self, wrapper: u32) -> &BiomeInfo {
        &self.biomes[wrapper as usize]
    }

    /// `BiomeWrapper.deserialize`, falling back to `EMPTY` as `deserializeBiomeWrapperOrGetDefault` does.
    pub fn read_biome(&self, serial: &str) -> u32 {
        self.biome_by_serial.get(serial).copied().unwrap_or(EMPTY_BIOME)
    }

    /// `BlockStateWrapper.deserializeOrDefault`: the exact state, else the block's state with the same properties
    /// ignoring case, else its default state; air for a block the server does not have.
    pub fn read_block(&self, serial: &str) -> u32 {
        if let Some(&id) = self.block_by_serial.get(serial) {
            return id;
        }
        let (block, properties) = match serial.find("_STATE_") {
            Some(index) => (&serial[..index], Some(&serial[index + "_STATE_".len()..])),
            None => (serial, None),
        };
        let Some(states) = self.states_by_block.get(block) else {
            return AIR;
        };
        if let Some(properties) = properties
            && let Some((id, _)) = states.iter().find(|(_, own)| own.eq_ignore_ascii_case(properties))
        {
            return *id;
        }
        states.first().map_or(AIR, |(id, _)| *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(block: &str, properties: &[(&str, &str)]) -> BlockStateInfo {
        BlockStateInfo { block: block.to_owned(), properties: properties.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(), ..BlockStateInfo::default() }
    }

    #[test]
    fn serials_match_dh() {
        assert_eq!(serialize(&state("minecraft:stone", &[])), "minecraft:stone_STATE_");
        assert_eq!(serialize(&state("minecraft:lever", &[("powered", "false"), ("face", "wall"), ("facing", "north")])), "minecraft:lever_STATE_{face:WALL}{facing:north}{powered:false}");
        assert_eq!(serialize(&state("minecraft:oak_slab", &[("type", "top"), ("waterlogged", "false")])), "minecraft:oak_slab_STATE_{type:top}{waterlogged:false}");
        assert_eq!(serialize(&state("minecraft:chest", &[("type", "left")])), "minecraft:chest_STATE_{type:LEFT}");
        assert_eq!(serialize(&state("minecraft:comparator", &[("mode", "compare")])), "minecraft:comparator_STATE_{mode:compare}");
    }

    #[test]
    fn hashes_match_java() {
        assert_eq!(java_hash("AIR"), 64_810);
        assert_eq!(objects_hash("AIR"), 64_841);
        assert_eq!(java_hash("minecraft:plains"), "minecraft:plains".bytes().fold(0i32, |hash, byte| hash.wrapping_mul(31).wrapping_add(i32::from(byte))));
    }

    #[test]
    fn tints_are_rgb() {
        assert_eq!(tint("minecraft:white_stained_glass"), Some([0xf9, 0xff, 0xfe]));
        assert_eq!(tint("minecraft:glass"), None);
    }
}
