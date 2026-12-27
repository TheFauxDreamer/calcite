//! `Slider`: the stone of the Bronze Dungeon that sleeps until it is struck, then throws itself about its room and
//! through whatever stands there, one direction at a time.

use calcite_ai::{Aggro, CombatView, Flag, Flags, Goal, MobView, MostDamageTargetGoal, MoveStyle, NearestAttackableTargetGoal, PlayerGlimpse, Prey};
use calcite_data::damage_tags::BYPASSES_INVULNERABILITY;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{Block, BlockState, Direction, damage_type_id, tagged};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue, SimpleParticles};
use calcite_random::RandomSource;

use super::super::hurt::Place;
use super::super::view::MobCtx;
use super::super::{MobState, health, mob_mut};
use super::boss::{self, Boss, blocks_in};
use super::{Aether, AetherEffect, aether, aether_mut, names};
use crate::game::Game;
use crate::game::entities::Member;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::play::{Culprit, DamageSource, Tool};
use crate::game::sounds::{BLOCKS, HOSTILE, sound_id};
use crate::game::text::Text;
use crate::messages::ConnectionId;
use crate::modded::aether::config::config;
use crate::physics::Aabb;
use crate::world::Level;

pub const SLIDER: &str = "aether:slider";
pub const BOSS_NAME: u8 = 17;
const AWAKE: u8 = 16;
const HURT_ANGLE: u8 = 18;
const HURT_ANGLE_X: u8 = 19;
const HURT_ANGLE_Z: u8 = 20;
const UNBREAKABLE: &str = "aether:slider_unbreakable";
const PICKAXES: &str = "minecraft:pickaxes";
const DAMAGING_ITEMS: &str = "aether:slider_damaging_items";
const DAMAGING_PROJECTILES: &str = "aether:slider_damaging_projectiles";
const CARVED_STONE: &str = "aether:carved_stone";
const INVALID: &str = "gui.aether.slider.message.attack.invalid";
const CRUSH: &str = "aether:crush";
const AWAKEN: &str = "aether:entity.slider.awaken";
const COLLIDE: &str = "aether:entity.slider.collide";
const MOVE: &str = "aether:entity.slider.move";
const EXPLODE: &str = "minecraft:entity.generic.explode";
const POOF: &str = "minecraft:poof";
const SHIELD_DISABLED_EVENT: u8 = 30;
const VOLUME: f32 = 2.5;
const CHAT_TICKS: i32 = 15;
const TARGET_INTERVAL: i32 = 10;
const CALM_DOWN: f64 = 1.0;
const DRIFTS: f64 = 0.08;
const TOUCH: f64 = 0.1_f64;
const CRUSH_REACH: f64 = 0.2;
const CRUSH_DAMAGE: f32 = 6.0;
const EXPLODE_VOLUME: f32 = 3.0;
const ATTACK_TICKS: i32 = 20;
const FLING: f64 = 4.0;
const FLING_UP: f64 = 0.25;
const BACK_OFF_WITHIN: f64 = 1.5;
const BACK_OFF: f64 = 2.0;
const UP_OR_DOWN_CHANCE: i32 = 3;
const MAX_VELOCITY: f32 = 2.5;
const LEAST_PUSH: f32 = 400.0 / 30000.0;
const HURT_SLOWS: f64 = 0.75;
const HURT_TILT: (f32, f32) = (0.7, 875.0);

pub struct Slider {
    pub boss: Boss,
    pub aggro: Aggro,
    chat_cooldown: i32,
    move_direction: Option<Direction>,
    move_delay: i32,
    target_point: Option<[f64; 3]>,
    attack_cooldown: i32,
    /// `SliderMoveGoal`'s own, which outlive a tick that waits for a collision.
    path_point: Option<[f64; 3]>,
    velocity: f32,
    /// Whether it runs into someone this tick, and whether it is to move on once it has.
    colliding: bool,
    moves_on: bool,
}

impl Default for Slider {
    fn default() -> Slider {
        Slider {
            boss: Boss::new("Slider"),
            aggro: Aggro::default(),
            chat_cooldown: 0,
            move_direction: None,
            move_delay: 0,
            target_point: None,
            attack_cooldown: 0,
            path_point: None,
            velocity: 0.0,
            colliding: false,
            moves_on: false,
        }
    }
}

/// How the slider moves while it goes about something: its motion, its place, its health and whether that is critical.
struct Motion<'a, R> {
    delta: &'a mut [f64; 3],
    position: [f64; 3],
    health: f32,
    critical: bool,
    random: &'a mut R,
}

impl<R: RandomSource> Motion<'_, R> {
    /// `calculateMoveDelay`.
    fn delay(&mut self) -> i32 {
        delay(self.critical, self.random)
    }

    /// `getVelocityIncrease`.
    fn push(&self) -> f32 {
        let push = if self.critical { 0.045 - self.health / 10000.0 } else { 0.035 - self.health / 30000.0 };
        f32::max(push, LEAST_PUSH)
    }
}

fn delay(critical: bool, random: &mut impl RandomSource) -> i32 {
    if critical { 1 + random.next_int_bounded(10) } else { 2 + random.next_int_bounded(14) }
}

fn critical(health: f32, max: f32) -> bool {
    health <= max / 4.0
}

impl Slider {
    /// `SliderMoveGoal.stop`.
    fn stop<R: RandomSource>(&mut self, motion: &mut Motion<'_, R>) {
        self.move_delay = motion.delay();
        self.target_point = None;
        self.path_point = None;
        self.velocity = 0.0;
        *motion.delta = [0.0; 3];
    }

    /// `SliderMoveGoal.tick`.
    fn glide<R: RandomSource>(&mut self, motion: &mut Motion<'_, R>) {
        let Some(point) = self.path_point else {
            return self.stop(motion);
        };
        let way: [f64; 3] = std::array::from_fn(|axis| point[axis] - motion.position[axis]);
        let direction = *self.move_direction.get_or_insert_with(|| direction_of(way));
        let step = direction.offset().map(f64::from);
        if way[0] * step[0] + way[1] * step[1] + way[2] * step[2] <= 0.0 {
            return self.stop(motion);
        }
        if self.velocity < MAX_VELOCITY {
            self.velocity = MAX_VELOCITY.min(self.velocity + motion.push());
        }
        *motion.delta = step.map(|axis| axis * f64::from(self.velocity));
    }
}

/// `calculateDirection`: the way that is longest.
fn direction_of([x, y, z]: [f64; 3]) -> Direction {
    if y.abs() > x.abs() && y.abs() > z.abs() {
        if y > 0.0 { Direction::Up } else { Direction::Down }
    } else if x.abs() > z.abs() {
        if x > 0.0 { Direction::East } else { Direction::West }
    } else if z > 0.0 {
        Direction::South
    } else {
        Direction::North
    }
}

/// `calculateAdjacentBox`: the block's width that lies beyond the box that way.
fn beyond(area: Aabb, direction: Direction) -> Aabb {
    let Aabb { mut min, mut max } = area;
    let step = direction.offset();
    for axis in 0..3 {
        match step[axis] {
            1 => {
                min[axis] = max[axis];
                max[axis] += 1.0;
            }
            -1 => {
                max[axis] = min[axis];
                min[axis] -= 1.0;
            }
            _ => {}
        }
    }
    Aabb { min, max }
}

fn slider(entity: &Entity) -> Option<&Slider> {
    match aether(entity)? {
        Aether::Slider(slider) => Some(slider),
        _ => None,
    }
}

fn slider_mut(entity: &mut Entity) -> Option<&mut Slider> {
    match aether_mut(entity)? {
        Aether::Slider(slider) => Some(slider),
        _ => None,
    }
}

pub fn is_slider(entity: &Entity) -> bool {
    slider(entity).is_some()
}

pub fn awake(data: &SynchedData) -> bool {
    data.boolean(AWAKE)
}

pub fn constructed(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(Collide));
    goals.add_goal(2, Box::new(Crush));
    goals.add_goal(3, Box::new(BackOff));
    goals.add_goal(4, Box::new(UpOrDown));
    goals.add_goal(5, Box::new(AvoidObstacles));
    goals.add_goal(6, Box::new(Slide));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(MostDamageTargetGoal::new(CALM_DOWN)));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::with(Prey::Players, TARGET_INTERVAL, false, None).through_walls()));
    mob.controls.movement.style = MoveStyle::Blank;
    mob.living.discard_friction = true;
}

/// The constructor's part that comes last.
pub fn constructed_last(entity: &mut Entity) {
    let first = delay(false, &mut entity.random);
    if let Some(slider) = slider_mut(entity) {
        slider.move_delay = first;
    }
    entity.body.rotation = [0.0; 2];
    entity.body.head = 0.0;
}

/// `finalizeSpawn`, which leaves a mob's own out: it lies where the blocks do.
pub fn finalize_spawn(entity: &mut Entity) {
    let name = names::slider(&mut entity.random);
    boss::set_name(entity, name);
    let [x, y, z] = entity.body.position;
    entity.body.set_position([x.floor(), y, z.floor()]);
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put("Awake", Tag::Byte(i8::from(awake(data))));
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    if tag.get("Awake").is_some() {
        data.set(AWAKE, EntityValue::Bool(tag.boolean("Awake").unwrap_or(false)));
    }
}

/// `getYRot`: it never turns.
pub fn tick_start(entity: &mut Entity) {
    entity.body.rotation[0] = 0.0;
    entity.body.head = 0.0;
}

pub fn tick_end(entity: &mut Entity, place: &Place, players: &[PlayerGlimpse], effects: &mut Vec<Effect>) {
    let asleep = !awake(&entity.data);
    let mob = mob_mut(&mut entity.behavior);
    if asleep || players.iter().any(|player| Some(player.glimpse.id) == mob.target && (player.creative || player.spectator)) {
        mob.target = None;
    }
    boss::evaporate_about(entity, place, None, effects);
    if let Some(slider) = slider_mut(entity) {
        slider.chat_cooldown -= i32::from(slider.chat_cooldown > 0);
    }
}

/// `customServerAiStep` after a boss's.
pub fn custom_server_ai_step(mob: &mut MobCtx<'_>) {
    if let Some(Aether::Slider(slider)) = mob.aether.as_deref_mut() {
        slider.move_delay -= i32::from(slider.move_delay > 0);
        slider.attack_cooldown -= i32::from(slider.attack_cooldown > 0);
    }
}

/// `reset` around a boss's.
pub fn reset(mob: &mut MobCtx<'_>) {
    let Some(Aether::Slider(slider)) = mob.aether.as_deref() else {
        return;
    };
    mob.me.body.delta = [0.0; 3];
    if let Some(room) = &slider.boss.room {
        mob.me.body.set_position(room.origin);
    }
    mob.synched.push((AWAKE, EntityValue::Bool(false)));
}

/// `canDamageSlider`: who strikes it, if they do so from its room and with what breaks stone.
pub fn before_hurt(entity: &mut Entity, source: &DamageSource, place: &Place, effects: &mut Vec<Effect>) -> bool {
    let damages = place.world.difficulty != 0 && damaged_by(entity, source, effects);
    damages || source.is(BYPASSES_INVULNERABILITY)
}

fn damaged_by(entity: &mut Entity, source: &DamageSource, effects: &mut Vec<Effect>) -> bool {
    let Some(direct) = &source.direct else {
        return false;
    };
    let shot = !direct.living();
    let Some(attacker) = (if shot { source.causing.as_ref().filter(|owner| owner.living()) } else { Some(direct) }) else {
        return false;
    };
    let near = slider(entity).is_some_and(|slider| slider.boss.reaches(attacker.position));
    let fit = near && if shot { tagged("minecraft:entity_type", DAMAGING_PROJECTILES, direct.kind as u32) } else { wields_pickaxe(direct) };
    if fit {
        return true;
    }
    if near && shot {
        effects.push(Effect::Aether(Box::new(AetherEffect::TurnsBack(direct.entity_id))));
    }
    let Some(slider) = slider_mut(entity).filter(|slider| slider.chat_cooldown <= 0 && attacker.player) else {
        return false;
    };
    slider.chat_cooldown = CHAT_TICKS;
    effects.push(match near {
        false => boss::too_far(attacker.uuid),
        true if config().reposition_slider_message => Effect::Overlay(attacker.uuid, INVALID),
        true => boss::tells(attacker.uuid, Text::translatable(INVALID, Vec::new()).into_tag()),
    });
    false
}

fn wields_pickaxe(attacker: &Culprit) -> bool {
    let Some(weapon) = &attacker.weapon else {
        return false;
    };
    let is = |tag: &str| tagged("minecraft:item", tag, weapon.item);
    is(PICKAXES) || is(DAMAGING_ITEMS) || Block::from_name(CARVED_STONE).zip(Tool::of(weapon)).is_some_and(|(stone, tool)| tool.correct_for_drops(stone.default_state()))
}

/// `hurtServer` after a mob's. Whether it counts as hurt.
pub fn after_hurt(entity: &mut Entity, source: &DamageSource, (amount, hurt): (f32, bool), effects: &mut Vec<Effect>) -> bool {
    let provoked = |entity: &mut Entity| {
        if let Some(living) = source.causing.as_ref().filter(|causing| causing.living())
            && let Some(slider) = slider_mut(entity)
        {
            slider.aggro.add(living.entity_id, f64::from(amount));
        }
    };
    if source.is(BYPASSES_INVULNERABILITY) {
        provoked(entity);
        return false;
    }
    if !hurt || health(&entity.data) <= 0.0 {
        return false;
    }
    if !slider(entity).is_some_and(|slider| slider.boss.fighting()) {
        let pitch = pitch(&mut entity.random);
        effects.extend(super::entity_sound(entity, AWAKEN, VOLUME, pitch).map(|sound| Effect::Sound(sound, HOSTILE)));
        entity.data.set(AWAKE, EntityValue::Bool(true));
        boss::start(entity, effects);
    }
    entity.body.delta = entity.body.delta.map(|axis| axis * HURT_SLOWS);
    let striker = if source.direct.as_ref().is_some_and(Culprit::living) { &source.direct } else { &source.causing };
    if let Some(striker) = striker {
        let [x, _, z] = entity.body.position;
        let (dx, dz) = (x - striker.position[0], z - striker.position[2]);
        // Java tilts it one way and then the other, which sends the angle again even if it ends as it was.
        let (tilted, level, by) = if dx.abs() > dz.abs() { (HURT_ANGLE_Z, HURT_ANGLE_X, dx) } else { (HURT_ANGLE_X, HURT_ANGLE_Z, dz) };
        entity.data.set(tilted, EntityValue::Float(1.0));
        entity.data.set(level, EntityValue::Float(0.0));
        if by > 0.0 {
            entity.data.set(tilted, EntityValue::Float(-1.0));
        }
    }
    let tilt = HURT_TILT.0 - health(&entity.data) / HURT_TILT.1;
    entity.data.set(HURT_ANGLE, EntityValue::Float(tilt));
    provoked(entity);
    true
}

fn pitch(random: &mut impl RandomSource) -> f32 {
    1.0 / (random.next_float() * 0.2 + 0.9)
}

fn breakable(state: BlockState) -> bool {
    boss::breakable(state, UNBREAKABLE)
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|axis| axis.floor() as i32)
}

impl<'a> MobCtx<'a> {
    fn slider(&mut self) -> &mut Slider {
        match self.aether.as_deref_mut() {
            Some(Aether::Slider(slider)) => slider,
            _ => unreachable!("only a slider has a slider's goals"),
        }
    }

    fn slider_awake(&self) -> bool {
        awake(self.data) && health(self.data) > 0.0
    }

    fn slider_area(&self) -> Aabb {
        self.me.body.area(self.me.size)
    }

    fn slider_level(&self) -> &'a Level {
        &self.me.world.levels[self.me.level]
    }

    fn slider_target(&self) -> Option<[f64; 3]> {
        self.target().and_then(|id| self.glimpse(id)).map(|target| target.position)
    }

    /// `findTargetPoint`.
    fn slider_goes_to(&mut self) -> Option<[f64; 3]> {
        self.slider().target_point.or_else(|| self.slider_target())
    }

    fn with_motion<T>(&mut self, act: impl FnOnce(&mut Slider, &mut Motion<'_, calcite_random::LegacyRandom>) -> T) -> T {
        let health = health(self.data);
        let critical = critical(health, self.me.living.max_health());
        let mut motion = Motion { position: self.me.body.position, delta: &mut self.me.body.delta, health, critical, random: self.random };
        match self.aether.as_deref_mut() {
            Some(Aether::Slider(slider)) => act(slider, &mut motion),
            _ => unreachable!("only a slider has a slider's goals"),
        }
    }
}

/// `CollideGoal`.
struct Collide;

impl<'a> Goal<MobCtx<'a>> for Collide {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "CollideGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let [x, y, z] = mob.me.body.delta;
        mob.slider_awake() && (mob.slider().attack_cooldown <= 0 || (x * x + y * y + z * z).sqrt() > DRIFTS)
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let reach = mob.slider_area().inflate([TOUCH; 3]);
        let id = mob.id;
        if mob.store.members_near(&reach).into_iter().any(|member| member != Member::Entity(id)) {
            mob.slider().colliding = true;
            mob.strike(Effect::Aether(Box::new(AetherEffect::SliderCollides)));
        }
    }
}

/// `CrushGoal`.
struct Crush;

impl<'a> Goal<MobCtx<'a>> for Crush {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "CrushGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if !mob.slider_awake() {
            return false;
        }
        if mob.me.body.collisions().contains(&true) {
            return true;
        }
        let Some(target) = mob.slider_target().map(block_of) else {
            return false;
        };
        let own = block_of(mob.me.body.position);
        let between = [std::array::from_fn(|axis| own[axis].min(target[axis])), std::array::from_fn(|axis| own[axis].max(target[axis]) + 1)];
        let level = mob.slider_level();
        blocks_in(between).any(|pos| breakable(level.block(pos)))
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        if !mob.me.world.rules.boolean(MOB_GRIEFING) {
            return;
        }
        let area = mob.slider_area().inflate([CRUSH_REACH; 3]);
        let level = mob.slider_level();
        let room = mob.slider().boss.room.clone();
        let crushed: Vec<[i32; 3]> = blocks_in([block_of(area.min), block_of(area.max)])
            .filter(|pos| room.as_ref().is_none_or(|room| room.holds_block(*pos)) && breakable(level.block(*pos)))
            .collect();
        if crushed.is_empty() {
            return;
        }
        mob.with_motion(|slider, motion| {
            slider.move_delay = motion.delay();
            *motion.delta = [0.0; 3];
        });
        mob.strike(Effect::Aether(Box::new(AetherEffect::SliderCrushes(crushed))));
    }
}

/// `BackOffAfterAttackGoal`: away from someone it has just run into.
struct BackOff;

impl<'a> Goal<MobCtx<'a>> for BackOff {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "BackOffAfterAttackGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let slider = mob.slider();
        slider.move_delay == 1 && slider.attack_cooldown > 0
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.slider_target().filter(|target| mob.slider_area().inflate([BACK_OFF_WITHIN; 3]).contains(*target)) else {
            return;
        };
        let position = mob.me.body.position;
        let step = direction_of([position[0] - target[0], 0.0, position[2] - target[2]]).offset();
        mob.slider().target_point = Some(std::array::from_fn(|axis| position[axis] + f64::from(step[axis]) * BACK_OFF));
    }
}

/// `SetPathUpOrDownGoal`: now and then it rises or sinks to its target's height first.
struct UpOrDown;

impl<'a> Goal<MobCtx<'a>> for UpOrDown {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "SetPathUpOrDownGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let slider = mob.slider();
        if slider.move_delay != 1 || slider.target_point.is_some() || mob.random.next_int_bounded(UP_OR_DOWN_CHANCE) != 0 {
            return false;
        }
        !matches!(mob.slider().move_direction, Some(Direction::Up | Direction::Down))
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.slider_target() else {
            return;
        };
        let position = mob.me.body.position;
        let area = mob.slider_area();
        let span = |axis: usize| {
            let way = target[axis] - position[axis];
            ((area.min[axis] + way.min(0.0)).floor() as i32, area.max[axis] + way.max(0.0))
        };
        let level = mob.slider_level();
        let ([min_x, max_x], y) = ([span(0), span(2)], target[1].floor() as i32);
        for x in (min_x.0..).take_while(|x| f64::from(*x) < min_x.1) {
            if (max_x.0..).take_while(|z| f64::from(*z) < max_x.1).any(|z| level.block([x, y, z]).is_in_tag(UNBREAKABLE)) {
                return;
            }
        }
        let down = position[1] > target[1];
        let slider = mob.slider();
        slider.move_direction = Some(if down { Direction::Down } else { Direction::Up });
        slider.target_point = Some([position[0], if down { target[1] } else { target[1].max(position[1] + 1.0) }, position[2]]);
    }
}

/// `AvoidObstaclesGoal`: over what it can't break.
struct AvoidObstacles;

impl<'a> Goal<MobCtx<'a>> for AvoidObstacles {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "AvoidObstaclesGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.slider_awake() && mob.slider().move_delay == 1 && !matches!(mob.slider().move_direction, None | Some(Direction::Up | Direction::Down))
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.slider_goes_to() else {
            return;
        };
        let position = mob.me.body.position;
        let ahead = beyond(mob.slider_area(), direction_of(std::array::from_fn(|axis| target[axis] - position[axis])));
        let level = mob.slider_level();
        let walled = |[min, max]: [[i32; 3]; 2]| blocks_in([min, max]).any(|pos| level.block(pos).is_in_tag(UNBREAKABLE));
        let min = block_of(ahead.min);
        let max = ahead.max.map(|axis| (axis - 1.0).ceil() as i32);
        if !walled([min, max]) {
            return;
        }
        let mut y = min[1] + 1;
        while walled([[min[0], y, min[2]], [max[0], y, max[2]]]) {
            y += 1;
        }
        let slider = mob.slider();
        slider.target_point = Some([position[0], f64::from(y), position[2]]);
        slider.move_direction = Some(Direction::Up);
    }
}

/// `SliderMoveGoal`.
struct Slide;

impl<'a> Goal<MobCtx<'a>> for Slide {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "SliderMoveGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if !mob.slider_awake() || mob.slider().move_delay > 0 {
            return false;
        }
        let point = mob.slider_goes_to();
        mob.slider().path_point = point;
        point.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.can_use(mob) && !mob.me.body.collisions().contains(&true)
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        mob.slider().move_direction = None;
        let pitch = pitch(mob.random);
        super::own_sound(mob, MOVE, VOLUME, pitch);
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if mob.slider().colliding {
            mob.slider().moves_on = true;
        } else {
            mob.with_motion(Slider::glide);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        mob.with_motion(Slider::stop);
    }
}

fn with_entity_motion(entity: &mut Entity, act: impl FnOnce(&mut Slider, &mut Motion<'_, calcite_random::LegacyRandom>)) {
    let health = health(&entity.data);
    let Entity { body, random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let critical = critical(health, mob.living.max_health());
    let mut motion = Motion { position: body.position, delta: &mut body.delta, health, critical, random };
    if let super::super::MobKind::Aether(Aether::Slider(slider)) = &mut mob.kind {
        act(slider, &mut motion);
    }
}

impl Game {
    /// `CollideGoal.tick`: everyone about it is crushed or flung, and then it moves on.
    pub(in crate::game) fn slider_collides(&mut self, level: usize, id: i32) {
        let Some(reach) = self.entities[level].get(id).map(|entity| entity.bounding_box().inflate([TOUCH; 3])) else {
            return;
        };
        for member in self.members_within(level, &reach) {
            if member != Member::Entity(id) {
                self.slider_strikes(level, id, member);
            }
        }
        if let Some(entity) = self.entities[level].get_mut(id) {
            with_entity_motion(entity, |slider, motion| {
                slider.colliding = false;
                if std::mem::take(&mut slider.moves_on) {
                    slider.glide(motion);
                }
            });
        }
    }

    fn slider_strikes(&mut self, level: usize, id: i32, member: Member) {
        let (Some(culprit), Some(kind)) = (self.mob_culprit(level, id), damage_type_id(CRUSH)) else {
            return;
        };
        let crush = DamageSource { causing: Some(culprit.clone()), direct: Some(culprit), ..DamageSource::of(kind) };
        if self.is_living(level, member) && self.hurt_member(level, member, &crush, CRUSH_DAMAGE) {
            if let Member::Player(connection) = member {
                self.crush_guard(connection);
            }
            self.fling(level, member, None);
            let Some(entity) = self.entities[level].get_mut(id) else {
                return;
            };
            with_entity_motion(entity, |slider, motion| {
                slider.move_delay = motion.delay();
                slider.attack_cooldown = ATTACK_TICKS;
                slider.move_direction = None;
                *motion.delta = [0.0; 3];
            });
            self.slider_thuds(level, id);
            return;
        }
        let spared = match member {
            Member::Player(connection) => self.player(connection).is_some_and(|player| player.is_creative()),
            Member::Entity(other) => self.entities[level].get(other).is_some_and(is_slider),
        };
        if !spared {
            let own = self.entities[level].get(id).map(|entity| entity.body.delta);
            self.fling(level, member, own);
        }
    }

    fn crush_guard(&mut self, connection: ConnectionId) {
        let broken = self.player_suffers(connection, |player, arena| player.slider_breaks_guard(arena.commands).then(|| player.entity_id()));
        if let Some(Some(player)) = broken {
            self.to_trackers_and_self(connection, &play::entity_event(player, SHIELD_DISABLED_EVENT));
        }
    }

    fn slider_thuds(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let pitch = pitch(&mut entity.random);
        if let Some(sound) = super::entity_sound(entity, COLLIDE, VOLUME, pitch) {
            self.play_footstep(level, &sound, HOSTILE, None);
        }
    }

    /// Throws someone the way they were going, or another.
    fn fling(&mut self, level: usize, member: Member, way: Option<[f64; 3]>) {
        let flung = |own: [f64; 3]| {
            let [x, y, z] = way.unwrap_or(own);
            [x * FLING, y + FLING_UP, z * FLING]
        };
        match member {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.set_motion(flung(player.server_delta()));
                }
            }
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.body.delta = flung(entity.body.delta);
                }
            }
        }
    }

    /// `CrushGoal.start`: the blocks about it break.
    pub(in crate::game) fn slider_crushes(&mut self, level: usize, id: i32, blocks: &[[i32; 3]]) {
        for &pos in blocks {
            if !breakable(self.shared.world.levels[level].block(pos)) {
                continue;
            }
            self.destroy_block_by_mob(level, id, pos);
            let position = self.shared.world.levels[level].removal_puff(pos);
            self.send_nearby_particles(level, position, &SimpleParticles { particle: calcite_data::particle_id(POOF), position, spread: [0.0; 3], speed: [0.0; 3], count: 1 });
        }
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let random = &mut entity.random;
        let pitch = (0.625 + (random.next_float() - random.next_float()) * 0.2) * 0.7;
        let position = block_of(entity.body.position).map(|axis| f64::from(axis) + 0.5);
        self.play_footstep(level, &Footstep { sound: sound_id(EXPLODE).into(), volume: EXPLODE_VOLUME, pitch, position }, BLOCKS, None);
        self.slider_thuds(level, id);
    }

    /// What didn't hurt a slider flies back.
    pub(in crate::game) fn shot_turns_back(&mut self, level: usize, shot: i32) {
        if let Some(entity) = self.entities[level].get_mut(shot) {
            entity.body.delta = entity.body.delta.map(|axis| -axis);
        }
    }
}
