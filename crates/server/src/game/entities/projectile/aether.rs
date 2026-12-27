//! The Aether's projectiles: the crystals (`AbstractCrystal`), the zephyr's snowball, and what the thrown hammer keeps.
//! What they do to whom they hit is in `game/aether_shots.rs`.

use calcite_data::Direction;
use calcite_java::mth::{cos, floor, sin};
use calcite_nbt::Tag;
use calcite_physics::HitResult;
use calcite_random::RandomSource;

use super::flight::{self, Airspace, Candidate, Hit, Party, normalize};
use super::{Throwable, block_impact, collision_context, state, state_of};
use crate::game::aether_shots::ShotHit;
use crate::game::entities::level_airspace::{LevelAirspace, PlayerMark, alive};
use crate::game::entities::members::Member;
use crate::game::entities::mob::aether::AetherEffect;
use crate::game::entities::mob::aether::boss::boss;
use crate::game::entities::mob::aether::sun_spirit::is_sun_spirit;
use crate::game::entities::mob::sound_id;
use crate::game::entities::tick::Effect;
use crate::game::entities::{Entities, Entity, projectile_land, shot};
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;
use crate::game::value_input::Input;
use crate::world::World;

const CRYSTAL_LIFE: i32 = 300;
const ICE_LIFE: i32 = 500;
const SNOWBALL_LIFE: i32 = 400;
const HAMMER_LIFE: i32 = 500;
const CLOUD_DRAG: f64 = 0.99_f32 as f64;
const TURN_SPEED: f32 = 0.2;
const SNOWBALL_INERTIA: f32 = 0.95;
const WATER_INERTIA: f32 = 0.8;
const THUNDER_DRAG: f64 = 0.9;
const THUNDER_PULL: f64 = 0.02;
const THUNDER_AIM: f64 = 0.1;
const THUNDER_RECOIL: f64 = 0.1;
const PEACEFUL: u8 = 0;
const FULL_TURN: f32 = 360.0;
const ICE_THROW: f64 = 0.2;
const FIRE_THROW: (f64, f64) = (0.5, 0.45);

/// What one of the Aether's projectiles knows besides what any does.
#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub ticks_in_air: i32,
    /// The way a fire or ice crystal goes on, whatever slows it.
    pub power: [f64; 3],
    /// Whether an ice crystal was struck, and so breaks at the next wall.
    pub attacked: bool,
    /// Whom a thunder crystal follows, by entity id.
    pub target: Option<i32>,
}

impl Throwable {
    pub fn crystal(self) -> bool {
        matches!(self, Throwable::CloudCrystal | Throwable::FireCrystal | Throwable::IceCrystal | Throwable::ThunderCrystal)
    }

    /// Whether it keeps a `Shot`: all but the knife.
    pub fn keeps_shot(self) -> bool {
        self.crystal() || matches!(self, Throwable::ZephyrSnowball | Throwable::HammerProjectile)
    }

    /// Whether players can strike it: `isPickable`.
    pub fn struck_by_hand(self) -> bool {
        matches!(self, Throwable::FireCrystal | Throwable::IceCrystal | Throwable::ThunderCrystal)
    }

    pub fn break_sound(self) -> Option<&'static str> {
        match self {
            Throwable::CloudCrystal => Some("aether:entity.cloud_crystal.explode"),
            Throwable::FireCrystal => Some("aether:entity.fire_crystal.explode"),
            Throwable::IceCrystal => Some("aether:entity.ice_crystal.explode"),
            Throwable::ThunderCrystal => Some("aether:entity.thunder_crystal.explode"),
            _ => None,
        }
    }

    /// `getExplosionParticle`.
    pub fn break_particle(self) -> Option<&'static str> {
        match self {
            Throwable::FireCrystal => Some("minecraft:flame"),
            _ => self.crystal().then_some("aether:frozen"),
        }
    }

    fn life(self) -> i32 {
        if self == Throwable::IceCrystal { ICE_LIFE } else { CRYSTAL_LIFE }
    }
}

impl Shot {
    pub fn load(&mut self, throwable: Throwable, input: &mut Input) {
        self.ticks_in_air = input.int_or("TicksInAir", 0);
        match throwable {
            Throwable::FireCrystal => self.power = [input.double_or("XSpeed", 0.0), input.double_or("YSpeed", 0.0), input.double_or("ZSpeed", 0.0)],
            Throwable::IceCrystal => {
                self.power = [input.double_or("XSpeed", 0.0), 0.0, input.double_or("ZSpeed", 0.0)];
                self.attacked = input.boolean_or("Attacked", false);
            }
            Throwable::ThunderCrystal => self.target = input.tag.get("Target").map(|_| input.int_or("Target", 0)),
            _ => {}
        }
    }

    pub fn save(&self, throwable: Throwable, put: &mut impl FnMut(&str, Tag)) {
        put("TicksInAir", Tag::Int(self.ticks_in_air));
        let [x, y, z] = self.power.map(Tag::Double);
        match throwable {
            Throwable::FireCrystal => {
                put("XSpeed", x);
                put("YSpeed", y);
                put("ZSpeed", z);
            }
            Throwable::IceCrystal => {
                put("XSpeed", x);
                put("ZSpeed", z);
                put("Attacked", Tag::Byte(i8::from(self.attacked)));
            }
            Throwable::ThunderCrystal => {
                if let Some(target) = self.target {
                    put("Target", Tag::Int(target));
                }
            }
            _ => {}
        }
    }
}

pub fn shot_of(entity: &Entity) -> Option<(Throwable, &Shot)> {
    match &entity.behavior {
        crate::game::entities::Behavior::Projectile(projectile) => Some((projectile.throwable, projectile.aether.as_deref()?)),
        _ => None,
    }
}

pub fn shot_mut(entity: &mut Entity) -> Option<(Throwable, &mut Shot)> {
    match &mut entity.behavior {
        crate::game::entities::Behavior::Projectile(projectile) => Some((projectile.throwable, projectile.aether.as_deref_mut()?)),
        _ => None,
    }
}

/// The constructors that a boss throws a crystal with, from where it stands.
pub fn throw(entity: &mut Entity, ([x, y, z], eye_height): ([f64; 3], f64), target: Option<i32>) {
    let Some((throwable, _)) = shot_of(entity) else {
        return;
    };
    let mut turn = || {
        let angle = f64::from(entity.random.next_float() * FULL_TURN);
        (f64::from(sin(angle)), f64::from(cos(angle)))
    };
    let (power, up) = match throwable {
        Throwable::ThunderCrystal => ([0.0; 3], eye_height),
        Throwable::IceCrystal => {
            let (x, z) = turn();
            ([x * ICE_THROW, 0.0, -z * ICE_THROW], 0.0)
        }
        _ => {
            let (x, z) = turn();
            let rise = turn().0 * FIRE_THROW.1;
            let level = 1.0 - rise.abs();
            ([x * FIRE_THROW.0 * level, rise, -z * FIRE_THROW.0 * level], 1.0)
        }
    };
    entity.body.set_position([x, y + up, z]);
    entity.body.delta = power;
    if let Some((_, own)) = shot_mut(entity) {
        own.power = power;
        own.target = target;
    }
}

/// Who is about while one of these flies.
pub struct Sky<'a> {
    pub airspace: &'a LevelAirspace<'a>,
    pub store: &'a Entities,
    pub players: &'a [PlayerMark],
    pub world: (&'a World, usize),
}

impl Sky<'_> {
    fn position(&self, member: Member) -> Option<[f64; 3]> {
        match member {
            Member::Player(connection) => self.players.iter().find(|mark| mark.connection == connection).map(|mark| mark.position),
            Member::Entity(id) => self.store.get(id).map(|entity| entity.body.position),
        }
    }

    /// Where the living entity with an id has its feet and eyes.
    fn living(&self, id: i32) -> Option<([f64; 3], f64)> {
        if let Some(mark) = self.players.iter().find(|mark| mark.entity_id == id) {
            return mark.alive.then_some((mark.position, mark.eye[1]));
        }
        let entity = self.store.get(id).filter(|entity| alive(entity))?;
        Some((entity.body.position, entity.body.position[1] + f64::from(entity.size().eye_height)))
    }

    /// Whether the boss that threw it has nobody left in its room.
    fn owner_deserted(&self, owner: Option<u128>) -> bool {
        let boss = owner.and_then(|owner| self.store.entity_with_uuid(owner)).and_then(|id| self.store.get(id)).filter(|entity| is_sun_spirit(entity)).and_then(boss);
        boss.and_then(|boss| boss.room.as_ref()).is_some_and(|room| room.players.is_empty())
    }

    fn owner_lives(&self, owner: Option<u128>) -> bool {
        owner.is_some_and(|owner| match self.players.iter().find(|mark| mark.uuid == owner) {
            Some(mark) => mark.alive,
            None => self.store.entity_with_uuid(owner).and_then(|id| self.store.get(id)).is_some_and(alive),
        })
    }
}

/// `playSound` from the crystal itself.
fn crack(entity: &Entity, effects: &mut Vec<Effect>) {
    if let Some(sound) = state_of(entity).throwable.break_sound().filter(|_| !entity.silent()) {
        effects.push(Effect::Sound(Footstep { sound: sound_id(sound).into(), volume: 1.0, pitch: 1.0, position: entity.body.position }, NEUTRAL));
    }
}

fn hit_on_way(entity: &Entity, airspace: &LevelAirspace, owner: Option<&Party<Member>>) -> Hit<Member> {
    let left_owner = state_of(entity).left_owner;
    let owner_root = owner.map(|party| party.root);
    let can_hit = |candidate: &Candidate<Member>| left_owner || owner_root.is_none_or(|root| root != candidate.root);
    let context = collision_context(entity);
    flight::hit_on_move(airspace, (entity.body.position, entity.body.delta), &entity.bounding_box(), flight::margin(entity.tick_count), &context, can_hit)
}

/// `Projectile.onHit` up to what the kind itself does.
fn struck(entity: &Entity, hit: &Hit<Member>, airspace: &LevelAirspace, effects: &mut Vec<Effect>) {
    let owner = state_of(entity).owner;
    effects.extend(airspace.redirect(hit, owner));
    if let HitResult::Entity(struck) = hit {
        let hit = ShotHit { target: struck.entity.target, kind: struck.entity.kind, shot: state_of(entity).throwable, owner, position: entity.body.position, delta: entity.body.delta };
        effects.push(Effect::Aether(Box::new(AetherEffect::ShotHit(Box::new(hit)))));
    }
}

/// `AbstractCrystal.tick`.
pub fn tick_crystal(entity: &mut Entity, sky: &Sky, party: Option<&Party<Member>>, effects: &mut Vec<Effect>) {
    let throwable = state(entity).throwable;
    let (world, level) = sky.world;
    if throwable == Throwable::ThunderCrystal && world.difficulty == PEACEFUL {
        effects.push(Effect::Discard);
        return;
    }
    let owner = state(entity).owner;
    if !state(entity).has_been_shot {
        effects.push(shot(entity, owner));
        state(entity).has_been_shot = true;
    }
    if !state(entity).left_owner {
        let left = flight::left_party(party, &entity.bounding_box(), entity.body.delta);
        state(entity).left_owner = left;
    }
    entity.base_tick(&world.levels[level], effects);
    let aloft = !entity.body.on_ground;
    let Some((_, own)) = shot_mut(entity) else {
        return;
    };
    own.ticks_in_air += i32::from(aloft);
    let spent = own.ticks_in_air > throwable.life();
    if spent {
        effects.push(Effect::Discard);
    }
    let hit = hit_on_way(entity, sky.airspace, party);
    if !matches!(hit, HitResult::Miss(_)) {
        struck(entity, &hit, sky.airspace, effects);
        match &hit {
            HitResult::Block(block) => match throwable {
                Throwable::FireCrystal | Throwable::IceCrystal => bounce(entity, block.direction, effects),
                _ => {
                    effects.push(block_impact(entity, block));
                    if throwable == Throwable::CloudCrystal {
                        effects.push(Effect::Discard);
                    }
                }
            },
            HitResult::Entity(struck) if throwable == Throwable::ThunderCrystal => {
                if let Some(at) = sky.position(struck.entity.target).filter(|_| sky.living_member(struck.entity.target, owner)) {
                    recoil(entity, THUNDER_RECOIL, at);
                }
            }
            _ => {}
        }
        effects.extend(projectile_land(entity, &hit, &world.levels[level]));
    }
    let position = entity.body.position;
    entity.apply_block_effects(world, level, position, effects);
    if throwable == Throwable::ThunderCrystal {
        chase(entity, sky, spent, effects);
        return;
    }
    if throwable == Throwable::FireCrystal && (!sky.owner_lives(owner) || sky.owner_deserted(owner)) {
        crack(entity, effects);
        effects.push(Effect::Discard);
    }
    // One that is gone has burst where it was, before this move.
    if effects.iter().any(|effect| matches!(effect, Effect::Discard)) {
        return;
    }
    let delta = entity.body.delta;
    entity.body.rotation = flight::turned(entity.body.rotation, delta);
    entity.body.position = std::array::from_fn(|axis| position[axis] + delta[axis]);
    if throwable == Throwable::CloudCrystal {
        entity.body.delta = delta.map(|axis| axis * CLOUD_DRAG);
    }
}

impl Sky<'_> {
    /// Whether a crystal harms whom it hit: someone living who isn't its owner.
    fn living_member(&self, member: Member, owner: Option<u128>) -> bool {
        match member {
            Member::Player(connection) => self.players.iter().any(|mark| mark.connection == connection && Some(mark.uuid) != owner),
            Member::Entity(id) => self.store.get(id).is_some_and(|entity| matches!(entity.behavior, crate::game::entities::Behavior::Mob(_)) && Some(entity.uuid) != owner),
        }
    }
}

/// `onHitBlock` of a fire or ice crystal, which turn back where they came from. A struck ice crystal breaks.
fn bounce(entity: &mut Entity, side: Direction, effects: &mut Vec<Effect>) {
    let Some((throwable, own)) = shot_mut(entity) else {
        return;
    };
    let ice = throwable == Throwable::IceCrystal;
    if ice && own.attacked {
        effects.push(Effect::Aether(Box::new(AetherEffect::ShotShatters(entity.body.position))));
        effects.push(Effect::Discard);
        return;
    }
    let normal = side.offset();
    for axis in 0..3 {
        if normal[axis] != 0 && !(ice && axis == 1) {
            own.power[axis] = -own.power[axis];
        }
    }
    let [x, y, z] = own.power;
    entity.body.delta = [x, if ice { 0.0 } else { y }, z];
    entity.sync_velocity = true;
}

/// `ThunderCrystal.knockback`, away from a place.
pub fn recoil(entity: &mut Entity, strength: f64, from: [f64; 3]) {
    let away = normalize(std::array::from_fn(|axis| entity.body.position[axis] - from[axis]));
    entity.body.needs_sync = true;
    entity.body.delta = std::array::from_fn(|axis| entity.body.delta[axis] / 2.0 + away[axis] * strength);
}

/// `ThunderCrystal.tickMovement`: after its target, and lightning at the end of it.
fn chase(entity: &mut Entity, sky: &Sky, spent: bool, effects: &mut Vec<Effect>) {
    let (world, level) = sky.world;
    let owner = state(entity).owner;
    let target = shot_of(entity).and_then(|(_, own)| own.target).and_then(|target| sky.living(target));
    match target.filter(|_| sky.owner_lives(owner)) {
        None => {
            crack(entity, effects);
            effects.push(Effect::Discard);
        }
        Some(_) if spent => {
            effects.push(Effect::Aether(Box::new(AetherEffect::ShotCallsLightning { at: entity.body.position, owner })));
            crack(entity, effects);
        }
        Some((feet, eye)) => {
            let [x, y, z] = entity.body.position;
            let towards = normalize([feet[0] - x, (eye - THUNDER_AIM) - y, feet[2] - z]);
            entity.body.delta = std::array::from_fn(|axis| entity.body.delta[axis] * THUNDER_DRAG + towards[axis] * THUNDER_PULL);
        }
    }
    let position = entity.body.position;
    entity.apply_block_effects(world, level, position, effects);
    if effects.iter().any(|effect| matches!(effect, Effect::Discard)) {
        return;
    }
    entity.body.position = std::array::from_fn(|axis| position[axis] + entity.body.delta[axis]);
}

/// `ZephyrSnowball.tick`, which leaves out all an entity's tick does besides.
pub fn tick_snowball(entity: &mut Entity, sky: &Sky, party: Option<&Party<Member>>, effects: &mut Vec<Effect>) {
    let (world, level) = sky.world;
    let aloft = !entity.body.on_ground;
    if let Some((_, own)) = shot_mut(entity) {
        own.ticks_in_air += i32::from(aloft);
        if own.ticks_in_air > SNOWBALL_LIFE {
            effects.push(Effect::Discard);
        }
    }
    let position = entity.body.position;
    let owner = state(entity).owner;
    let orphaned = party.is_some() && !sky.owner_lives(owner);
    if orphaned || !world.levels[level].has_chunk_at(position.map(floor)) {
        effects.push(Effect::Discard);
        return;
    }
    let hit = hit_on_way(entity, sky.airspace, party);
    let repelled = match &hit {
        HitResult::Entity(struck) => super::repelled(entity, &struck.entity),
        _ => None,
    };
    if let Some(repelled) = repelled {
        effects.extend(repelled);
    } else if !matches!(hit, HitResult::Miss(_)) {
        struck(entity, &hit, sky.airspace, effects);
        if let HitResult::Block(block) = &hit {
            effects.push(block_impact(entity, block));
        }
        effects.extend(projectile_land(entity, &hit, &world.levels[level]));
        effects.push(Effect::Discard);
    }
    entity.apply_block_effects(world, level, position, effects);
    let delta = entity.body.delta;
    entity.body.rotation = flight::towards_movement(entity.body.rotation, delta, TURN_SPEED);
    let inertia = f64::from(if entity.in_water() { WATER_INERTIA } else { SNOWBALL_INERTIA });
    let (acceleration, direction) = (state(entity).acceleration, normalize(delta));
    entity.body.delta = std::array::from_fn(|axis| (delta[axis] + direction[axis] * acceleration) * inertia);
    entity.body.position = std::array::from_fn(|axis| position[axis] + delta[axis]);
}

/// The end of `HammerProjectile.tick`.
pub fn tick_hammer(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let aloft = !entity.body.on_ground;
    if let Some((_, own)) = shot_mut(entity) {
        own.ticks_in_air += i32::from(aloft);
        if own.ticks_in_air > HAMMER_LIFE {
            effects.push(Effect::Discard);
        }
    }
}
