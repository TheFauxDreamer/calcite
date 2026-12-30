use std::cell::Cell;
use std::sync::{Arc, LazyLock};

use calcite_data::{Block, SpawnSettings, Spawner, env_ids, fortress_enemies, mob_category, tag_generation, tags};
use calcite_random::RandomSource;
use calcite_structures::definition::structures;

use super::seen::Seen;
use super::space::SpawnView;
use super::tuning::tuning;
use crate::world::{Inside, Level};

const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const REDUCED_WATER_AMBIENT: &str = "minecraft:reduced_water_ambient_spawns";
const NETHER_BRICKS: &str = "minecraft:nether_bricks";
const FORTRESS: &str = "minecraft:fortress";
const MONSTER: &str = "monster";
const WATER_AMBIENT: &str = "water_ambient";

struct Categories {
    monster: usize,
    water_ambient: usize,
    fortress: Option<usize>,
    nether_bricks: Block,
}

static CATEGORIES: LazyLock<Categories> = LazyLock::new(|| Categories {
    monster: mob_category(MONSTER).expect("vanilla has monsters"),
    water_ambient: mob_category(WATER_AMBIENT).expect("vanilla has water ambient mobs"),
    fortress: structures().iter().position(|structure| structure.name == FORTRESS),
    nether_bricks: Block::from_name(NETHER_BRICKS).expect("vanilla has nether bricks"),
});

thread_local! {
    static LAST_REDUCED: Cell<(u64, u32, bool)> = const { Cell::new((0, u32::MAX, false)) };
}

fn in_nether_fortress(seen: &Seen, category: usize, [x, y, z]: [i32; 3]) -> bool {
    category == CATEGORIES.monster
        && seen.block([x, y - 1, z]).block() == CATEGORIES.nether_bricks
        && CATEGORIES.fortress.is_some_and(|fortress| seen.level.inside_structure([x, y, z], fortress, Inside::Start))
}

fn structure_override(level: &Level, category: usize, pos: [i32; 3]) -> Option<&'static [Spawner]> {
    level.structures_at(pos).into_iter().find_map(|structure| {
        let found = structures()[structure].spawn_overrides.iter().find(|entry| entry.category == category)?;
        let inside = if found.pieces { Inside::Piece } else { Inside::Start };
        level.inside_structure(pos, structure, inside).then_some(found.spawns)
    })
}

pub enum MobList<'a> {
    Fixed(&'static [Spawner]),
    Biome(u32, &'a [Spawner]),
    Settings(Arc<SpawnSettings>, usize),
}

impl MobList<'_> {
    pub fn spawners(&self) -> &[Spawner] {
        match self {
            MobList::Fixed(spawners) | MobList::Biome(_, spawners) => spawners,
            MobList::Settings(settings, category) => settings.spawners(*category),
        }
    }

    fn biome(&self) -> Option<u32> {
        match self {
            MobList::Biome(biome, _) => Some(*biome),
            MobList::Fixed(_) | MobList::Settings(..) => None,
        }
    }
}

pub fn mobs_at<'a>(seen: &'a Seen, category: usize, pos: [i32; 3]) -> MobList<'a> {
    if in_nether_fortress(seen, category, pos) {
        return MobList::Fixed(fortress_enemies());
    }
    if !seen.lacks_structures(pos)
        && let Some(spawns) = structure_override(seen.level, category, pos)
    {
        return MobList::Fixed(spawns);
    }
    if let Some(biome) = seen.level_biome(pos)
        && let Some(settings) = seen.level.environment.biome_spawns(biome)
    {
        return MobList::Biome(biome, settings.spawners(category));
    }
    MobList::Settings(Arc::clone(seen.level.block_attribute(env_ids::NATURAL_MOB_SPAWNS, pos).spawns()), category)
}

pub fn total_weight(spawners: &[Spawner]) -> i32 {
    spawners.iter().map(|spawner| spawner.weight).sum()
}

pub fn pick(spawners: &[Spawner], random: &mut impl RandomSource) -> Option<Spawner> {
    let total = total_weight(spawners);
    if total == 0 {
        return None;
    }
    let mut selection = random.next_int_bounded(total);
    for spawner in spawners {
        if selection < spawner.weight {
            return Some(*spawner);
        }
        selection -= spawner.weight;
    }
    None
}

fn reduces_water_ambient(biome: u32) -> bool {
    LAST_REDUCED.with(|last| {
        let generation = tag_generation();
        let (known_generation, known, reduces) = last.get();
        if (known_generation, known) == (generation, biome) {
            return reduces;
        }
        let reduces = tags().get(BIOME_REGISTRY, REDUCED_WATER_AMBIENT).is_some_and(|biomes| biomes.contains(&biome));
        last.set((generation, biome, reduces));
        reduces
    })
}

#[derive(Clone, Copy)]
pub struct Picked {
    pub spawner: Spawner,
    biome: Option<u32>,
}

pub fn random_spawn_at(seen: &mut Seen, category: usize, pos: [i32; 3]) -> Option<Picked> {
    if category == CATEGORIES.water_ambient
        && seen.biome_id(pos).is_some_and(reduces_water_ambient)
        && seen.level.random.next_float() < tuning().natural.reduced_water_ambient_chance
    {
        return None;
    }
    let mut random = seen.level.random.current();
    let mobs = mobs_at(seen, category, pos);
    let picked = pick(mobs.spawners(), &mut random).map(|spawner| Picked { spawner, biome: mobs.biome() });
    *seen.level.random = random;
    picked
}

fn in_biome_of(seen: &Seen, category: usize, picked: &Picked, pos: [i32; 3]) -> bool {
    picked.biome.is_some() && !in_nether_fortress(seen, category, pos) && seen.lacks_structures(pos) && seen.level_biome(pos) == picked.biome
}

pub fn can_spawn_at(seen: &Seen, category: usize, picked: &Picked, pos: [i32; 3]) -> bool {
    if in_biome_of(seen, category, picked, pos) {
        return true;
    }
    let mobs = mobs_at(seen, category, pos);
    mobs.biome().is_some_and(|biome| picked.biome == Some(biome)) || mobs.spawners().iter().any(|each| each.same_data(&picked.spawner))
}
