//! Friends & Foes' wildfire (`WildfireEntity`): the citadel's fiery `Monster`, shielded four times over. Shields soak
//! up its damage, a quarter of its health breaks one (and hits back), and one grows back every 15 seconds left in
//! peace. It fights with barrages of shield debris, a shockwave about it, and blazes it summons; on cooldown from all
//! three it runs away.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_data::damage_type_ids::{GENERIC, GENERIC_KILL, IN_FIRE};
use calcite_data::{BlockState, entity_data_layout, entity_type_id};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;

pub const WILDFIRE: &str = "friendsandfoes:wildfire";
pub const CLASS_NAME: &str = "WildfireEntity";
const OWNER: &str = "WildfireEntity";
const SHIELDS: &str = "ACTIVE_SHIELDS_COUNT";
const REGENERATION: &str = "TICKS_UNTIL_SHIELD_REGENERATION";
const BLAZES: &str = "SUMMONED_BLAZES_COUNT";
const SHIELDS_KEY: &str = "ActiveShieldsCount";
const REGENERATION_KEY: &str = "TicksUntilShieldRegeneration";
const BLAZES_KEY: &str = "SummonedBlazesCount";
pub const EXPERIENCE: i32 = 10;
pub const MAX_SHIELDS: i32 = 4;
const SHIELD_REGENERATION: i32 = 300;
pub const MAX_BLAZES: i32 = 2;
/// `hurtServer`: a quarter of its health breaks a shield, which hits back for 8.
const SHIELD_BREAK_SHARE: f32 = 0.25;
pub const SHIELD_RETORT: f32 = 8.0;
pub const ALLIES: &str = "friendsandfoes:wildfire_allies";
const AMBIENT: &str = "friendsandfoes:entity.wildfire.ambient";
const HURT: &str = "friendsandfoes:entity.wildfire.hurt";
const DEATH: &str = "friendsandfoes:entity.wildfire.death";
const STEP: &str = "friendsandfoes:entity.wildfire.step";
pub const SHOOT: &str = "friendsandfoes:entity.wildfire.shoot";
pub const SHOCKWAVE: &str = "friendsandfoes:entity.wildfire.shockwave";
const SHIELD_BREAK: &str = "friendsandfoes:entity.wildfire.shield_break";
pub const SUMMON_BLAZE: &str = "friendsandfoes:entity.wildfire.summon_blaze";
/// `BlazeEntityMixin`'s save key.
pub const BLAZE_WILDFIRE_KEY: &str = "WildfireUuid";
pub const DEBRIS_IMPACT: &str = "friendsandfoes:entity.shield_debris.impact";
const STEP_VOLUME: f32 = 0.15;
/// `aiStep`: it falls slowly.
const FALL_DRAG: f64 = 0.6f32 as f64;

#[derive(Default)]
pub struct Wildfire {
    /// `damageAmountCounter`, what its shields have soaked since the last broke. No save keeps it.
    pub damage_counter: f32,
}

pub fn kind() -> Option<usize> {
    entity_type_id(WILDFIRE)
}

fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the wildfire slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a wildfire exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the wildfire has {field} in its entity data")) as u8
    })
}

pub fn pose_slot() -> u8 {
    slot("ENTITY_POSE")
}

pub fn is_wildfire(entity: &Entity) -> bool {
    kind() == Some(entity.kind)
}

fn wildfire_mut(entity: &mut Entity) -> Option<&mut Wildfire> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Fnf(fnf) => fnf.wildfire_mut(),
            _ => None,
        },
        _ => None,
    }
}

pub fn shields(data: &SynchedData) -> i32 {
    data.int(slot(SHIELDS))
}

fn set_shields(data: &mut SynchedData, shields: i32) {
    data.set(slot(SHIELDS), EntityValue::Int(shields));
}

fn regeneration(data: &SynchedData) -> i32 {
    data.int(slot(REGENERATION))
}

fn set_regeneration(data: &mut SynchedData, ticks: i32) {
    data.set(slot(REGENERATION), EntityValue::Int(ticks));
}

pub fn summoned_blazes(data: &SynchedData) -> i32 {
    data.int(slot(BLAZES))
}

pub fn blazes_value(count: i32) -> (u8, EntityValue) {
    (slot(BLAZES), EntityValue::Int(count))
}

/// The constructor: it walks through fire and lava but not water.
pub fn constructed(mob: &mut MobState) {
    let malus = &mut mob.navigation.malus;
    malus.set(PathType::Water, -1.0);
    malus.set(PathType::Lava, 8.0);
    malus.set(PathType::Fire, 0.0);
    malus.set(PathType::FireInNeighbor, 0.0);
    malus.set(PathType::WaterBorder, -1.0);
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => AMBIENT,
        Voice::Hurt => HURT,
        Voice::Death => DEATH,
        Voice::Step | Voice::Eat => return None,
    };
    Some(sound_id(name))
}

/// `playStepSound`: its own, as loud as the block it treads or what lies in it.
pub fn step(state: BlockState, above: BlockState, position: [f64; 3]) -> Option<Footstep> {
    if state.is_liquid_block() {
        return None;
    }
    let sounding = if above.has_inside_step_sound() { above } else { state };
    let sounds = sounding.sounds();
    Some(Footstep { sound: sound_id(STEP).into(), volume: sounds.volume * STEP_VOLUME, pitch: sounds.pitch, position })
}

/// A sound at its voice: `playSound(sound, getSoundVolume(), getVoicePitch())`.
pub fn voiced(entity: &mut Entity, sound: &str) -> Option<Effect> {
    let voicing = super::super::state(entity)?.voicing();
    super::super::voice::sound_effect(&entity.data, &mut entity.random, entity.body.position, sound_id(sound), &voicing)
}

/// `WildfireEntity.tick`, before the entity's own: gone if the config turns it off. It draws for the ground particles
/// only a client shows; a server never moves its walk animation, so it always counts as standing still.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_wildfire(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_wildfire {
        effects.push(Effect::Discard);
    }
    entity.random.next_int_bounded(1);
}

/// `WildfireEntity.tick`, after the entity's own: a shield grows back every 15 seconds.
pub fn tick_end(entity: &mut Entity) {
    if !is_wildfire(entity) {
        return;
    }
    let ticks = regeneration(&entity.data) - 1;
    set_regeneration(&mut entity.data, ticks);
    if ticks == 0 {
        let shields = shields(&entity.data);
        if shields < MAX_SHIELDS {
            set_shields(&mut entity.data, shields + 1);
        }
        set_regeneration(&mut entity.data, SHIELD_REGENERATION);
    }
}

/// `aiStep`, before the mob's own: it falls slowly.
pub fn ai_step_start(entity: &mut Entity) {
    if !is_wildfire(entity) {
        return;
    }
    let [dx, dy, dz] = entity.body.delta;
    if !entity.body.on_ground && dy < 0.0 {
        entity.body.delta = [dx, dy * FALL_DRAG, dz];
    }
}

/// Whether a kind is one of the wildfire's allies, whom its debris and shockwave spare.
pub fn is_ally(kind: usize) -> bool {
    super::super::in_entity_tag(kind, ALLIES)
}

/// `WildfireShieldDebrisEntity.playImpactSound`: at F&F's static random's pitch, drawn even when silent.
pub fn debris_impact() -> (&'static str, f32) {
    (DEBRIS_IMPACT, 0.95 + super::random::generate_float(0.95, 1.05))
}

/// `considersEntityAsAlly`, its own part: a wildfire's allies with no team of their own.
pub fn allied(kind: usize, other: usize, teamless: bool) -> bool {
    Some(kind) == self::kind() && teamless && super::super::in_entity_tag(other, ALLIES)
}

/// `hurtServer`. A generic or killing blow is a plain hurt. Fire it stands in and its allies don't hurt it. While its
/// shields hold they soak the damage, and each quarter of its health breaks one, which hits a living attacker back;
/// any hurt puts its shields' regrowth back.
pub fn hurt(entity: &mut Entity, source: &DamageSource, amount: f32, place: &super::super::Place, effects: &mut Vec<Effect>) -> Option<bool> {
    if !is_wildfire(entity) {
        return None;
    }
    let plain = source.kind == GENERIC.get() && source.causing.is_none() && source.direct.is_none() || source.kind == GENERIC_KILL.get();
    if plain {
        return None;
    }
    let attacker = source.causing.as_ref();
    if source.kind == IN_FIRE.get() || attacker.is_some_and(|attacker| super::super::in_entity_tag(attacker.kind, ALLIES)) {
        return Some(false);
    }
    let mut amount = amount;
    if shields(&entity.data) > 0 {
        let threshold = super::super::state(entity).map_or(0.0, |mob| mob.living.max_health()) * SHIELD_BREAK_SHARE;
        let counter = wildfire_mut(entity).map_or(0.0, |wildfire| {
            wildfire.damage_counter += amount;
            wildfire.damage_counter
        });
        if counter >= threshold {
            let shields = shields(&entity.data);
            set_shields(&mut entity.data, shields - 1);
            effects.extend(voiced(entity, SHIELD_BREAK));
            if let Some(wildfire) = wildfire_mut(entity) {
                wildfire.damage_counter = 0.0;
            }
            if let Some(attacker) = attacker.filter(|attacker| attacker.living) {
                effects.push(Effect::Fnf(Box::new(super::FnfEffect::ShieldRetort { target: attacker.entity_id })));
            }
        }
        amount = 0.0;
    }
    set_regeneration(&mut entity.data, SHIELD_REGENERATION);
    let hurt = super::super::hurt::hurt_server(entity, source, amount, place, effects);
    if hurt && let Some(attacker) = attacker.filter(|attacker| attacker.living) {
        super::wildfire_brain::on_attacked(entity, attacker.entity_id, effects);
    }
    Some(hurt)
}

impl Wildfire {
    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(SHIELDS_KEY, Tag::Int(shields(data)));
        put(REGENERATION_KEY, Tag::Int(regeneration(data)));
        put(BLAZES_KEY, Tag::Int(summoned_blazes(data)));
    }

    pub fn load(tag: &Compound, data: &mut SynchedData) {
        set_shields(data, tag.int(SHIELDS_KEY).unwrap_or(MAX_SHIELDS));
        set_regeneration(data, tag.int(REGENERATION_KEY).unwrap_or(SHIELD_REGENERATION));
        data.set(slot(BLAZES), EntityValue::Int(tag.int(BLAZES_KEY).unwrap_or(0)));
    }
}

/// A blaze's `die`, F&F's part, before anything: the wildfire that summoned it, which may summon another.
pub fn blaze_death(entity: &Entity) -> Option<Effect> {
    let Behavior::Mob(mob) = &entity.behavior else {
        return None;
    };
    let MobKind::Nether(super::super::nether::Nether::Blaze(blaze)) = &mob.kind else {
        return None;
    };
    blaze.wildfire.map(|wildfire| Effect::Fnf(Box::new(super::FnfEffect::BlazeDied { wildfire })))
}

/// The wildfire's side of a blaze's death.
pub fn blaze_died(wildfire: &mut Entity) {
    if !is_wildfire(wildfire) {
        return;
    }
    let count = summoned_blazes(&wildfire.data);
    wildfire.data.set(slot(BLAZES), EntityValue::Int(count - 1));
}
