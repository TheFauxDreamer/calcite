//! `SunSpirit`: the lord of the Gold Dungeon, who flies about his room throwing crystals until his own ice is thrown
//! back at him. His death ends the Aether's eternal day.

use calcite_ai::{Flag, Flags, Goal, LookAtPlayerGoal, MoveStyle, PlayerGlimpse, rotate_if_necessary};
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::damage_tags::BYPASSES_INVULNERABILITY;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{Block, damage_type_id};
use calcite_java::mth;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{EntityValue, SimpleParticles};
use calcite_random::RandomSource;

use super::super::hurt::Place;
use super::super::interact::{Interacted, Interactor};
use super::super::view::MobCtx;
use super::super::{MobState, health, state_mut};
use super::boss::{self, Boss, Voice};
use super::{Aether, AetherEffect, aether, aether_mut, names};
use crate::game::Game;
use crate::game::aether_shots::ShotHit;
use crate::game::entities::data::{NO_GRAVITY, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::projectile::Throwable;
use crate::game::entities::projectile::aether::shot_of;
use crate::game::entities::tick::Effect;
use crate::game::entities::{Behavior, Member, create_entity};
use crate::game::play::{DamageSource, PlayListener};
use crate::game::text::Text;
use crate::messages::ConnectionId;
use crate::modded::aether::config::config;
use crate::modded::aether::time::AetherTime;

pub const SUN_SPIRIT: &str = "aether:sun_spirit";
pub const BOSS_NAME: u8 = 18;
const FROZEN: u8 = 16;
const FROZEN_DURATION: u8 = 17;
const WEAK_MESSAGE: u8 = 19;
const UNBREAKABLE: &str = "aether:sun_spirit_unbreakable";
const DAMAGE_TYPES: &str = "minecraft:damage_type";
const IS_COLD: &str = "aether:is_cold";
const INCINERATION: &str = "aether:incineration";
const ICE_CRYSTAL: &str = "aether:ice_crystal";
const INTERACT: &str = "aether:entity.sun_spirit.interact";
const ACTIVATE: &str = "aether:entity.sun_spirit.activate";
const SHOOT_FIRE: &str = "aether:entity.sun_spirit.shoot_fire";
const SHOOT_ICE: &str = "aether:entity.sun_spirit.shoot_ice";
const FLAME: &str = "minecraft:flame";
const FIRE: &str = "minecraft:fire";
const LINES: &str = "gui.aether.sun_spirit";
pub const VOLUME: f32 = 3.0;
const FROZEN_SPEED: f64 = 0.3;
const FROZEN_TICKS: i32 = 175;
const BURN_DAMAGE: f32 = 10.0;
const BURN_TICKS: i32 = 160;
const BURN_BELOW: f64 = 2.0;
const BURN_NARROWER: f64 = 0.75;
const CRYSTAL_TOUCH: f64 = 0.1;
const CHAT_TICKS: i32 = 14;
const LAST_LINE: i32 = 9;
const SHORT_LINE: i32 = 10;
const LOOK_DISTANCE: f32 = 40.0;
const SHOOT_TICKS: i32 = 50;
const SHOTS_PER_ICE: i32 = 5;
const FIRE_TICKS: i32 = 35;
const FIRE_BELOW: i32 = 4;
const UPDATE_FIRE: u32 = 1 | 2 | 8;
const COURSE_TICKS: i32 = 20;
const REACH: i32 = 9;
const REACH_IN_WALLS: f64 = 5.0;
const EVAPORATES: (f64, f64) = (3.0, 4.0);
const TURN: f32 = 20.0;
const FULL_TURN: f32 = 360.0;
const SCORCH_PARTICLES: i32 = 5;
const SCORCH_SPEED: f32 = 0.1;

pub struct SunSpirit {
    pub boss: Boss,
    origin: [f64; 3],
    chat_line: i32,
    chat_cooldown: i32,
    speed_modifier: f64,
}

impl Default for SunSpirit {
    fn default() -> SunSpirit {
        SunSpirit { boss: Boss::new("Sun Spirit"), origin: [0.0; 3], chat_line: 0, chat_cooldown: 0, speed_modifier: 1.0 }
    }
}

impl SunSpirit {
    /// How far he goes from his place, either way.
    fn reach(&self) -> i32 {
        self.boss.room.as_ref().map_or(REACH, |room| mth::floor((room.bounds.max[0] - room.bounds.min[0]) / 2.0 - REACH_IN_WALLS))
    }
}

fn spirit(entity: &Entity) -> Option<&SunSpirit> {
    match aether(entity)? {
        Aether::SunSpirit(spirit) => Some(spirit),
        _ => None,
    }
}

fn spirit_mut(entity: &mut Entity) -> Option<&mut SunSpirit> {
    match aether_mut(entity)? {
        Aether::SunSpirit(spirit) => Some(spirit),
        _ => None,
    }
}

pub fn is_sun_spirit(entity: &Entity) -> bool {
    spirit(entity).is_some()
}

fn frozen(data: &SynchedData) -> bool {
    data.boolean(FROZEN)
}

pub fn constructed(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(Rest));
    goals.add_goal(1, Box::new(LookAtPlayerGoal::with(LOOK_DISTANCE, 1.0, false).seeing_invisible()));
    goals.add_goal(2, Box::new(ShootCrystal { interval: SHOOT_TICKS, until_ice: SHOTS_PER_ICE }));
    goals.add_goal(3, Box::new(SummonFire { interval: FIRE_TICKS }));
    goals.add_goal(4, Box::new(FlyAround { rotation: None, course_ticks: 0 }));
    mob.controls.movement.style = MoveStyle::Blank;
}

pub fn constructed_data(data: &mut SynchedData) {
    data.set(NO_GRAVITY, EntityValue::Bool(true));
}

/// `finalizeSpawn`, which leaves a mob's own out: his place is where he appears.
pub fn finalize_spawn(entity: &mut Entity) {
    let name = names::sun_spirit(&mut entity.random);
    boss::set_name(entity, name);
    let position = entity.body.position;
    if let Some(spirit) = spirit_mut(entity) {
        spirit.origin = position;
    }
}

pub fn save(entity: &Entity, put: &mut impl FnMut(&str, Tag)) {
    let Some(spirit) = spirit(entity) else {
        return;
    };
    put("ChatLine", Tag::Int(spirit.chat_line));
    for (axis, key) in ["OffsetX", "OffsetY", "OffsetZ"].into_iter().enumerate() {
        put(key, Tag::Double(spirit.origin[axis] - entity.body.position[axis]));
    }
}

pub fn load(spirit: &mut SunSpirit, tag: &Compound) {
    if tag.get("ChatLine").is_some() {
        spirit.chat_line = tag.get("ChatLine").and_then(Tag::int_value).unwrap_or(0);
    }
    let position: [f64; 3] = match tag.get("Pos") {
        Some(Tag::List(axes)) => std::array::from_fn(|axis| axes.get(axis).and_then(Tag::double_value).unwrap_or(0.0)),
        _ => [0.0; 3],
    };
    let far = tag.get("OffsetX").is_some();
    let offset = ["OffsetX", "OffsetY", "OffsetZ"].map(|key| tag.get(key).filter(|_| far).and_then(Tag::double_value).unwrap_or(0.0));
    spirit.origin = std::array::from_fn(|axis| position[axis] + offset[axis]);
}

pub fn tick_end(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    if place.world.rules.boolean(MOB_GRIEFING) {
        let area = entity.bounding_box().inflate([1.0, 0.0, 1.0]);
        let level = &place.world.levels[place.level];
        let room = spirit(entity).and_then(|spirit| spirit.boss.room.as_ref());
        let [min, max] = [area.min, area.max].map(|corner| corner.map(mth::floor));
        let broken: Vec<[i32; 3]> = boss::blocks_in([min, max]).filter(|pos| boss::breaks(level, *pos, UNBREAKABLE, room)).collect();
        if !broken.is_empty() {
            effects.push(effect(AetherEffect::SunScorches(broken)));
        }
    }
    let reach = f64::from(spirit(entity).map_or(REACH, SunSpirit::reach));
    boss::evaporate(entity, place, ([reach, EVAPORATES.0, reach], [reach, EVAPORATES.1, reach]), None, effects);
    let frozen = frozen(&entity.data);
    if !frozen && health(&entity.data) > 0.0 {
        effects.push(effect(AetherEffect::SunBurns));
    }
    entity.body.rotation[0] = rotate_if_necessary(entity.body.rotation[0], entity.body.head, TURN);
    if let Some(spirit) = spirit_mut(entity) {
        spirit.chat_cooldown -= i32::from(spirit.chat_cooldown > 0);
        spirit.speed_modifier = if frozen { FROZEN_SPEED } else { 1.0 };
    }
}

fn effect(effect: AetherEffect) -> Effect {
    Effect::Aether(Box::new(effect))
}

/// `customServerAiStep` after a boss's: ice that touches him, and how long he stays frozen.
pub fn custom_server_ai_step(mob: &mut MobCtx<'_>) {
    let Some(Aether::SunSpirit(_)) = mob.aether.as_deref() else {
        return;
    };
    let area = mob.me.body.area(mob.me.size).inflate([CRYSTAL_TOUCH; 3]);
    let ice = |id: &i32| {
        mob.store.get(*id).is_some_and(|entity| !entity.removed && matches!(shot_of(entity), Some((Throwable::IceCrystal, _))) && entity.bounding_box().intersects(&area))
    };
    let touching: Vec<i32> = mob.store.search(&area).into_iter().filter(ice).collect();
    if !touching.is_empty() {
        mob.effects.push(effect(AetherEffect::IceTouches(touching)));
        return;
    }
    let left = mob.data.int(FROZEN_DURATION);
    mob.synched.push(thawed(left));
}

/// One tick less of being frozen.
fn thawed(left: i32) -> (u8, EntityValue) {
    if left > 0 { (FROZEN_DURATION, EntityValue::Int(left - 1)) } else { (FROZEN, EntityValue::Bool(false)) }
}

/// `onDungeonPlayerRemoved`: a word to those who died there.
pub fn left(players: &[PlayerGlimpse], effects: &mut Vec<Effect>) {
    for player in players.iter().filter(|player| !player.glimpse.alive) {
        effects.push(boss::tells(player.uuid, says("playerdeath", "red")));
    }
}

fn says(key: &str, color: &str) -> Tag {
    Text::translatable(&format!("{LINES}.{key}"), Vec::new()).color(color).into_tag()
}

/// `mobInteract`, which leaves the rest to a mob's.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let mut done = Interacted::pass();
    if let Some(spirit) = spirit_mut(entity).filter(|spirit| !spirit.boss.fighting() && spirit.chat_cooldown <= 0) {
        spirit.chat_cooldown = CHAT_TICKS;
        done.effects.push(match spirit.boss.reaches(player.position) {
            true => effect(AetherEffect::SunSpeaks(player.uuid)),
            false => boss::too_far(player.uuid),
        });
    }
    done
}

/// `isInvulnerableTo`, which leaves an entity's own out: only cold harms him, or whoever strikes him while he is frozen.
pub fn invulnerable_to(entity: &Entity, source: &DamageSource) -> bool {
    if frozen(&entity.data) {
        let striker = source.causing.as_ref().filter(|causing| causing.living());
        return striker.is_none_or(|striker| calcite_data::entity_types()[striker.kind].name == SUN_SPIRIT);
    }
    !source.is(BYPASSES_INVULNERABILITY) && !calcite_data::tagged(DAMAGE_TYPES, IS_COLD, source.kind as u32)
}

/// `hurtServer` after a mob's: his own ice weakens him, and calls a minion to his side.
pub fn after_hurt(entity: &mut Entity, source: &DamageSource, hurt: bool, effects: &mut Vec<Effect>) {
    let iced = source.direct.as_ref().is_some_and(|direct| calcite_data::entity_types()[direct.kind].name == ICE_CRYSTAL);
    let Some(thrower) = source.causing.as_ref().filter(|causing| causing.living() && iced && hurt && health(&entity.data) > 0.0) else {
        return;
    };
    if entity.data.boolean(WEAK_MESSAGE) {
        effects.push(boss::announces(vec![Text::translatable(&format!("{LINES}.message.attack.weakened"), Vec::new()).into_tag()], None));
        entity.data.set(WEAK_MESSAGE, EntityValue::Bool(false));
    }
    entity.data.set(FROZEN, EntityValue::Bool(true));
    entity.data.set(FROZEN_DURATION, EntityValue::Int(FROZEN_TICKS));
    effects.push(effect(AetherEffect::CallsMinion { at: entity.body.position, target: thrower.entity_id }));
}

/// `die` as it begins.
pub fn dies(entity: &mut Entity) {
    entity.data.set(FROZEN, EntityValue::Bool(true));
}

/// What he says as he dies, before his dungeon opens.
pub fn last_words() -> Vec<Effect> {
    vec![boss::announces(vec![says("dead", "aqua")], None)]
}

/// The day that ends with him.
pub fn day_ends() -> Effect {
    effect(AetherEffect::DayEnds)
}

impl<'a> MobCtx<'a> {
    fn spirit(&mut self) -> &mut SunSpirit {
        match self.aether.as_deref_mut() {
            Some(Aether::SunSpirit(spirit)) => spirit,
            _ => unreachable!("only the sun spirit has a sun spirit's goals"),
        }
    }
}

/// `DoNothingGoal`: he keeps to his place until the fight.
struct Rest;

impl<'a> Goal<MobCtx<'a>> for Rest {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Jump])
    }

    fn trace_name(&self) -> &'static str {
        "DoNothingGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.spirit().boss.fighting()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let origin = mob.spirit().origin;
        mob.me.body.delta = [0.0; 3];
        mob.me.body.set_position(origin);
    }
}

/// `ShootFireballGoal`: every fifth crystal is of ice.
struct ShootCrystal {
    interval: i32,
    until_ice: i32,
}

impl<'a> Goal<MobCtx<'a>> for ShootCrystal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "ShootFireballGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if !mob.spirit().boss.fighting() {
            return false;
        }
        self.interval -= 1;
        self.interval <= 0
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.until_ice -= 1;
        let (shot, sound) = if self.until_ice <= 0 {
            self.until_ice = SHOTS_PER_ICE;
            (Throwable::IceCrystal, SHOOT_ICE)
        } else {
            (Throwable::FireCrystal, SHOOT_FIRE)
        };
        let pitch = mob.level_random.next_float() - mob.level_random.next_float() * 0.2 + 1.2;
        super::own_sound(mob, sound, VOLUME, pitch);
        mob.effects.push(effect(AetherEffect::ShootsCrystal(shot, None)));
        self.interval = SHOOT_TICKS;
    }
}

/// `SummonFireGoal`: fire on the ground below him.
struct SummonFire {
    interval: i32,
}

impl<'a> Goal<MobCtx<'a>> for SummonFire {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "SummonFireGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if !mob.spirit().boss.fighting() {
            return false;
        }
        self.interval -= 1;
        self.interval <= 0
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let [x, y, z] = mob.me.body.position.map(mth::floor);
        let level = &mob.me.world.levels[mob.me.level];
        let empty = |y: i32| level.block([x, y, z]).is_air();
        let ground = (0..FIRE_BELOW).map(|down| y - down).find(|y| empty(*y) && !empty(*y - 1));
        if let Some((y, fire)) = ground.zip(Block::from_name(FIRE)) {
            mob.effects.push(Effect::SetBlock([x, y, z], fire.default_state(), UPDATE_FIRE));
        }
        self.interval = FIRE_TICKS;
    }
}

/// `FlyAroundGoal`: about his place, and back whenever he has come too far from it.
struct FlyAround {
    /// Drawn when he first flies.
    rotation: Option<f32>,
    course_ticks: i32,
}

impl<'a> Goal<MobCtx<'a>> for FlyAround {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "FlyAroundGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.spirit().boss.fighting()
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let mut rotation = *self.rotation.get_or_insert_with(|| mob.random.next_float() * FULL_TURN);
        let spirit = mob.spirit();
        let (origin, reach, modifier) = (spirit.origin, f64::from(spirit.reach()), spirit.speed_modifier);
        let (position, delta) = (mob.me.body.position, mob.me.body.delta);
        let outside = |axis: usize| delta[axis] >= 0.0 && position[axis] >= origin[axis] + reach || delta[axis] <= 0.0 && position[axis] <= origin[axis] - reach;
        let turns = [outside(0), outside(2)];
        if turns[0] {
            rotation = FULL_TURN - rotation;
        }
        if turns[1] {
            rotation = FULL_TURN / 2.0 - rotation;
        }
        let speed = mob.me.living.attributes.value(MOVEMENT_SPEED);
        let heading = f64::from(rotation * mth::DEG_TO_RAD);
        mob.me.body.delta = [f64::from(mth::sin(heading)) * speed * modifier, 0.0, f64::from(-mth::cos(heading)) * speed * modifier];
        self.course_ticks += 1;
        if turns.contains(&true) || self.course_ticks >= COURSE_TICKS {
            if mob.random.next_int_bounded(3) == 0 {
                rotation += mob.random.next_float() - mob.random.next_float() * 60.0;
            }
            rotation = mth::wrap_degrees(rotation);
            self.course_ticks = 0;
        }
        self.rotation = Some(rotation);
    }
}

impl Game {
    /// `breakBlocks`: what is about him goes up in flames.
    pub(in crate::game) fn sun_scorches(&mut self, level: usize, id: i32, blocks: &[[i32; 3]]) {
        for &pos in blocks {
            if !boss::breaks(&self.shared.world.levels[level], pos, UNBREAKABLE, None) {
                continue;
            }
            self.destroy_block_by_mob(level, id, pos);
            let Some(entity) = self.entities[level].get_mut(id) else {
                return;
            };
            let mut spread = || (entity.random.next_double() / 2.0 - entity.random.next_double()) as f32;
            let spread = [spread(), spread(), spread()];
            let position = pos.map(|axis| f64::from(axis) + 0.5);
            let flames = SimpleParticles { particle: calcite_data::particle_id(FLAME), position, spread, speed: [SCORCH_SPEED; 3], count: SCORCH_PARTICLES };
            self.send_nearby_particles(level, position, &flames);
        }
    }

    /// `burnEntities`: whoever is by him or below him burns.
    pub(in crate::game) fn sun_burns(&mut self, level: usize, id: i32) {
        let Some(mut area) = self.entities[level].get(id).map(Entity::bounding_box) else {
            return;
        };
        area.min[1] -= BURN_BELOW;
        for axis in [0, 2] {
            area.min[axis] += BURN_NARROWER;
            area.max[axis] -= BURN_NARROWER;
        }
        for member in self.members_within(level, &area) {
            if member == Member::Entity(id) || !self.is_living(level, member) {
                continue;
            }
            let (Some(culprit), Some(kind)) = (self.mob_culprit(level, id), damage_type_id(INCINERATION)) else {
                return;
            };
            let burning = DamageSource { causing: Some(culprit.clone()), direct: Some(culprit), ..DamageSource::of(kind) };
            self.hurt_member(level, member, &burning, BURN_DAMAGE);
            self.ignite_member(level, member, BURN_TICKS);
        }
    }

    /// `checkIceCrystals`, and the rest of that step.
    pub(in crate::game) fn ice_touches(&mut self, level: usize, id: i32, crystals: &[i32]) {
        for &crystal in crystals {
            let Some(hit) = self.entities[level].get(id).zip(self.entities[level].get(crystal)).filter(|(_, crystal)| !crystal.removed).and_then(|(spirit, crystal)| {
                let Behavior::Projectile(projectile) = &crystal.behavior else {
                    return None;
                };
                Some(ShotHit { target: Member::Entity(id), kind: spirit.kind, shot: projectile.throwable, owner: projectile.owner, position: crystal.body.position, delta: crystal.body.delta })
            }) else {
                continue;
            };
            self.shot_hits(level, crystal, &hit);
        }
        if let Some(entity) = self.entities[level].get_mut(id) {
            let (slot, value) = thawed(entity.data.int(FROZEN_DURATION));
            entity.data.set(slot, value);
        }
    }

    /// The minion that comes when he is weakened.
    pub(in crate::game) fn calls_minion(&mut self, level: usize, at: [f64; 3], target: i32) {
        let Some(mut minion) = calcite_data::entity_type_id(super::fire_minion::FIRE_MINION).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        minion.body.set_position(at);
        if let Some(mob) = state_mut(&mut minion) {
            mob.target = Some(target);
        }
        self.spawn_entity(level, minion);
    }

    /// A player's hand on him: he has much to say before he fights, though less to those who heard it before.
    pub(in crate::game) fn sun_speaks(&mut self, level: usize, id: i32, player: u128) {
        let peaceful = self.shared.world.difficulty == 0;
        let connection = self.player_by_uuid(player);
        let seen = connection.and_then(|connection| self.player(connection)).and_then(PlayListener::aether).is_some_and(|aether| aether.seen_sun_spirit);
        if peaceful {
            self.boss_announces(level, id, &[says("line1", "red")], None);
            return;
        }
        let Some(spirit) = self.entities[level].get_mut(id).and_then(spirit_mut) else {
            return;
        };
        if spirit.chat_line == 0 && seen && !config().repeat_sun_spirit_dialogue {
            spirit.chat_line = SHORT_LINE;
        }
        let line = spirit.chat_line;
        spirit.chat_line = if (0..=LAST_LINE).contains(&line) { line + 1 } else { LAST_LINE };
        if line < LAST_LINE {
            self.boss_voices(level, id, Voice(INTERACT));
        }
        let lines: Vec<Tag> = match line {
            5..=7 => vec![says(&format!("line{line}.1"), "red"), says(&format!("line{line}.2"), "red")],
            0..LAST_LINE => vec![says(&format!("line{line}"), "red")],
            LAST_LINE => vec![says("line9", "gold")],
            _ => vec![says("line10", "red")],
        };
        self.boss_announces(level, id, &lines, None);
        if line == LAST_LINE {
            self.sun_rises(level, id, connection);
        }
    }

    fn sun_rises(&mut self, level: usize, id: i32, player: Option<ConnectionId>) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let mut effects = Vec::new();
        boss::start(entity, &mut effects);
        let position = entity.body.position;
        self.apply_entity_effects(level, id, position, effects);
        self.boss_voices(level, id, Voice(ACTIVATE));
        if let Some(aether) = player.and_then(|player| self.player_mut(player)).and_then(PlayListener::aether_mut) {
            aether.seen_sun_spirit = true;
        }
    }

    /// `AetherTimeAttachment.setEternalDay(false)`, once he is dead.
    pub(in crate::game) fn eternal_day_ends(&mut self, level: usize) {
        if self.shared.world.aether_time_level() != Some(level) {
            return;
        }
        let waits = config().sync_aether_time;
        let Some(time) = &mut self.shared.world.aether_time else {
            return;
        };
        time.eternal_day = false;
        time.should_wait |= waits;
        self.broadcast_in_level(level, &AetherTime::sync_packet("setEternalDay", false));
        if waits {
            self.broadcast_in_level(level, &AetherTime::sync_packet("setShouldWait", true));
        }
    }
}
