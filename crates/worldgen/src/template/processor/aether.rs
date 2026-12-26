//! The Aether's structure processors (`com.aetherteam.aether.world.processor`).

use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::aging::with_properties_of;
use super::{Context, Processed, TagRef, positional, replaced};
use crate::feature::LevelReader;
use crate::feature::aether::is_out_of_bounds;
use crate::feature::blocks::{below, tag};
use crate::template::geometry::BoundingBox;
use crate::template::states::value;

const AETHER_DIRT: &str = "aether:aether_dirt";
const HOLYSTONE: &str = "aether:holystone";
const MOSSY: [(&str, &str); 4] = [
    ("minecraft:cobblestone", "minecraft:mossy_cobblestone"),
    ("minecraft:cobblestone_stairs", "minecraft:mossy_cobblestone_stairs"),
    ("minecraft:cobblestone_slab", "minecraft:mossy_cobblestone_slab"),
    ("minecraft:cobblestone_wall", "minecraft:mossy_cobblestone_wall"),
];
const BRICKS: [(&str, &str); 4] = [
    ("cobblestone", "aether:holystone_bricks"),
    ("cobblestone_stairs", "aether:holystone_brick_stairs"),
    ("cobblestone_slab", "aether:holystone_brick_slab"),
    ("cobblestone_wall", "aether:holystone_brick_wall"),
];

pub enum AetherProcessor {
    /// Gives each entity of the template the room as its dungeon (`dungeon_tag`); blocks pass.
    BossRoom,
    DoubleDrops,
    NoReplace(Block),
    SurfaceRule,
    VerticalGradient,
    HolystoneReplace,
    GlowstonePortalAge { mossiness: f32 },
}

fn named(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block"))
}

impl AetherProcessor {
    pub fn process<L: LevelReader, R: RandomSource>(&self, context: &mut Context<L, R>, info: Processed) -> Processed {
        match self {
            AetherProcessor::BossRoom => info,
            AetherProcessor::DoubleDrops => replaced(info.state.with_named("double_drops", "true"), info),
            AetherProcessor::NoReplace(kept) => {
                let state = context.level.block(info.pos);
                if state.block() == *kept { Processed { pos: info.pos, state, tag: TagRef::None } } else { info }
            }
            AetherProcessor::SurfaceRule => surface_rule(context, info),
            AetherProcessor::VerticalGradient => vertical_gradient(context, info),
            AetherProcessor::HolystoneReplace => replaced(holystone(info.state), info),
            AetherProcessor::GlowstonePortalAge { mossiness } => {
                let name = info.state.block().name();
                let Some((_, mossy)) = MOSSY.iter().find(|(plain, _)| *plain == name) else {
                    return info;
                };
                let aged = context.next_float(info.pos) < *mossiness;
                replaced(aged.then(|| with_properties_of(named(mossy), info.state)), info)
            }
        }
    }
}

fn is_far<L: LevelReader>(level: &L, pos: [i32; 3]) -> bool {
    level.generating_center().is_some_and(|center| is_out_of_bounds(pos, center))
}

fn surface_rule<L: LevelReader, R: RandomSource>(context: &mut Context<L, R>, info: Processed) -> Processed {
    let kind = info.state.block();
    if is_far(context.level, info.pos) || !context.level.has_aether_terrain() || !tag(AETHER_DIRT).contains(kind) || kind.name() == AETHER_DIRT {
        return info;
    }
    let top = named("aether:aether_grass_block").default_state();
    Processed { pos: info.pos, state: top.with_named("double_drops", "true").unwrap_or(top), tag: TagRef::None }
}

fn vertical_gradient<L: LevelReader, R: RandomSource>(context: &mut Context<L, R>, info: Processed) -> Processed {
    if is_far(context.level, info.pos) || info.state.block().name() != AETHER_DIRT {
        return info;
    }
    let under = below(info.pos);
    if tag(HOLYSTONE).contains(context.level.block(under).block()) {
        let spreads = match context.random.as_deref_mut() {
            Some(random) => random.next_boolean(),
            None => positional(under).next_boolean(),
        };
        if spreads {
            context.level.set_processor_block(under, info.state.block().default_state());
        }
    }
    info
}

fn holystone(state: BlockState) -> Option<BlockState> {
    let name = state.block().name().strip_prefix("minecraft:")?;
    let name = name.strip_prefix("mossy_").unwrap_or(name);
    let (_, bricks) = BRICKS.iter().find(|(plain, _)| *plain == name)?;
    Some(["facing", "half", "type"].into_iter().fold(named(bricks).default_state(), |replaced, property| {
        value(state, property).and_then(|value| replaced.with_named(property, value)).unwrap_or(replaced)
    }))
}

/// `BossRoomTracker`'s saved form, for a boss at `origin` in the room `bounds`.
pub fn dungeon_tag(origin: [f64; 3], bounds: &BoundingBox) -> Compound {
    let doubles = |values: [f64; 3]| Tag::List(values.map(Tag::Double).to_vec());
    let mut dungeon = Compound::new();
    dungeon.insert("origin_coordinates".to_owned(), doubles(origin));
    dungeon.insert("min_bounds".to_owned(), doubles([bounds.min_x, bounds.min_y, bounds.min_z].map(f64::from)));
    dungeon.insert("max_bounds".to_owned(), doubles([bounds.max_x + 1, bounds.max_y + 1, bounds.max_z + 1].map(f64::from)));
    dungeon.insert("dungeon_players".to_owned(), Tag::List(Vec::new()));
    dungeon
}
