use std::cmp::Reverse;

use calcite_data::attribute_ids::FOLLOW_RANGE;
use calcite_data::env_ids::MOON_PHASE;
use calcite_data::{SpawnCondition, all_variant_spawns, tags, variant_spawns};
use calcite_random::RandomSource;
use calcite_world::moon_brightness;
use calcite_worldgen::template::Conditions;

use super::MobKind;
use super::living::set_left_handed;
use crate::game::entities::entity::{Behavior, Entity};
use super::spawn_gear::Hazard;
use crate::physics::Aabb;
use crate::world::level_random::LevelRandom;
use crate::world::{Level, StructureProbe, World, registry_id};

const RANDOM_SPAWN_BONUS: &str = "minecraft:random_spawn_bonus";
const SPAWN_BONUS_SPREAD: f64 = 0.114_850_000_000_000_01;
const ADD_MULTIPLIED_BASE: u8 = 1;
const LEFT_HANDED_CHANCE: f32 = 0.05;
const BABY_CHANCE: f32 = 0.05;
const DOLPHIN_BABY_CHANCE: f32 = 0.1;
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const TAG_PREFIX: char = '#';
const SPOT_STRUCTURES: usize = 4;

fn biome_matches(biomes: &[&str], biome: Option<u32>) -> bool {
    let Some(biome) = biome else {
        return false;
    };
    biomes.iter().any(|entry| match entry.strip_prefix(TAG_PREFIX) {
        Some(tag) => tags().get(BIOME_REGISTRY, tag).is_some_and(|members| members.contains(&biome)),
        None => registry_id(BIOME_REGISTRY, entry) == Some(biome as i32),
    })
}

#[derive(Clone, Copy)]
enum Structures<'a> {
    Listed([Option<&'static str>; SPOT_STRUCTURES]),
    Probed(StructureProbe<'a>, [i32; 3]),
}

impl Default for Structures<'_> {
    fn default() -> Self {
        Structures::Listed([None; SPOT_STRUCTURES])
    }
}

#[derive(Clone, Copy, Default)]
pub struct Spot<'a> {
    pub moon_brightness: f32,
    pub game_time: i64,
    pub camel_husk_room: bool,
    pub spawning_monsters: bool,
    pub dimension: &'static str,
    structures: Structures<'a>,
}

fn spawn_structures() -> impl Iterator<Item = &'static str> {
    all_variant_spawns().flat_map(|variant| variant.selectors.iter()).flat_map(|selector| match selector.condition {
        SpawnCondition::Structures(entries) => entries.iter().copied(),
        _ => [].iter().copied(),
    })
}

impl<'a> Spot<'a> {
    pub fn at(level: &'a mut Level, block: [i32; 3]) -> (Spot<'a>, &'a mut LevelRandom) {
        let moon_brightness = moon_brightness(level.block_attribute(MOON_PHASE, block).moon_phase());
        let (game_time, spawning_monsters) = (level.game_time(), level.spawning_monsters);
        let dimension = calcite_worldgen::names::name(calcite_worldgen::names::intern(&level.name));
        let (probe, random) = level.structure_probe_and_random();
        (Spot { moon_brightness, game_time, camel_husk_room: false, spawning_monsters, dimension, structures: Structures::Probed(probe, block) }, random)
    }

    pub fn placed(conditions: &Conditions, standing: &[usize]) -> Spot<'a> {
        let Conditions { moon_brightness, game_time, spawning_monsters, dimension, .. } = *conditions;
        let mut structures = [None; SPOT_STRUCTURES];
        let inside = spawn_structures().filter(|entry| standing.iter().any(|&structure| crate::world::structure_listed(structure, entry)));
        for (slot, entry) in structures.iter_mut().zip(inside) {
            *slot = Some(entry);
        }
        Spot { moon_brightness, game_time, camel_husk_room: false, spawning_monsters, dimension: calcite_worldgen::names::name(dimension), structures: Structures::Listed(structures) }
    }

    fn in_structure(&self, entries: &[&str]) -> bool {
        match self.structures {
            Structures::Listed(listed) => entries.iter().any(|&entry| listed.contains(&Some(entry))),
            Structures::Probed(probe, block) => probe.has_piece_of(block, entries),
        }
    }
}

#[derive(Clone, Copy)]
pub struct SpawnContext<'a> {
    pub biome: Option<u32>,
    pub spot: Spot<'a>,
}

impl SpawnContext<'_> {
    fn passes(&self, condition: SpawnCondition) -> bool {
        let in_range = |value: f64, min: Option<f64>, max: Option<f64>| min.is_none_or(|min| value >= min) && max.is_none_or(|max| value <= max);
        match condition {
            SpawnCondition::Always => true,
            SpawnCondition::Biomes(biomes) => biome_matches(biomes, self.biome),
            SpawnCondition::Structures(structures) => self.spot.in_structure(structures),
            SpawnCondition::MoonBrightness(min, max) => in_range(f64::from(self.spot.moon_brightness), min, max),
        }
    }
}

pub fn select_variant(registry: &str, context: &SpawnContext, random: &mut impl RandomSource) -> Option<&'static str> {
    let mut unpacked: Vec<(&'static str, i32, SpawnCondition)> = variant_spawns(registry)
        .flat_map(|variant| variant.selectors.iter().map(move |selector| (variant.key, selector.priority, selector.condition)))
        .collect();
    unpacked.sort_by_key(|&(_, priority, _)| Reverse(priority));
    let mut highest = i32::MIN;
    unpacked.retain(|&(_, priority, condition)| {
        if priority < highest {
            return false;
        }
        let passes = context.passes(condition);
        if passes {
            highest = priority;
        }
        passes
    });
    if unpacked.is_empty() {
        return None;
    }
    let index = random.next_int_bounded(unpacked.len() as i32) as usize;
    Some(unpacked[index].0)
}

pub enum SpawnGroup {
    Ageable { size: i32, babies: bool, baby_chance: f32 },
    Zombie { baby: bool, jockey: bool },
    Spider { effect: Option<usize> },
    Pack { variant: &'static str, size: i32 },
    School { variant: Option<i32>, leader: i32 },
    Herd { variant: i32, size: i32 },
    Llamas { variant: i32, size: i32 },
    Rabbits { variant: i32, size: i32 },
    Axolotl { variants: [i32; 2], size: i32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpawnReason {
    Natural,
    ChunkGeneration,
    Structure,
    Command,
    SpawnItemUse,
    Dispenser,
    Jockey,
    Conversion,
    Bucket,
    MobSummoned,
    Triggered,
    Event,
    Reinforcement,
    Patrol,
    Spawner,
    TrialSpawner,
}

#[derive(Clone, Copy)]
pub struct Circumstances<'a> {
    pub biome: Option<u32>,
    pub reason: SpawnReason,
    pub hazard: Hazard,
    pub spot: Spot<'a>,
}

impl<'a> Circumstances<'a> {
    pub fn unrated(biome: Option<u32>, reason: SpawnReason) -> Circumstances<'a> {
        Circumstances { biome, reason, hazard: Hazard { difficulty: 0, effective: 0.0 }, spot: Spot::default() }
    }

    pub fn context(&self) -> SpawnContext<'a> {
        SpawnContext { biome: self.biome, spot: self.spot }
    }
}

pub enum Jockey {
    Existing(i32),
    New(Box<Entity>),
    Rider { rider: Box<Entity>, left: Option<Box<Jockey>> },
    Caravan { left: Option<Box<Jockey>>, mount: Box<Entity>, behind: Box<Entity> },
}

pub trait SpawnHost {
    fn unridden(&self, kind: usize, area: &Aabb) -> Option<i32>;

    fn create(&mut self, kind: usize) -> Option<Entity>;

    fn mount(&mut self, jockey: Jockey);

    fn dismount(&mut self) -> Option<Jockey>;

    fn witness(&mut self, _rider: &Entity) {}
}

pub struct NoHost;

impl SpawnHost for NoHost {
    fn unridden(&self, _: usize, _: &Aabb) -> Option<i32> {
        None
    }

    fn create(&mut self, _: usize) -> Option<Entity> {
        None
    }

    fn mount(&mut self, _: Jockey) {}

    fn dismount(&mut self) -> Option<Jockey> {
        None
    }
}

pub fn finalize_spawn(entity: &mut Entity, world: &mut World, level: usize, reason: SpawnReason, host: &mut dyn SpawnHost) {
    finalize_spawn_grouped(entity, (world, level), reason, None, host);
}

pub fn finalize_spawn_grouped(entity: &mut Entity, (world, level): (&mut World, usize), reason: SpawnReason, mut group: Option<SpawnGroup>, host: &mut dyn SpawnHost) {
    let block = entity.body.position.map(|value| value.floor() as i32);
    let hazard = Hazard { difficulty: world.difficulty, effective: world.effective_difficulty(level, block) };
    let here = &mut world.levels[level];
    let biome = here.biome_id(block);
    let (spot, random) = Spot::at(here, block);
    finalize_spawn_in(entity, &Circumstances { biome, reason, hazard, spot }, random, &mut group, host);
}

pub fn face(entity: &mut Entity, yaw: f32) {
    entity.body.rotation = [yaw, 0.0];
    entity.body.head = yaw;
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.living.y_body_rot = yaw;
    }
}

pub fn spawns_in_liquid(kind: &MobKind) -> bool {
    matches!(kind, MobKind::Zombie(zombie) if zombie.drowned())
}

pub fn finalize_spawn_in(entity: &mut Entity, spawn: &Circumstances, random: &mut impl RandomSource, group: &mut Option<SpawnGroup>, host: &mut dyn SpawnHost) {
    if super::aquatic::finalize_fish(entity, (&mut *random, spawn.biome), group) || super::aether::finalize_spawn_alone(entity) {
        return;
    }
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    if !mob.kind.is_mob() {
        return;
    }
    if let MobKind::Golem(super::golem::Golem::Shulker(_)) = mob.kind {
        super::golem::face_forward(entity);
        finalize_mob(entity, random);
        return;
    }
    if let MobKind::Zombie(_) = mob.kind {
        super::zombie_villager::finalize_type(entity, spawn.biome);
        finalize_mob(entity, random);
        super::zombie_spawn::finalize(entity, spawn, random, group, host);
        return;
    }
    if let MobKind::Hostile(hostile) = &mob.kind
        && hostile.climbs()
    {
        super::hostile::finalize_spider(entity, spawn, random, group, host);
        return;
    }
    if let MobKind::Fauna(_) = mob.kind {
        super::fauna::finalize(entity, spawn, random, group);
        return;
    }
    if let MobKind::Axolotl(_) = mob.kind {
        if spawn.reason != SpawnReason::Bucket {
            super::axolotl::finalize_spawn(entity, random, group);
            finalize_mob(entity, random);
        }
        return;
    }
    if let MobKind::Equine(_) = mob.kind {
        super::equine::finalize(entity, spawn, random, group, host);
        return;
    }
    if let MobKind::Nether(super::nether::Nether::Strider(_)) = &mob.kind {
        super::nether::finalize_strider(entity, spawn, random, group, host);
    }
    super::nether::finalize_boar(entity, random);
    if super::nether::is_piglin(entity) {
        super::nether::finalize_piglin(entity, spawn, random);
        return;
    }
    if super::nether::is_brute(entity) {
        super::nether::finalize_brute(entity, spawn.spot.dimension, random);
        return;
    }
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    if let MobKind::Raider(_) = &mob.kind {
        super::raider::finalize_raider(entity, spawn, random);
        return;
    }
    super::hostile::finalize_phantom(&mut mob.kind, entity.body.block_position());
    if let MobKind::Hostile(super::hostile::Hostile::Warden(_)) = &mob.kind {
        super::hostile::finalize_warden(entity, spawn.reason == SpawnReason::Triggered);
        finalize_mob(entity, random);
        return;
    }
    if let MobKind::Hostile(super::hostile::Hostile::Vex(_)) = &mob.kind {
        super::hostile::finalize_vex(entity, spawn, random);
        return;
    }
    if let MobKind::Hostile(super::hostile::Hostile::Skeleton(_)) = &mob.kind {
        super::hostile::finalize_skeleton(entity, spawn, random);
        return;
    }
    if super::hostile::finalize_cube(entity, spawn, random) {
        return;
    }
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    let biome = spawn.biome;
    if let Some(variants) = mob.kind.variants() {
        variants.finalize_spawn(&mut entity.data, &spawn.context(), random);
    }
    if let MobKind::Sheep(_) = mob.kind {
        super::sheep::finalize_spawn(&mut entity.data, biome, random);
    }
    super::aether::finalize_spawn(entity, random);
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    if let MobKind::Moobloom(_) = mob.kind {
        super::friendsandfoes::moobloom::finalize_spawn(&mut entity.data, biome, random);
    }
    if let MobKind::Villager(_) = mob.kind {
        super::villager::finalize_spawn(&mut entity.data, biome);
    }
    if let MobKind::Rabbit(_) = mob.kind {
        super::rabbit::finalize_spawn(entity, biome, random, group);
        finalize_mob(entity, random);
        return;
    }
    if matches!(super::mob_mut(&mut entity.behavior).kind, MobKind::Frog(_)) {
        super::frog::finalize_spawn(entity, &spawn.context(), random);
    }
    let goat = matches!(super::mob_mut(&mut entity.behavior).kind, MobKind::Goat(_));
    if goat {
        super::goat::finalize_spawn(entity, random);
    }
    super::nautilus::finalize_spawn(entity, spawn, random);
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    let babies = !matches!(mob.kind, MobKind::Villager(_) | MobKind::Trader(_)) && !super::aether::spawns_grown(&mob.kind);
    let dolphin = matches!(mob.kind, MobKind::Aquatic(super::aquatic::Aquatic::Dolphin(_)));
    let baby_chance = if dolphin { DOLPHIN_BABY_CHANCE } else { BABY_CHANCE };
    if dolphin {
        entity.data.set_air(super::aquatic::DOLPHIN_MAX_AIR);
        entity.body.rotation[1] = 0.0;
    }
    if let Some(ageable) = mob.kind.ageable_mut()
        && let SpawnGroup::Ageable { size, babies, baby_chance } =
            group.get_or_insert(SpawnGroup::Ageable { size: 0, babies, baby_chance })
    {
        if *babies && *size > 0 && random.next_float() <= *baby_chance {
            ageable.set_age(&mut entity.data, super::ageable::baby_start_age(entity.kind));
        }
        *size += 1;
    }
    finalize_mob(entity, random);
    if goat {
        super::goat::follow_age(entity);
    }
    if super::friendsandfoes::crab::is_crab(entity) {
        super::friendsandfoes::crab::finalize_spawn(entity, random);
    }
    if super::friendsandfoes::penguin::is_penguin(entity) {
        super::friendsandfoes::penguin::finalize_spawn(entity);
    }
    if super::friendsandfoes::rascal::is_rascal(entity) {
        super::friendsandfoes::rascal::finalize_spawn(entity);
    }
    if super::friendsandfoes::glare::is_glare(entity) {
        super::friendsandfoes::glare::finalize_spawn(entity);
    }
    if super::friendsandfoes::mauler::is_mauler(entity) {
        super::friendsandfoes::mauler::finalize_spawn(entity, spawn.biome);
    }
    if super::friendsandfoes::tuff_golem::is_tuff_golem(entity) {
        super::friendsandfoes::tuff_golem::finalize_spawn(entity, matches!(spawn.reason, SpawnReason::MobSummoned | SpawnReason::Command));
    }
    super::nether::follow_boar_age(entity);
    super::hostile::size_sulfur_spawn(entity);
}

pub(super) fn finalize_mob(entity: &mut Entity, random: &mut impl RandomSource) {
    let mob = super::mob_mut(&mut entity.behavior);
    let attributes = &mut mob.living.attributes;
    if attributes.modifier(FOLLOW_RANGE, RANDOM_SPAWN_BONUS).is_none() {
        let bonus = random.triangle(0.0, SPAWN_BONUS_SPREAD);
        attributes.add_permanent_modifier(FOLLOW_RANGE, RANDOM_SPAWN_BONUS, bonus, ADD_MULTIPLIED_BASE);
    }
    set_left_handed(&mut entity.data, random.next_float() < LEFT_HANDED_CHANCE);
}
