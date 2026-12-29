mod bamboo;
mod bonemeal;
mod chorus;
mod columns;
mod crops;
mod dripleaf;
mod growing;
mod mushrooms;
mod pitcher;
mod shapes;
mod small_growth;
mod spreaders;
mod stems;
mod trees;
mod vines;
mod water_plants;

pub use bonemeal::Fed;
pub(in crate::world) use bonemeal::GROWTH_EVENT;
pub(in crate::world) use chorus::is_chorus;

use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};

use super::interaction::value;
use super::tags::{BLOCK_REGISTRY, Tag};

use super::tags::block_tag;

const AGE: &str = "age";
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

struct Known {
    grows_crops: Tag,
    cactus_flower: BlockState,
    bamboo: BlockState,
    water: Block,
    short_dry_grass: BlockState,
    tall_dry_grass: BlockState,
    hanging_roots: BlockState,
    mangrove_propagule: BlockState,
    sea_pickle: BlockState,
    small_dripleaf: Block,
    big_dripleaf: BlockState,
    big_dripleaf_stem: BlockState,
    pitcher_crop: Block,
    coral_blocks: Tag,
}

fn known() -> &'static Known {
    static KNOWN: LazyLock<Known> = LazyLock::new(|| {
        let block = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is a vanilla block"));
        let tag = |name: &str| Tag::load(BLOCK_REGISTRY, name);
        Known {
            grows_crops: tag("minecraft:grows_crops"),
            cactus_flower: block("minecraft:cactus_flower").default_state(),
            bamboo: block("minecraft:bamboo").default_state(),
            water: block("minecraft:water"),
            short_dry_grass: block("minecraft:short_dry_grass").default_state(),
            tall_dry_grass: block("minecraft:tall_dry_grass").default_state(),
            hanging_roots: block("minecraft:hanging_roots").default_state(),
            mangrove_propagule: block("minecraft:mangrove_propagule").default_state(),
            sea_pickle: block("minecraft:sea_pickle").default_state(),
            small_dripleaf: block("minecraft:small_dripleaf"),
            big_dripleaf: block("minecraft:big_dripleaf").default_state(),
            big_dripleaf_stem: block("minecraft:big_dripleaf_stem").default_state(),
            pitcher_crop: block("minecraft:pitcher_crop"),
            coral_blocks: tag("minecraft:coral_blocks"),
        }
    });
    &KNOWN
}

fn number(state: BlockState, property: &str) -> usize {
    value(state, property).and_then(|value| value.parse().ok()).unwrap_or(0)
}

fn with_number(state: BlockState, property: &str, number: usize) -> BlockState {
    state.with_named(property, &number.to_string()).unwrap_or(state)
}
