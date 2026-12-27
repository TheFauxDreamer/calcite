use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use crate::biome::Biome;
use crate::seeding::AnyRandom;
use crate::template::Template;
use crate::template::classes::is_mob;
use crate::template::geometry::{Mirror, Rotation, offset, template_box, transform};
use crate::template::hanging;
use crate::template::level::TemplateLevel;
use crate::template::place::{PlaceSettings, Spawning};
use crate::template::processor::Processor;
use crate::template::processor::aether::{AetherProcessor, dungeon_tag};

const FULL_TURN: f32 = 360.0;
const HALF_TURN: f32 = 180.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    pub difficulty: u8,
    pub clock_time: i64,
    pub moon_brightness: f32,
    pub game_time: i64,
    pub spawning_monsters: bool,
    pub dimension: crate::names::NameId,
}

pub struct Site {
    pub biome: Biome,
    pub inhabited_time: i64,
    pub structures: Vec<usize>,
    pub generating: bool,
    pub conditions: Conditions,
}

pub trait Bystanders {
    fn unridden(&self, kind: usize, area: [[f64; 3]; 2]) -> Option<i32>;

    fn join(&self, spawned: SpawnedEntity) -> Option<SpawnedEntity> {
        Some(spawned)
    }

    /// Tells the Valkyrie Queens in an area the bounds of the dungeon placed around them.
    fn bound_queens(&self, _area: [[f64; 3]; 2], _dungeon: [[f64; 3]; 2]) {}
}

pub struct Nobody;

impl Bystanders for Nobody {
    fn unridden(&self, _: usize, _: [[f64; 3]; 2]) -> Option<i32> {
        None
    }
}

pub type FinalizeEntity = fn(&mut SpawnedEntity, &Site, &mut AnyRandom, &dyn Bystanders);

#[derive(Clone, Copy)]
pub struct Finalize {
    entity: FinalizeEntity,
    conditions: Conditions,
    structure: Option<usize>,
}

impl Finalize {
    pub fn new(entity: FinalizeEntity) -> Finalize {
        Finalize { entity, conditions: Conditions::default(), structure: None }
    }

    pub fn under(self, conditions: Conditions) -> Finalize {
        Finalize { conditions, ..self }
    }

    pub fn within(self, structure: usize) -> Finalize {
        Finalize { structure: Some(structure), ..self }
    }

    pub fn run<L: TemplateLevel>(&self, spawned: &mut SpawnedEntity, (level, random): (&mut L, &mut L::Random)) {
        let pos = spawned.position.map(|value| value.floor() as i32);
        let structures = self.structure.into_iter().chain(level.structures_standing_at(pos)).collect();
        let site = Site {
            biome: level.biome(pos),
            inhabited_time: level.inhabited_time(pos),
            structures,
            generating: self.structure.is_some(),
            conditions: self.conditions,
        };
        level.with_bystanders(random, |level_random, bystanders| (self.entity)(spawned, &site, level_random, bystanders));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpawnedEntity {
    pub kind: &'static str,
    pub position: [f64; 3],
    pub loot_table: Option<(String, i64)>,
    pub tag: Compound,
    pub vehicle: Option<i32>,
    pub rider_first: bool,
    pub constructed: bool,
    /// The entity data slots the finalized entity changed and had yet to send. Java adds the very entity it loaded and
    /// finalized; here it goes into a tag and is loaded again, which forgets a slot set back to its first value.
    pub unsent: Vec<u8>,
    /// Placed from a template by vanilla's `placeEntities`, which turns a mob's body and head to its yaw.
    pub placed: bool,
    /// Entities a mod's spawn hook places just before this one (Friends & Foes' illusioner for a vanilla one).
    pub before: Vec<SpawnedEntity>,
}

impl SpawnedEntity {
    pub fn new(kind: &'static str, position: [f64; 3], loot_table: Option<(&str, i64)>) -> SpawnedEntity {
        let mut tag = Compound::new();
        tag.insert("id".to_owned(), Tag::String(kind.to_owned()));
        tag.insert("Pos".to_owned(), doubles(position));
        if let Some((table, seed)) = loot_table {
            tag.insert("LootTable".to_owned(), Tag::String(table.to_owned()));
            tag.insert("LootTableSeed".to_owned(), Tag::Long(seed));
        }
        SpawnedEntity { kind, position, loot_table: loot_table.map(|(table, seed)| (table.to_owned(), seed)), tag, vehicle: None, rider_first: false, constructed: false, unsent: Vec::new(), placed: false, before: Vec::new() }
    }
}

pub fn finalize_spawn(level_random: &mut AnyRandom) {
    level_random.next_double();
    level_random.next_double();
    level_random.next_float();
}

pub fn draw_finalize(_: &mut SpawnedEntity, _: &Site, level_random: &mut AnyRandom, _: &dyn Bystanders) {
    finalize_spawn(level_random);
}

fn doubles(values: [f64; 3]) -> Tag {
    Tag::List(values.iter().map(|&value| Tag::Double(value)).collect())
}

fn wrap_degrees(degrees: f32) -> f32 {
    let mut wrapped = degrees % FULL_TURN;
    if wrapped >= HALF_TURN {
        wrapped -= FULL_TURN;
    }
    if wrapped < -HALF_TURN {
        wrapped += FULL_TURN;
    }
    wrapped
}

fn placed_yaw(yaw: f32, mirror: Mirror, rotation: Rotation) -> f32 {
    let angle = wrap_degrees(yaw);
    let rotated = match rotation {
        Rotation::Clockwise180 => angle + HALF_TURN,
        Rotation::CounterClockwise90 => angle + 270.0,
        Rotation::Clockwise90 => angle + 90.0,
        Rotation::None => angle,
    };
    let mirrored = match mirror {
        Mirror::FrontBack => -angle,
        Mirror::LeftRight => HALF_TURN - angle,
        Mirror::None => angle,
    };
    rotated + (mirrored - yaw)
}

fn rotation_tag(tag: &Compound) -> [f32; 2] {
    let Some(Tag::List(values)) = tag.get("Rotation") else {
        return [0.0; 2];
    };
    match values.as_slice() {
        [Tag::Float(yaw), Tag::Float(pitch)] => [*yaw % FULL_TURN, *pitch % FULL_TURN],
        _ => [0.0; 2],
    }
}

fn transform_vec([x, y, z]: [f64; 3], mirror: Mirror, rotation: Rotation, [pivot_x, _, pivot_z]: [i32; 3]) -> [f64; 3] {
    let (x, z) = match mirror {
        Mirror::LeftRight => (x, 1.0 - z),
        Mirror::FrontBack => (1.0 - x, z),
        Mirror::None => (x, z),
    };
    match rotation {
        Rotation::CounterClockwise90 => [f64::from(pivot_x - pivot_z) + z, y, f64::from(pivot_x + pivot_z + 1) - x],
        Rotation::Clockwise90 => [f64::from(pivot_x + pivot_z + 1) - z, y, f64::from(pivot_z - pivot_x) + x],
        Rotation::Clockwise180 => [f64::from(pivot_x + pivot_x + 1) - x, y, f64::from(pivot_z + pivot_z + 1) - z],
        Rotation::None => [x, y, z],
    }
}

pub fn placed_entity(
    template_tag: &Compound,
    relative: [f64; 3],
    relative_block: [i32; 3],
    origin: [i32; 3],
    (mirror, rotation, pivot): (Mirror, Rotation, [i32; 3]),
) -> Option<([f64; 3], Compound)> {
    template_tag.string("id")?;
    let kind = entity_kind(template_tag).unwrap_or_default();
    let block_pos = offset(transform(relative_block, mirror, rotation, pivot), origin);
    let [x, y, z] = transform_vec(relative, mirror, rotation, pivot);
    let position = [x + f64::from(origin[0]), y + f64::from(origin[1]), z + f64::from(origin[2])];
    Some((position, placed_tag(kind, template_tag, position, block_pos, (mirror, rotation))))
}

/// `placed_tag` for Friends & Foes' placement of a processed piece's entities (`StructureEntityProcessorMixin`): the
/// mirrored yaw, plus the yaw, less the rotated yaw, where vanilla adds the two turns.
fn mod_placed_tag(kind: &str, template_tag: &Compound, position: [f64; 3], (mirror, rotation): (Mirror, Rotation)) -> Compound {
    let mut tag = template_tag.clone();
    tag.insert("Pos".to_owned(), doubles(position));
    tag.remove("UUID");
    tag.remove("Passengers");
    mod_block_pos(&mut tag, position);
    let [yaw, pitch] = rotation_tag(&tag);
    let yaw = match hanging::turn_mirrored_first(kind, &mut tag, mirror, rotation) {
        Some(yaw) => yaw,
        None => {
            let angle = wrap_degrees(yaw);
            let rotated = match rotation {
                Rotation::Clockwise180 => angle + HALF_TURN,
                Rotation::CounterClockwise90 => angle + 270.0,
                Rotation::Clockwise90 => angle + 90.0,
                Rotation::None => angle,
            };
            let mirrored = match mirror {
                Mirror::FrontBack => -angle,
                Mirror::LeftRight => HALF_TURN - angle,
                Mirror::None => angle,
            };
            mirrored + (yaw - rotated)
        }
    };
    tag.insert("Rotation".to_owned(), Tag::List(vec![Tag::Float(yaw), Tag::Float(pitch)]));
    tag
}

/// F&F's placement, unlike vanilla's since 26.1, leaves a block-attached entity the `block_pos` its template saved, where
/// the piece was built. Loading rejects one 16 or more blocks off, with an error in the log; a nearer one is overridden
/// when the entity is moved into place. Either way the entity ends up attached at the block it is in.
fn mod_block_pos(tag: &mut Compound, position: [f64; 3]) {
    let Some(Tag::IntArray(stored)) = tag.get("block_pos") else {
        return;
    };
    let block = position.map(|value| value.floor() as i32);
    let [x, y, z] = [stored.first(), stored.get(1), stored.get(2)];
    let (Some(&x), Some(&y), Some(&z), 3) = (x, y, z, stored.len()) else {
        return;
    };
    let distance_squared: f64 = [x - block[0], y - block[1], z - block[2]].iter().map(|axis| f64::from(*axis).powi(2)).sum();
    if distance_squared < ATTACH_RANGE * ATTACH_RANGE {
        tag.insert("block_pos".to_owned(), Tag::IntArray(block.to_vec()));
    }
}

/// `BlockAttachedEntity.readAdditionalSaveData`: how near its stored block a loaded entity must be.
const ATTACH_RANGE: f64 = 16.0;

fn entity_kind(template_tag: &Compound) -> Option<&'static str> {
    let types = calcite_data::registry("minecraft:entity_type").expect("entity types are a registry");
    template_tag.string("id").and_then(|kind| types.id_of(kind)).and_then(|id| types.name_of(id))
}

fn placed_tag(kind: &str, template_tag: &Compound, position: [f64; 3], block_pos: [i32; 3], (mirror, rotation): (Mirror, Rotation)) -> Compound {
    let mut tag = template_tag.clone();
    tag.insert("Pos".to_owned(), doubles(position));
    tag.remove("UUID");
    tag.remove("Passengers");
    let [yaw, pitch] = rotation_tag(&tag);
    let yaw = match hanging::turn(kind, &mut tag, mirror, rotation) {
        Some(yaw) => {
            if tag.get("block_pos").is_some() {
                tag.insert("block_pos".to_owned(), Tag::IntArray(position.map(|value| value.floor() as i32).to_vec()));
            }
            yaw
        }
        None => {
            if tag.get("block_pos").is_some() {
                tag.insert("block_pos".to_owned(), Tag::IntArray(block_pos.to_vec()));
            }
            placed_yaw(yaw, mirror, rotation)
        }
    };
    tag.insert("Rotation".to_owned(), Tag::List(vec![Tag::Float(yaw), Tag::Float(pitch)]));
    tag
}

/// Friends & Foes' `StructureEntityProcessorMixin`, which places a piece's entities itself when its processors include an
/// entity processor: every entity goes through the processors first, inside the box or not, as
/// `processEntityInfoList` does, giving each one's block position, position and tag.
pub fn process_entities<R: RandomSource>(
    template: &Template,
    position: [i32; 3],
    settings: &PlaceSettings,
    mut settings_random: Option<&mut R>,
) -> Vec<([i32; 3], [f64; 3], Compound)> {
    template
        .entities
        .iter()
        .map(|entity| {
            let block_pos = offset(transform(entity.block_pos, settings.mirror, settings.rotation, settings.pivot), position);
            let [x, y, z] = transform_vec(entity.pos, settings.mirror, settings.rotation, settings.pivot);
            let spawned_at = [x + f64::from(position[0]), y + f64::from(position[1]), z + f64::from(position[2])];
            let mut tag = template.tag(entity.tag).clone();
            for processor in &settings.processors {
                if let Processor::Entities(each) = processor {
                    tag = each.process(&tag, block_pos, settings_random.as_deref_mut());
                }
            }
            (block_pos, spawned_at, tag)
        })
        .collect()
}

/// The rest of F&F's placement: the processed entities inside the box, turned as `mod_placed_tag` turns them.
pub fn place_processed<L: TemplateLevel>(
    processed: Vec<([i32; 3], [f64; 3], Compound)>,
    settings: &PlaceSettings,
    (level, random): (&mut L, &mut L::Random),
    mut spawning: Option<&mut Spawning>,
) {
    for (block_pos, spawned_at, template_tag) in processed {
        if !settings.is_inside(block_pos) {
            continue;
        }
        let Some(kind) = entity_kind(&template_tag) else {
            level.skip_entity(template_tag.string("id").unwrap_or("[invalid]"));
            continue;
        };
        let loot_table = template_tag.string("LootTable").map(|table| (table.to_owned(), template_tag.long("LootTableSeed").unwrap_or(0)));
        let tag = mod_placed_tag(kind, &template_tag, spawned_at, (settings.mirror, settings.rotation));
        let mut spawned = SpawnedEntity { kind, position: spawned_at, loot_table, tag, vehicle: None, rider_first: false, constructed: false, unsent: Vec::new(), placed: false, before: Vec::new() };
        let Some(spawning) = spawning.as_deref_mut() else {
            level.add_template_entity(spawned);
            continue;
        };
        if settings.finalize_entities && is_mob(kind) {
            spawning.finalize.run(&mut spawned, (level, random));
        }
        for before in std::mem::take(&mut spawned.before) {
            spawning.entities.extend(level.join(before));
        }
        spawning.entities.extend(level.join(spawned));
    }
}

pub fn place<L: TemplateLevel>(
    template: &Template,
    position: [i32; 3],
    settings: &PlaceSettings,
    (level, random): (&mut L, &mut L::Random),
    mut spawning: Option<&mut Spawning>,
) {
    let boss_room = settings
        .processors
        .iter()
        .any(|processor| matches!(processor, Processor::Aether(AetherProcessor::BossRoom)))
        .then(|| template_box(position, settings.rotation, settings.pivot, settings.mirror, template.size));
    for entity in &template.entities {
        let block_pos = offset(transform(entity.block_pos, settings.mirror, settings.rotation, settings.pivot), position);
        if !settings.is_inside(block_pos) {
            continue;
        }
        let template_tag = template.tag(entity.tag);
        let Some(kind) = entity_kind(template_tag) else {
            level.skip_entity(template_tag.string("id").unwrap_or("[invalid]"));
            continue;
        };
        let [x, y, z] = transform_vec(entity.pos, settings.mirror, settings.rotation, settings.pivot);
        let spawned_at = [x + f64::from(position[0]), y + f64::from(position[1]), z + f64::from(position[2])];
        let loot_table = template_tag.string("LootTable").map(|table| (table.to_owned(), template_tag.long("LootTableSeed").unwrap_or(0)));
        let mut tag = placed_tag(kind, template_tag, spawned_at, block_pos, (settings.mirror, settings.rotation));
        if let Some(room) = &boss_room {
            tag.insert("Dungeon".to_owned(), Tag::Compound(dungeon_tag(spawned_at, room)));
        }
        let mut spawned = SpawnedEntity { kind, position: spawned_at, loot_table, tag, vehicle: None, rider_first: false, constructed: false, unsent: Vec::new(), placed: true, before: Vec::new() };
        let Some(spawning) = spawning.as_deref_mut() else {
            level.add_template_entity(spawned);
            continue;
        };
        if settings.finalize_entities && is_mob(kind) {
            spawning.finalize.run(&mut spawned, (level, random));
        }
        for before in std::mem::take(&mut spawned.before) {
            spawning.entities.extend(level.join(before));
        }
        spawning.entities.extend(level.join(spawned));
    }
}
