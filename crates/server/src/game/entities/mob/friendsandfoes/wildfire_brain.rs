//! Friends & Foes' `WildfireBrain` and the wildfire's three attacks.
//!
//! Its activities, first valid wins: fighting what it targets (summoning blazes, a barrage of shield debris, a
//! shockwave), keeping away from what it runs from, else idling, where it picks a player to fight. Once all three
//! attacks are cooling down (or its blazes are out), it runs from its target for 5 to 20 seconds.

use calcite_ai::brain::behaviors::{CountDownCooldownTicks, LookAtTargetSink, MoveToTargetSink, RandomStroll, SetWalkTargetAwayFrom, SetWalkTargetFromLookTarget, StartAttacking, look_at_entity};
use calcite_ai::brain::keys::{ATTACK_TARGET, AVOID_TARGET, NEAREST_VISIBLE_ATTACKABLE_PLAYER};
use calcite_ai::brain::sensors::{HurtBySensor, PlayerSensor};
use calcite_ai::brain::{Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, EntityRef, Fixed, GateBehavior, Memory, MemoryKind, MemoryStatus, OneShot, PackedMemory, Task, Trigger};
use calcite_ai::{CombatView, MobView};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::timed;
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::wildfire::{self, MAX_BLAZES};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;

const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const DEFAULT: (i32, i32) = (60, 60);
const WANDER_SPEED: f32 = 0.6;
const LOOK_WALK_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE: (i32, i32) = (30, 60);
const AVOID_SPEED: f32 = 1.4;
const AVOID_DISTANCE: i32 = 16;
/// `WildfireBrain`'s cooldowns, and how long it runs away.
const BARRAGE_COOLDOWN: (i32, i32) = (150, 300);
const SHOCKWAVE_COOLDOWN: (i32, i32) = (150, 300);
const SUMMON_COOLDOWN: (i32, i32) = (600, 1200);
const AVOID_MEMORY: (i32, i32) = (100, 400);
/// `setAttackTarget`: a target is kept ten seconds.
const ATTACK_TARGET_EXPIRY: i64 = 200;
const NEAREST_PLAYER_RANGE: f64 = 32.0;
/// `WildfireBarrageAttackTask`.
const BARRAGE_TICKS: i32 = 180;
const MAX_DEBRIS: i32 = 30;
const DEBRIS_PER_VOLLEY: i32 = 8;
const VOLLEY_COOLDOWN: i32 = 10;
const MELEE_RANGE: f64 = 3.0;
const UNSEEN_BEFORE_CHASE: i32 = 5;
const DEBRIS_SPREAD: f64 = 2.297;
const DEBRIS_LIFT: f64 = 0.5;
const SHOOT_EVENT: i32 = 1018;
/// `WildfireShockwaveAttackTask`: `AnimationMath.toLengthInTicks(1.2)`, the hit at 20 ticks, six blocks about it.
const SHOCKWAVE_TICKS: i32 = 25;
const SHOCKWAVE_AT: i32 = 20;
pub const SHOCKWAVE_RANGE: f64 = 6.0;
const SHOCKWAVE_WAVES: i32 = 6;
const SHOCKWAVE_PARTICLES: i32 = 48;
const LARGE_SMOKE: &str = "minecraft:large_smoke";
const SMALL_FIREBALL: &str = "minecraft:small_fireball";
/// `WildfireSummonBlazeTask`.
const SUMMON_TICKS: i32 = 20;
const BLAZES_TO_SUMMON: (i32, i32) = (1, 2);
const SUMMON_SPREAD: i32 = 5;
const SUMMON_OFFSET: i32 = -2;
const ENTITY_ACTION: &str = "minecraft:entity_action";
const SHOCKWAVE_POSE: i32 = 12;
const IDLE_POSE: i32 = 0;

pub const BARRAGE_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::WildfireBarrageAttackCooldown);
pub const SHOCKWAVE_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::WildfireShockwaveAttackCooldown);
pub const SUMMON_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::WildfireSummonBlazesCooldown);

const FIGHT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AttackTarget, MemoryStatus::ValuePresent)];
const FIGHT_ERASED: [MemoryKind; 1] = [MemoryKind::AttackTarget];
const AVOID_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AvoidTarget, MemoryStatus::ValuePresent)];
const AVOID_ERASED: [MemoryKind; 1] = [MemoryKind::AvoidTarget];
const BARRAGE_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::AttackTarget, MemoryStatus::ValuePresent), (MemoryKind::WildfireBarrageAttackCooldown, MemoryStatus::ValueAbsent)];
const SHOCKWAVE_ENTRY: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::NearestVisibleTargetablePlayer, MemoryStatus::ValuePresent),
    (MemoryKind::AttackTarget, MemoryStatus::Registered),
    (MemoryKind::WildfireShockwaveAttackCooldown, MemoryStatus::ValueAbsent),
];
const SUMMON_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::AttackTarget, MemoryStatus::ValuePresent), (MemoryKind::WildfireSummonBlazesCooldown, MemoryStatus::ValueAbsent)];

/// `WildfireBrain.MEMORY_MODULES`, registered whether or not a task or sensor names them, as Java's brain does.
const REMEMBERED: [MemoryKind; 12] = [
    MemoryKind::Path,
    MemoryKind::Mobs,
    MemoryKind::VisibleMobs,
    MemoryKind::NearestVisibleTargetablePlayer,
    MemoryKind::AttackTarget,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::AvoidTarget,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::WildfireSummonBlazesCooldown,
    MemoryKind::WildfireBarrageAttackCooldown,
    MemoryKind::WildfireShockwaveAttackCooldown,
];

fn one_shot<T: for<'a> Trigger<MobCtx<'a>> + 'static>(trigger: T) -> Box<MobBehavior> {
    Box::new(OneShot::new(trigger))
}

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(CountDownCooldownTicks::new(BARRAGE_COOLDOWN_MEMORY), DEFAULT),
        timed(CountDownCooldownTicks::new(SHOCKWAVE_COOLDOWN_MEMORY), DEFAULT),
        timed(CountDownCooldownTicks::new(SUMMON_COOLDOWN_MEMORY), DEFAULT),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

/// `makeRandomWanderTask`: stroll, walk to what it looks at, or wait.
fn wander() -> Box<MobBehavior> {
    let choices: Vec<(Box<MobBehavior>, i32)> = vec![
        (one_shot(RandomStroll::stroll(WANDER_SPEED)), 2),
        (one_shot(SetWalkTargetFromLookTarget::new(Fixed(LOOK_WALK_SPEED), LOOK_WALK_CLOSE_ENOUGH)), 2),
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 1),
    ];
    Box::new(GateBehavior::run_one(&[], choices))
}

fn idle() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, one_shot(StartAttacking::new(target))), (1, wander())];
    ActivityData::prioritized(Activity::Idle, behaviors)
}

fn fight() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> =
        vec![timed(SummonBlazes::default(), (SUMMON_TICKS, SUMMON_TICKS)), timed(Barrage::default(), (BARRAGE_TICKS, BARRAGE_TICKS)), timed(Shockwave::default(), (SHOCKWAVE_TICKS, SHOCKWAVE_TICKS))];
    ActivityData::ranked(Activity::Fight, 10, behaviors).requiring(&FIGHT_REQUIREMENTS).erasing(&FIGHT_ERASED)
}

fn avoid() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![one_shot(SetWalkTargetAwayFrom::entity(AVOID_TARGET, AVOID_SPEED, AVOID_DISTANCE, true)), wander()];
    ActivityData::ranked(Activity::Avoid, 10, behaviors).requiring(&AVOID_REQUIREMENTS).erasing(&AVOID_ERASED)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![Box::new(PlayerSensor), Box::new(HurtBySensor)];
    let activities = vec![core(), idle(), fight(), avoid()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `customServerAiStep`, after the brain has ticked: `WildfireBrain.updateActivities`.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::Fight, Activity::Avoid, Activity::Idle]);
}

/// `getTarget`: the nearest player it sees and may attack, else the nearest player within 32 blocks.
fn target(mob: &mut MobCtx<'_>) -> Option<i32> {
    if let Some(EntityRef(player)) = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER) {
        return Some(player);
    }
    let [x, y, z] = mob.me.body.position;
    let mut best: Option<(f64, i32)> = None;
    for player in mob.players.iter().filter(|player| !player.spectator) {
        let [px, py, pz] = player.glimpse.position;
        let distance = (px - x).powi(2) + (py - y).powi(2) + (pz - z).powi(2);
        if distance < NEAREST_PLAYER_RANGE * NEAREST_PLAYER_RANGE && best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, player.glimpse.id));
        }
    }
    best.map(|(_, id)| id)
}

/// `setAttackTarget`.
fn set_attack_target(mob: &mut MobCtx<'_>, target: i32) {
    mob.memories_mut().erase(MemoryKind::CantReachWalkTargetSince);
    mob.memories_mut().set_with_expiry(ATTACK_TARGET, EntityRef(target), ATTACK_TARGET_EXPIRY);
}

/// `shouldRunAway`: every attack cooling down, its blazes too or out.
fn should_run_away(memories: &calcite_ai::brain::Memories, blazes: i32) -> bool {
    memories.has(MemoryKind::WildfireBarrageAttackCooldown)
        && memories.has(MemoryKind::WildfireShockwaveAttackCooldown)
        && (memories.has(MemoryKind::WildfireSummonBlazesCooldown) || blazes == MAX_BLAZES)
}

/// `runAwayFrom`, its time drawn from the level's random.
fn run_away_from(memories: &mut calcite_ai::brain::Memories, ticks: i32, target: i32) {
    memories.erase(MemoryKind::AttackTarget);
    memories.erase(MemoryKind::WalkTarget);
    memories.set_with_expiry(AVOID_TARGET, EntityRef(target), i64::from(ticks));
}

fn avoid_ticks(level_random: &mut LegacyRandom) -> i32 {
    level_random.next_int_between_inclusive(AVOID_MEMORY.0, AVOID_MEMORY.1)
}

/// `onCooldown`, after each attack sets its cooldown.
fn on_cooldown(mob: &mut MobCtx<'_>) {
    let blazes = wildfire::summoned_blazes(mob.data);
    if !should_run_away(mob.memories(), blazes) {
        return;
    }
    if let Some(EntityRef(target)) = mob.memories().get_copy(ATTACK_TARGET) {
        let ticks = avoid_ticks(mob.level_random);
        run_away_from(mob.memories_mut(), ticks, target);
    }
}

fn set_cooldown(mob: &mut MobCtx<'_>, memory: Memory<i32>, (low, high): (i32, i32)) {
    let ticks = mob.random().next_int_between_inclusive(low, high);
    mob.memories_mut().set(memory, ticks);
    on_cooldown(mob);
}

/// `onAttacked`, from its hurt: it fights its attacker, unless it should run from it, which the game does with the
/// level's random once the hurt is over.
pub fn on_attacked(entity: &mut Entity, attacker: i32, effects: &mut Vec<Effect>) {
    let blazes = wildfire::summoned_blazes(&entity.data);
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    let Some(thinker) = mob.thinker.as_mut() else {
        return;
    };
    let memories = &mut thinker.mind.memories;
    memories.erase(MemoryKind::CantReachWalkTargetSince);
    memories.set_with_expiry(ATTACK_TARGET, EntityRef(attacker), ATTACK_TARGET_EXPIRY);
    if should_run_away(memories, blazes) {
        effects.push(Effect::Fnf(Box::new(super::FnfEffect::WildfireRunAway { from: attacker })));
    }
}

/// `runAwayFrom` once its hurt is over.
pub fn run_away(entity: &mut Entity, level_random: &mut LegacyRandom, from: i32) {
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        run_away_from(&mut thinker.mind.memories, avoid_ticks(level_random), from);
    }
}

/// A player it may go on attacking: alive, and neither creative nor a spectator.
fn fightable(mob: &MobCtx<'_>, target: i32) -> bool {
    if let Some(player) = mob.players.iter().find(|player| player.glimpse.id == target) {
        return player.glimpse.alive && !player.spectator && !player.creative;
    }
    mob.glimpse(target).is_some_and(|glimpse| glimpse.alive)
}

fn distance_to(mob: &MobCtx<'_>, target: i32) -> Option<f64> {
    let glimpse = mob.glimpse(target)?;
    Some(mob.distance_to_sqr(glimpse.position).sqrt())
}

fn look_at(mob: &mut MobCtx<'_>, target: i32) {
    let Some(glimpse) = mob.glimpse(target) else {
        return;
    };
    let (body, controls) = mob.parts();
    controls.look.set_look_at(body, [glimpse.position[0], glimpse.eye_y, glimpse.position[2]]);
}

/// `start`'s shared part: it stops, faces its target, and fights it.
fn engage(mob: &mut MobCtx<'_>, target: i32) {
    mob.memories_mut().erase(MemoryKind::WalkTarget);
    mob.stop_navigation();
    let me = mob.id;
    look_at_entity(mob, me, target);
    look_at(mob, target);
    set_attack_target(mob, target);
}

/// `playSound(sound, getSoundVolume(), getVoicePitch())` from the brain.
fn voiced(mob: &mut MobCtx<'_>, sound: &str) {
    let pitch = (mob.random.next_float() - mob.random.next_float()) * 0.2 + 1.0;
    if !mob.data.boolean(crate::game::entities::data::SILENT) {
        let step = crate::game::play::body::Footstep { sound: super::super::voice::sound_id(sound).into(), volume: 1.0, pitch, position: mob.me.body.position };
        mob.effects.push(Effect::Sound(step, super::super::monster::HOSTILE));
    }
}

/// `WildfireSummonBlazeTask`: one or two blazes about it, until it has two out; none summoned, it keeps trying.
#[derive(Default)]
struct SummonBlazes {
    target: i32,
    summoned: i32,
}

impl<'a> Task<MobCtx<'a>> for SummonBlazes {
    fn entry_condition(&self) -> &Conditions {
        &SUMMON_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let target = mob.memories().get_copy(ATTACK_TARGET).map(|EntityRef(id)| id);
        match target.filter(|&target| fightable(mob, target) && wildfire::summoned_blazes(mob.data) != MAX_BLAZES) {
            Some(target) => {
                self.target = target;
                true
            }
            None => {
                set_cooldown(mob, SUMMON_COOLDOWN_MEMORY, SUMMON_COOLDOWN);
                false
            }
        }
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        engage(mob, self.target);
        self.summoned = 0;
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.summoned == 0
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let me = mob.id;
        look_at_entity(mob, me, self.target);
        let out = wildfire::summoned_blazes(mob.data);
        let to_summon = (mob.random.next_int_between_inclusive(BLAZES_TO_SUMMON.0, BLAZES_TO_SUMMON.1) - out).max(0);
        if to_summon > 0 {
            voiced(mob, wildfire::SUMMON_BLAZE);
        }
        let [x, y, z] = mob.me.body.block_position();
        for summoned in 0..to_summon {
            let dx = SUMMON_OFFSET + mob.random.next_int_bounded(SUMMON_SPREAD);
            let dz = SUMMON_OFFSET + mob.random.next_int_bounded(SUMMON_SPREAD);
            mob.effects.push(Effect::Fnf(Box::new(super::FnfEffect::SummonBlaze { at: [x + dx, y + 1, z + dz], target: self.target })));
            self.summoned += 1;
            mob.synched.push(wildfire::blazes_value(out + summoned + 1));
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        set_cooldown(mob, SUMMON_COOLDOWN_MEMORY, SUMMON_COOLDOWN);
    }
}

/// `WildfireBarrageAttackTask`: volleys of eight pieces of shield debris every eleven ticks at its target, up to 30
/// pieces and nine seconds, biting it every other volley when close; it chases a target it lost sight of.
#[derive(Default)]
struct Barrage {
    target: i32,
    fired: i32,
    cooldown: i32,
    can_melee: bool,
    unseen: i32,
}

impl<'a> Task<MobCtx<'a>> for Barrage {
    fn entry_condition(&self) -> &Conditions {
        &BARRAGE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let target = mob.memories().get_copy(ATTACK_TARGET).map(|EntityRef(id)| id);
        match target.filter(|&target| fightable(mob, target)) {
            Some(target) => {
                self.target = target;
                true
            }
            None => false,
        }
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        engage(mob, self.target);
        self.fired = 0;
        self.unseen = 0;
        self.can_melee = true;
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        if !mob.glimpse(self.target).is_some_and(|glimpse| glimpse.alive)
            && let Some(EntityRef(player)) = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER)
        {
            self.target = player;
        }
        if !fightable(mob, self.target) || self.fired > MAX_DEBRIS {
            return false;
        }
        let Some(EntityRef(player)) = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER) else {
            return true;
        };
        let near = mob.glimpse(player).is_some_and(|glimpse| glimpse.alive) && distance_to(mob, player).is_some_and(|distance| distance as f32 <= SHOCKWAVE_RANGE as f32);
        !near || mob.memories().has(MemoryKind::WildfireShockwaveAttackCooldown)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        look_at(mob, self.target);
        let Some(target) = mob.glimpse(self.target) else {
            return;
        };
        if mob.has_line_of_sight(&target) {
            self.unseen = 0;
        } else {
            self.unseen += 1;
        }
        let [x, y, z] = mob.me.body.position;
        let height = f64::from(mob.me.size.height);
        let dx = target.position[0] - x;
        let dy = (target.position[1] + f64::from(target.size[1]) * 0.5) - (y + height * 0.5);
        let dz = target.position[2] - z;
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        if self.can_melee && distance_to(mob, self.target).is_some_and(|distance| (distance as f32) < MELEE_RANGE as f32) {
            mob.hurt_target(self.target);
            self.can_melee = false;
        } else {
            self.can_melee = true;
        }
        if self.unseen > UNSEEN_BEFORE_CHASE {
            let speed = f64::from(mob.me.living.speed);
            mob.controls.movement.set_wanted_position(target.position, speed);
        }
        let distance_sqr = mob.distance_to_sqr(target.position);
        let spread = distance_sqr.sqrt().sqrt() * 0.5 * DEBRIS_SPREAD;
        if !mob.data.boolean(crate::game::entities::data::SILENT) {
            voiced(mob, wildfire::SHOOT);
            mob.effects.push(Effect::LevelEvent(SHOOT_EVENT, mob.me.body.block_position(), 0));
        }
        let rotation = mob.me.body.rotation;
        for _ in 0..DEBRIS_PER_VOLLEY {
            let direction = [mob.random.triangle(dx, spread), dy, mob.random.triangle(dz, spread)];
            let at = [x, y + height * 0.5 + DEBRIS_LIFT, z];
            if let Some(debris) = super::super::nether::Fireball::new(SMALL_FIREBALL, at, direction, rotation) {
                mob.effects.push(Effect::Fireball(Box::new(debris.wildfire_debris())));
            }
            self.fired += 1;
        }
        self.cooldown = VOLLEY_COOLDOWN;
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        set_cooldown(mob, BARRAGE_COOLDOWN_MEMORY, BARRAGE_COOLDOWN);
    }
}

/// `WildfireShockwaveAttackTask`: with a player in reach, it rears up, and at 20 ticks hits everything about it but its
/// allies (and creative or spectating players) within six blocks, a ring of smoke for each.
#[derive(Default)]
struct Shockwave {
    target: i32,
    ticks: i32,
}

impl<'a> Task<MobCtx<'a>> for Shockwave {
    fn entry_condition(&self) -> &Conditions {
        &SHOCKWAVE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let nearest = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER).or_else(|| mob.memories().get_copy(ATTACK_TARGET)).map(|EntityRef(id)| id);
        let Some(target) = nearest else {
            return false;
        };
        let close = distance_to(mob, target).is_some_and(|distance| distance as f32 <= SHOCKWAVE_RANGE as f32);
        if close && fightable(mob, target) {
            self.target = target;
            return true;
        }
        false
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        engage(mob, self.target);
        if pose(mob) != SHOCKWAVE_POSE {
            let vibrating = crate::world::game_events::Source {
                uuid: mob.uuid,
                spectator: false,
                stepping_carefully: false,
                dampens_vibrations: false,
                projectile_owner: None,
                player: None,
                last_damager: None,
                stale: false,
            };
            mob.effects.push(Effect::GameEvent(calcite_data::GameEvent::named(ENTITY_ACTION), mob.me.body.position, crate::world::game_events::Context::of(Some(vibrating), None)));
            voiced(mob, wildfire::SHOCKWAVE);
            set_pose(mob, SHOCKWAVE_POSE);
        }
        self.ticks = 0;
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.ticks <= SHOCKWAVE_TICKS
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        look_at(mob, self.target);
        if self.ticks == SHOCKWAVE_AT {
            let area = mob.me.size.area(mob.me.body.position).inflate([SHOCKWAVE_RANGE; 3]);
            let me = mob.id;
            let struck: Vec<i32> = mob.store.search_with_players(&area).into_iter().filter(|&id| id != me).filter(|&id| shaken(mob, id)).collect();
            for id in struck {
                smoke_rings(mob);
                mob.hurt_target(id);
            }
        }
        self.ticks += 1;
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        set_pose(mob, IDLE_POSE);
        set_cooldown(mob, SHOCKWAVE_COOLDOWN_MEMORY, SHOCKWAVE_COOLDOWN);
    }
}

/// What the shockwave hits: in its reach, no creative or spectating player, none of its allies.
fn shaken(mob: &MobCtx<'_>, id: i32) -> bool {
    if let Some(player) = mob.players.iter().find(|player| player.glimpse.id == id) {
        return !player.spectator && !player.creative;
    }
    mob.store.get(id).is_some_and(|entity| !super::super::in_entity_tag(entity.kind, wildfire::ALLIES))
}

/// `spawnShockwaveParticles`: five rings of 48 smoke puffs, one to five blocks out, at the corners of the blocks they
/// fall in.
fn smoke_rings(mob: &mut MobCtx<'_>) {
    let [x, y, z] = mob.me.body.position;
    let slice = std::f32::consts::TAU / SHOCKWAVE_PARTICLES as f32;
    for radius in 1..SHOCKWAVE_WAVES {
        for particle in 0..SHOCKWAVE_PARTICLES {
            let angle = slice * particle as f32;
            let px = (x + f64::from(radius as f32 * calcite_java::mth::cos(f64::from(angle)))) as i32;
            let py = y as i32;
            let pz = (z + f64::from(radius as f32 * calcite_java::mth::sin(f64::from(angle)))) as i32;
            let height = py as f32 + 0.1 * radius as f32;
            mob.effects.push(Effect::Particle(LARGE_SMOKE, [f64::from(px), f64::from(height), f64::from(pz)]));
        }
    }
}

fn pose(mob: &MobCtx<'_>) -> i32 {
    match mob.data.get(wildfire::pose_slot()) {
        calcite_protocol::play::EntityValue::Id(_, id) => *id,
        _ => IDLE_POSE,
    }
}

fn set_pose(mob: &mut MobCtx<'_>, pose: i32) {
    let slot = wildfire::pose_slot();
    let serializer = match mob.data.get(slot) {
        calcite_protocol::play::EntityValue::Id(serializer, _) => *serializer,
        _ => return,
    };
    mob.synched.push((slot, calcite_protocol::play::EntityValue::Id(serializer, pose)));
}
