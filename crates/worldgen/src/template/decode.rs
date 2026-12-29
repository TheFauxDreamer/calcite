use std::io::Read;

use calcite_data::{Block, BlockState, identifier};
use calcite_datafix::schema::Ty;
use calcite_datafix::{CURRENT, upgrade_typed};
use calcite_nbt::{Accounter, Compound, Tag, read_named};
use flate2::read::GzDecoder;

use super::{TemplateBlock, TemplateEntity};

const SIZE: &str = "size";
const BLOCKS: &str = "blocks";
const PALETTE: &str = "palette";
const PALETTES: &str = "palettes";
const ENTITIES: &str = "entities";
const POS: &str = "pos";
const BLOCK_POS: &str = "blockPos";
const STATE: &str = "state";
const NBT: &str = "nbt";
const ID: &str = "id";
const PROPERTIES: &str = "properties";
const UNVERSIONED_TEMPLATE: i32 = 500;

pub struct Decoded {
    pub size: [i32; 3],
    pub palettes: Vec<Vec<TemplateBlock>>,
    pub entities: Vec<TemplateEntity>,
    pub warnings: Vec<String>,
}

pub fn decode_file(compressed: &[u8]) -> Result<Decoded, String> {
    let mut raw = Vec::new();
    GzDecoder::new(compressed).read_to_end(&mut raw).map_err(|error| error.to_string())?;
    let tag = read_named(&raw, &mut Accounter::unlimited()).map_err(|error| error.to_string())?;
    Ok(decode(&upgraded(tag)))
}

pub fn upgraded(tag: Compound) -> Compound {
    upgrade_typed(Ty::Structure, tag, UNVERSIONED_TEMPLATE, CURRENT)
}

pub fn decode(tag: &Compound) -> Decoded {
    let mut warnings = Vec::new();
    let blocks = tag.list(BLOCKS);
    let palettes = match tag.list(PALETTES) {
        Some(palettes) => palettes
            .iter()
            .map(|palette| match palette {
                Tag::List(entries) => load_palette(Some(entries), blocks, &mut warnings),
                _ => load_palette(None, blocks, &mut warnings),
            })
            .collect(),
        None => vec![load_palette(tag.list(PALETTE), blocks, &mut warnings)],
    };
    let entities = compounds(tag.list(ENTITIES))
        .filter_map(|entity| {
            let nbt = entity.compound(NBT)?.clone();
            Some(TemplateEntity { pos: doubles(entity.list(POS)), block_pos: ints(entity.list(BLOCK_POS)), nbt })
        })
        .collect();
    Decoded { size: ints(tag.list(SIZE)), palettes, entities, warnings }
}

pub fn ordered(blocks: Vec<TemplateBlock>) -> Vec<TemplateBlock> {
    let (with_entities, plain): (Vec<_>, Vec<_>) = blocks.into_iter().partition(|block| block.nbt.is_some());
    let (mut full, mut other): (Vec<_>, Vec<_>) = plain.into_iter().partition(is_full_block);
    let mut with_entities = with_entities;
    let key = |block: &TemplateBlock| (block.pos[1], block.pos[0], block.pos[2]);
    full.sort_by_key(key);
    other.sort_by_key(key);
    with_entities.sort_by_key(key);
    full.into_iter().chain(other).chain(with_entities).collect()
}

fn is_full_block(block: &TemplateBlock) -> bool {
    !block.state.has_dynamic_shape() && block.state.is_collision_shape_full_block()
}

fn ints(list: Option<&[Tag]>) -> [i32; 3] {
    let list = list.unwrap_or_default();
    [0, 1, 2].map(|index| list.get(index).and_then(Tag::int_value).unwrap_or(0))
}

fn doubles(list: Option<&[Tag]>) -> [f64; 3] {
    let list = list.unwrap_or_default();
    [0, 1, 2].map(|index| list.get(index).and_then(Tag::double_value).unwrap_or(0.0))
}

fn compounds(list: Option<&[Tag]>) -> impl Iterator<Item = &Compound> {
    list.unwrap_or_default().iter().filter_map(|tag| match tag {
        Tag::Compound(compound) => Some(compound),
        _ => None,
    })
}

/// `NbtUtils.readBlockState`.
pub fn read_state(tag: &Compound, warnings: &mut Vec<String>) -> BlockState {
    let Some(block) = tag.string(ID).and_then(identifier::parse).and_then(|name| Block::from_name(&name)) else {
        return BlockState::AIR;
    };
    let mut state = block.default_state();
    let Some(properties) = tag.compound(PROPERTIES) else {
        return state;
    };
    for (key, value) in properties.iter_java_order() {
        if block.property(key).is_none() {
            continue;
        }
        match value {
            Tag::String(text) if state.with_named(key, text).is_some() => state = state.with_named(key, text).unwrap_or(state),
            _ => warnings.push(format!("Unable to read property: {key} with value: {value} for blockstate: {tag}")),
        }
    }
    state
}

fn load_palette(palette: Option<&[Tag]>, blocks: Option<&[Tag]>, warnings: &mut Vec<String>) -> Vec<TemplateBlock> {
    let states: Vec<BlockState> = palette
        .unwrap_or_default()
        .iter()
        .map(|entry| match entry {
            Tag::Compound(entry) => read_state(entry, warnings),
            _ => BlockState::AIR,
        })
        .collect();
    let infos = compounds(blocks)
        .map(|block| {
            let index = block.int(STATE).unwrap_or(0);
            let state = usize::try_from(index).ok().and_then(|index| states.get(index)).copied().unwrap_or(BlockState::AIR);
            TemplateBlock { pos: ints(block.list(POS)), state, nbt: block.compound(NBT).cloned() }
        })
        .collect();
    ordered(infos)
}
