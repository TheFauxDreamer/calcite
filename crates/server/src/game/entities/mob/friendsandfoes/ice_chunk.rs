//! Friends & Foes' ice chunk (`IceologerIceChunkEntity`): a block of ice an iceologer conjures over its target. It
//! hangs there, following the target while the target moves, for 60 to 100 ticks, then falls; landing, it hurts and
//! freezes the living below it, and shatters.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_data::{entity_data_layout, entity_type_id};
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use crate::game::entities::data::{NO_GRAVITY, SILENT, SynchedData};
use crate::game::entities::load_codecs::uuid;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Place};
use crate::game::value_input::Input;
use crate::physics::Aabb;

pub const ICE_CHUNK: &str = "friendsandfoes:ice_chunk";
const OWNER_CLASS: &str = "IceologerIceChunkEntity";
const TICKS_UNTIL_FALL: &str = "TICKS_UNTIL_FALL";
const IDLE_TICKS: &str = "IDLE_TICKS";
const OWNER_KEY: &str = "OwnerUuid";
const TARGET_KEY: &str = "TargetUuid";
const FALL_KEY: &str = "TicksUntilFall";
const IDLE_KEY: &str = "IdleTicks";
/// `defineSynchedData`: drawn from F&F's own random, fall first.
const FLYING: (i32, i32) = (60, 100);
const IDLE: (i32, i32) = (10, 20);
/// `readAdditionalSaveData`'s defaults.
const LOADED_FALL: i32 = 100;
const LOADED_IDLE: i32 = 20;
const MAX_LIFETIME: i32 = 600;
const SUMMON_SOUND_AT: i32 = 10;
const AMBIENT_SOUND_AT: i32 = 40;
const FALL: f64 = -0.05f32 as f64;
const FOLLOW_SPEED: f64 = 0.2;
const STILL: f64 = 1.0e-4;
const MAX_LIFT: f64 = 6.0;
const HIT_REACH: [f64; 3] = [0.2, 0.0, 0.2];
pub const HIT_DAMAGE: f32 = 12.0;
pub const FROZEN_TICKS: i32 = 400;
const HIT_PARTICLES: usize = 16;
const BLUE_ICE: &str = "minecraft:blue_ice";
const SUMMON_SOUND: &str = "friendsandfoes:entity.ice_chunk.summon";
const AMBIENT_SOUND: &str = "friendsandfoes:entity.ice_chunk.ambient";
const HIT_SOUND: &str = "friendsandfoes:entity.ice_chunk.hit";
const PITCH: (f32, f32) = (0.95, 1.05);
const NEUTRAL: i32 = crate::game::sounds::NEUTRAL;

/// What the chunk keeps beyond its synched data.
#[derive(Default)]
pub struct IceChunk {
    pub owner: Option<u128>,
    pub target: Option<u128>,
    /// `lifetimeTicks`, which no save keeps.
    lifetime: i32,
}

/// The chunk's landing: the living in its reach are hurt by its owner (or by magic, if it has none) and frozen.
pub struct Hit {
    pub area: Aabb,
    pub owner: Option<u128>,
}

pub fn kind() -> Option<usize> {
    entity_type_id(ICE_CHUNK)
}

fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the ice chunk slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("an ice chunk exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER_CLASS && slot.field == field);
        position.unwrap_or_else(|| panic!("the ice chunk has {field} in its entity data")) as u8
    })
}

fn ticks_until_fall(data: &SynchedData) -> i32 {
    data.int(slot(TICKS_UNTIL_FALL))
}

/// The constructor: invulnerable and weightless, its fall and idle times drawn from F&F's random.
pub fn create(kind: usize, id: i32) -> Option<Entity> {
    let mut data = SynchedData::of_type(kind)?;
    let fall = super::random::generate_int(FLYING.0, FLYING.1);
    let idle = super::random::generate_int(IDLE.0, IDLE.1);
    data.redefine(slot(TICKS_UNTIL_FALL), EntityValue::Int(fall));
    data.redefine(slot(IDLE_TICKS), EntityValue::Int(idle));
    let mut entity = Entity::new(id, kind, crate::game::entities::entity::Behavior::Fnf(Box::new(super::FnfEntity::IceChunk(IceChunk::default()))), data);
    entity.invulnerable = true;
    entity.data.set(NO_GRAVITY, EntityValue::Bool(true));
    Some(entity)
}

/// `createWithOwnerAndTarget`: over the target, as high as its height squared, at most six blocks.
pub fn summoned_position(target: [f64; 3], height: f32) -> [f64; 3] {
    let [x, y, z] = target;
    [x, lifted(y, f64::from(height)), z]
}

fn lifted(y: f64, height: f64) -> f64 {
    (y + height * height).min(y + MAX_LIFT)
}

impl IceChunk {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(owner) = self.owner {
            put(OWNER_KEY, Tag::from_uuid(owner));
        }
        if let Some(target) = self.target {
            put(TARGET_KEY, Tag::from_uuid(target));
        }
        put(FALL_KEY, Tag::Int(ticks_until_fall(data)));
        put(IDLE_KEY, Tag::Int(data.int(slot(IDLE_TICKS))));
    }

    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) {
        self.owner = input.read(OWNER_KEY, uuid);
        self.target = input.read(TARGET_KEY, uuid);
        data.set(slot(TICKS_UNTIL_FALL), EntityValue::Int(input.int_or(FALL_KEY, LOADED_FALL)));
        data.set(slot(IDLE_TICKS), EntityValue::Int(input.int_or(IDLE_KEY, LOADED_IDLE)));
    }
}

/// What the chunk's tick needs to know of its target, as `getTarget` finds it in the level.
pub struct Target {
    pub position: [f64; 3],
    pub height: f32,
    pub alive: bool,
    pub moving: bool,
    pub creative_or_spectator: bool,
}

impl Target {
    pub fn of(position: [f64; 3], height: f32, alive: bool, delta: [f64; 3], creative_or_spectator: bool) -> Target {
        let [x, y, z] = delta;
        Target { position, height, alive, moving: x * x + y * y + z * z >= STILL, creative_or_spectator }
    }
}

fn chunk_mut(entity: &mut Entity) -> &mut IceChunk {
    match &mut entity.behavior {
        crate::game::entities::entity::Behavior::Fnf(fnf) => match fnf.as_mut() {
            super::FnfEntity::IceChunk(chunk) => chunk,
        },
        _ => unreachable!("only ice chunks tick as ice chunks"),
    }
}

pub fn target_of(entity: &Entity) -> Option<u128> {
    match &entity.behavior {
        crate::game::entities::entity::Behavior::Fnf(fnf) => match fnf.as_ref() {
            super::FnfEntity::IceChunk(chunk) => chunk.target,
        },
        _ => None,
    }
}

fn sound(entity: &Entity, name: &str) -> Option<Effect> {
    let pitch = super::random::generate_float(PITCH.0, PITCH.1);
    if entity.data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: crate::game::sounds::sound_id(name).into(), volume: 1.0, pitch, position: entity.body.position };
    Some(Effect::Sound(step, NEUTRAL))
}

/// `customDiscard`: it shatters with a sound and blue ice particles, and is gone.
fn shatter(entity: &mut Entity, effects: &mut Vec<Effect>) {
    effects.extend(sound(entity, HIT_SOUND));
    let Some(ice) = calcite_data::Block::from_name(BLUE_ICE).map(|block| block.default_state()) else {
        return;
    };
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    for _ in 0..HIT_PARTICLES {
        let [x, y, z] = entity.body.position;
        let random = &mut entity.random;
        let px = x + width * (2.0 * random.next_double() - 1.0) * 0.5;
        let py = y + height * random.next_double() + 0.5;
        let pz = z + width * (2.0 * random.next_double() - 1.0) * 0.5;
        effects.push(Effect::BlockParticles(ice, [px, py, pz], [0.0; 3], 0.0));
    }
    effects.push(Effect::Discard);
}

/// `tick`: after the entity's own, its sounds come at ten and forty ticks old. While it hangs it follows a moving
/// target; once its time is up it falls, faster each tick, and lands or gives up after 30 seconds.
pub fn tick(entity: &mut Entity, place: &Place, target: Option<Target>, effects: &mut Vec<Effect>) {
    entity.base_tick(&place.world.levels[place.level], effects);
    let lifetime = chunk_mut(entity).lifetime;
    if lifetime == SUMMON_SOUND_AT {
        effects.extend(sound(entity, SUMMON_SOUND));
    } else if lifetime == AMBIENT_SOUND_AT {
        effects.extend(sound(entity, AMBIENT_SOUND));
    }
    chunk_mut(entity).lifetime += 1;
    let physique = entity.physique(0.0, 0.0);
    if let Some(target) = target {
        if target.creative_or_spectator {
            shatter(entity, effects);
            return;
        }
        if ticks_until_fall(&entity.data) > 0 && target.alive && target.moving {
            let [tx, ty, tz] = target.position;
            let goal = [tx, lifted(ty, f64::from(target.height)), tz];
            let [x, y, z] = entity.body.position;
            let direction = super::barnacle::normalized([goal[0] - x, goal[1] - y, goal[2] - z]);
            entity.body.delta = direction.map(|axis| axis * FOLLOW_SPEED);
            let delta = entity.body.delta;
            entity.body.move_by(place, &physique, delta);
        }
    }
    let fall = ticks_until_fall(&entity.data);
    if fall > 0 {
        entity.data.set(slot(TICKS_UNTIL_FALL), EntityValue::Int(fall - 1));
        return;
    }
    entity.body.push([0.0, FALL, 0.0]);
    let delta = entity.body.delta;
    entity.body.move_by(place, &physique, delta);
    if entity.body.vertical_collision() {
        let owner = chunk_mut(entity).owner;
        let area = entity.bounding_box().inflate(HIT_REACH);
        effects.push(Effect::Fnf(Box::new(super::FnfEffect::IceChunkHit(Hit { area, owner }))));
        shatter(entity, effects);
    } else if chunk_mut(entity).lifetime > MAX_LIFETIME {
        shatter(entity, effects);
    }
}
