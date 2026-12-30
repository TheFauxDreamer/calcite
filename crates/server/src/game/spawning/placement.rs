use std::cell::RefCell;

use calcite_data::{BlockState, Placement, ValidSpawn, entity_types, spawn_type, tag_generation, tagged, valid_spawn};

use super::space::SpawnView;
use crate::world::interaction::is_true;

const BLOCK_REGISTRY: &str = "minecraft:block";
const PREVENT_MOB_SPAWNING_INSIDE: &str = "minecraft:prevent_mob_spawning_inside";
const ALWAYS_DANGEROUS: [&str; 4] = ["minecraft:wither_rose", "minecraft:sweet_berry_bush", "minecraft:cactus", "minecraft:powder_snow"];
const MAX_EMISSION: u8 = 14;
const LIT: &str = "lit";
const DEFAULT_IMMUNE_TO: &str = "minecraft:default_immune_to";
const EMPTY_SPACE: u8 = 1;
const BURNING: u8 = 1 << 1;
const ALWAYS_HARMFUL: u8 = 1 << 2;
const DEFAULT_IMMUNE: u8 = 1 << 3;

thread_local! {
    static SPAWN_FACTS: RefCell<(u64, Vec<u8>)> = const { RefCell::new((0, Vec::new())) };
    static FOOTHOLDS: RefCell<Footholds> = const { RefCell::new(Footholds { tags: 0, floor: None, verdicts: Vec::new() }) };
}

struct Footholds {
    tags: u64,
    floor: Option<BlockState>,
    verdicts: Vec<Option<bool>>,
}

pub fn remembered_foothold(floor: BlockState, kind: usize, decide: impl FnOnce() -> bool) -> bool {
    FOOTHOLDS.with(|cell| {
        let mut known = cell.borrow_mut();
        let tags = tag_generation();
        if known.floor != Some(floor) || known.tags != tags {
            *known = Footholds { tags, floor: Some(floor), verdicts: vec![None; entity_types().len()] };
        }
        *known.verdicts[kind].get_or_insert_with(decide)
    })
}

fn spawn_facts(state: BlockState) -> u8 {
    SPAWN_FACTS.with(|cell| {
        let mut facts = cell.borrow_mut();
        let generation = tag_generation();
        if facts.0 != generation {
            let table = (0..BlockState::count())
                .map(|id| computed_facts(BlockState::from_id(id as u16).expect("every id below the count is a state")))
                .collect();
            *facts = (generation, table);
        }
        facts.1[usize::from(state.id())]
    })
}

fn computed_facts(state: BlockState) -> u8 {
    let mut facts = 0;
    if !state.is_signal_source() && !in_block_tag(PREVENT_MOB_SPAWNING_INSIDE, state) {
        facts |= EMPTY_SPACE;
    }
    if is_burning(state) {
        facts |= BURNING;
    }
    if ALWAYS_DANGEROUS.contains(&state.block().name()) {
        facts |= ALWAYS_HARMFUL;
    }
    if in_block_tag(DEFAULT_IMMUNE_TO, state) {
        facts |= DEFAULT_IMMUNE;
    }
    facts
}

pub fn in_block_tag(tag: &str, state: BlockState) -> bool {
    tagged(BLOCK_REGISTRY, tag, u32::from(state.block().id()))
}

fn in_any(names: &[String], tag_names: &[String], state: BlockState) -> bool {
    names.iter().any(|name| state.block().name() == name)
        || tag_names.iter().any(|tag| in_block_tag(tag, state))
}

pub fn is_burning(state: BlockState) -> bool {
    let names = &calcite_pathfinding::tuning().blocks;
    in_any(&names.burning_blocks, &names.burning_tags, state) || is_true(state, LIT) && in_any(&[], &names.campfire_tags, state)
}

pub fn is_block_dangerous(kind: usize, state: BlockState) -> bool {
    dangerous(kind, state, spawn_facts(state))
}

fn dangerous(kind: usize, state: BlockState, facts: u8) -> bool {
    let immune_to = spawn_type(kind).immune_to;
    let immune = if immune_to == DEFAULT_IMMUNE_TO { facts & DEFAULT_IMMUNE != 0 } else { in_block_tag(immune_to, state) };
    if immune {
        return false;
    }
    if !entity_types()[kind].fire_immune && facts & BURNING != 0 {
        return true;
    }
    facts & ALWAYS_HARMFUL != 0
}

pub fn is_valid_spawn(level: &impl SpawnView, pos: [i32; 3], kind: usize) -> bool {
    let state = level.block(pos);
    match valid_spawn(state.block().id()) {
        ValidSpawn::Default => level.face_sturdy_up(pos) && state.light().emission() < MAX_EMISSION,
        ValidSpawn::Never => false,
        ValidSpawn::Always => true,
        ValidSpawn::Only(kinds) => kinds.contains(&(kind as u16)),
    }
}

pub fn is_valid_empty_spawn_block(level: &impl SpawnView, pos: [i32; 3], kind: usize) -> bool {
    let state = level.block(pos);
    is_valid_empty_spawn_space(level, pos, state, state.fluid().is_empty(), kind)
}

pub fn is_valid_empty_spawn_space(level: &impl SpawnView, pos: [i32; 3], state: BlockState, fluid_empty: bool, kind: usize) -> bool {
    let facts = spawn_facts(state);
    !level.collision_shape_full_block(state, pos) && facts & EMPTY_SPACE != 0 && fluid_empty && !dangerous(kind, state, facts)
}

pub fn is_spawn_position_ok(level: &impl SpawnView, kind: usize, [x, y, z]: [i32; 3]) -> bool {
    let placement = spawn_type(kind).placement;
    if placement == Placement::NoRestrictions {
        return true;
    }
    if !level.inside_border(f64::from(x), f64::from(z)) {
        return false;
    }
    match placement {
        Placement::NoRestrictions => true,
        Placement::InWater => level.block([x, y, z]).fluid().is_water() && !level.redstone_conductor([x, y + 1, z]),
        Placement::InLava => level.block([x, y, z]).fluid().is_lava(),
        Placement::OnGround => {
            is_valid_spawn(level, [x, y - 1, z], kind)
                && is_valid_empty_spawn_block(level, [x, y, z], kind)
                && is_valid_empty_spawn_block(level, [x, y + 1, z], kind)
        }
    }
}
