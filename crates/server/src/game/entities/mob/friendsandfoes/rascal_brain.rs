//! Friends & Foes' `RascalBrain` and the rascal's own tasks.
//!
//! Its activities, first valid wins: waiting for the player who found it, running from them, idling. The brain ticks,
//! then the activity is chosen (`RascalEntity.customServerAiStep`).

use calcite_ai::brain::behaviors::{CountDownCooldownTicks, LookAtTargetSink, MoveToTargetSink, RandomStroll, SetWalkTargetAwayFrom, Swim, entity_tracker};
use calcite_ai::brain::keys::{AVOID_TARGET, INTERACTION_TARGET, LOOK_TARGET, NEAREST_VISIBLE_ATTACKABLE_PLAYER};
use calcite_ai::brain::sensors::{NearestLivingEntitySensor, PlayerSensor};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, EntityRef, GateBehavior, MemoryKind, MemoryStatus, OneShot, PackedMemory, Seer, Task, Trigger,
    visible_closest,
};
use calcite_ai::MobView;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::{timed, type_id};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::rascal::{self, AVOID_TICKS, CAUGHT_TO_REWARD, NOD_COOLDOWN, NOD_COOLDOWN_MEMORY, Pose};
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::EffectInstance;
use crate::game::play::body::Footstep;
use crate::game::random_teleport::{Destination, Hard, find_landing};

const SWIM_CHANCE: f32 = 0.8;
const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const DEFAULT: (i32, i32) = (60, 60);
const AVOID_SPEED: f32 = 1.0;
const AVOID_DISTANCE: i32 = 32;
const STROLL_SPEED: f32 = 0.6;
const IDLE: (i32, i32) = (30, 60);
/// `RascalFindInteractionTargetTask.create(6)`.
const FIND_DISTANCE_SQR: f64 = 36.0;
/// `RascalWaitForPlayerTask`.
const WAIT_TICKS: i32 = 90;
const NOD_RANGE: f64 = 5.0;
const NOD_AT: i32 = 20;
const REWARD_AT: i32 = 40;
const THROW_AT: i32 = 62;
const INVISIBLE_TICKS: i32 = 200;
const PLAYER: &str = "minecraft:player";
const ENTITY_ACTION: &str = "minecraft:entity_action";
const VOICE_PITCH: (f32, f32) = (1.15, 1.3);
const VANISH_PITCH: (f32, f32) = (1.5, 1.6);
const VANISH_VOLUME: f32 = 2.0;
pub const GOOD_REWARD: &str = "friendsandfoes:rewards/rascal_good_reward";
const TELEPORT_ATTEMPTS: usize = 64;
const TELEPORT_SPREAD: f64 = 16.0;
const HIDE_DISTANCE: f64 = 10.0;
const MINESHAFTS: &str = "#minecraft:mineshaft";

const WAIT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::InteractionTarget, MemoryStatus::ValuePresent)];
const WAIT_ERASED: [MemoryKind; 1] = [MemoryKind::InteractionTarget];
const AVOID_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AvoidTarget, MemoryStatus::ValuePresent)];
const AVOID_ERASED: [MemoryKind; 1] = [MemoryKind::AvoidTarget];
const WAIT_ENTRY: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::NearestVisibleTargetablePlayer, MemoryStatus::Registered),
    (MemoryKind::InteractionTarget, MemoryStatus::ValuePresent),
    (MemoryKind::RascalNodCooldown, MemoryStatus::ValueAbsent),
];
const FIND_CONDITIONS: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::LookTarget, MemoryStatus::Registered),
    (MemoryKind::InteractionTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::VisibleMobs, MemoryStatus::ValuePresent),
];

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(Swim::new(SWIM_CHANCE), DEFAULT),
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(CountDownCooldownTicks::new(NOD_COOLDOWN_MEMORY), DEFAULT),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let wandering: Vec<(Box<MobBehavior>, i32)> =
        vec![(Box::new(OneShot::new(RandomStroll::stroll(STROLL_SPEED))), 2), (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 1)];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, Box::new(OneShot::new(FindInteractionTarget))), (0, Box::new(GateBehavior::run_one(&[], wandering)))];
    ActivityData::prioritized(Activity::Idle, behaviors)
}

fn wait() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![timed(WaitForPlayer::default(), (WAIT_TICKS, WAIT_TICKS))];
    ActivityData::ranked(Activity::RascalWait, 10, behaviors).requiring(&WAIT_REQUIREMENTS).erasing(&WAIT_ERASED)
}

fn avoid() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![Box::new(OneShot::new(SetWalkTargetAwayFrom::entity(AVOID_TARGET, AVOID_SPEED, AVOID_DISTANCE, true)))];
    ActivityData::ranked(Activity::Avoid, 10, behaviors).requiring(&AVOID_REQUIREMENTS).erasing(&AVOID_ERASED)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![Box::new(NearestLivingEntitySensor), Box::new(PlayerSensor)];
    let activities = vec![core(), idle(), wait(), avoid()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `RascalBrain.MEMORY_MODULES`, registered whether or not a task or sensor names them, as Java's brain does.
const REMEMBERED: [MemoryKind; 10] = [
    MemoryKind::VisibleMobs,
    MemoryKind::Path,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::AvoidTarget,
    MemoryKind::InteractionTarget,
    MemoryKind::NearestVisibleTargetablePlayer,
    MemoryKind::NearestPlayers,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::RascalNodCooldown,
];

/// `RascalBrain.updateActivities`, after the brain has ticked; and whether it hides now, as its sounds ask.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::RascalWait, Activity::Avoid, Activity::Idle]);
    let player = type_id(PLAYER);
    let hidden = mob.memories().get_copy(AVOID_TARGET).is_some_and(|EntityRef(id)| mob.living(id).is_some_and(|living| living.kind == player));
    if let Some(state) = mob.fnf.rascal.as_deref_mut() {
        state.hidden = hidden;
    }
}

impl MobCtx<'_> {
    fn rascal_named(&self) -> bool {
        self.fnf.rascal.as_deref().is_some_and(|state| state.named)
    }

    fn rascal_caught(&self) -> i32 {
        match self.pending(rascal::caught_slot()) {
            EntityValue::Int(count) => *count,
            _ => 0,
        }
    }

    fn set_rascal_pose(&mut self, pose: Pose) {
        self.synched.push(rascal::pose_value(pose));
    }

    fn rascal_pose(&self) -> i32 {
        match self.pending(rascal::pose_slot()) {
            EntityValue::Id(_, pose) => *pose,
            _ => Pose::Idle as i32,
        }
    }

    fn set_rascal_ambient(&mut self, on: bool) {
        if let Some(state) = self.fnf.rascal.as_deref_mut() {
            state.ambient_sounds = on;
        }
    }

    fn rascal_sound(&mut self, sound: &str, volume: f32, pitch: (f32, f32)) {
        if self.data.boolean(SILENT) {
            return;
        }
        let step = Footstep { sound: crate::game::sounds::sound_id(sound).into(), volume, pitch: rascal::unseeded_pitch(pitch), position: self.me.body.position };
        self.effects.push(Effect::Sound(step, crate::game::sounds::NEUTRAL));
    }

    /// `ParticleSpawner.spawnParticles`, from the brain.
    fn rascal_particles(&mut self, particle: &str) {
        let size = self.me.size;
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        for _ in 0..16 {
            let [x, y, z] = self.me.body.position;
            let random = &mut *self.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02];
            self.effects.push(Effect::particles(particle, at, 1, spread.map(|axis| axis as f32), 0.1));
        }
    }

    /// `RascalBrain.setNodCooldown`, then `onCooldown`: ten seconds before it nods again, and it runs from whoever
    /// found it.
    fn set_nod_cooldown(&mut self) {
        let cooldown = self.random().next_int_between_inclusive(NOD_COOLDOWN.0, NOD_COOLDOWN.1);
        self.memories_mut().set(NOD_COOLDOWN_MEMORY, cooldown);
        if self.rascal_named() {
            return;
        }
        let Some(target) = self.memories().get_copy(INTERACTION_TARGET) else {
            return;
        };
        for kind in [MemoryKind::LookTarget, MemoryKind::WalkTarget, MemoryKind::InteractionTarget] {
            self.memories_mut().erase(kind);
        }
        let time_to_live = self.random().next_int_between_inclusive(AVOID_TICKS.0, AVOID_TICKS.1);
        self.memories_mut().set_with_expiry(AVOID_TARGET, target, i64::from(time_to_live));
    }

    /// `tryToTeleport`: up to 64 random spots within eight blocks, among the mineshaft's pieces, until one lands it
    /// more than ten blocks from the player. Riding, it would dismount first; it never rides here.
    fn rascal_hide(&mut self, target: i32) {
        let level = &self.me.world.levels[self.me.level];
        let (bottom, top) = (f64::from(level.min_y()), f64::from(level.min_y() + level.dimension_type.logical_height - 1));
        for _ in 0..TELEPORT_ATTEMPTS {
            let [px, py, pz] = self.me.body.position;
            let x = px + (self.random.next_double() - 0.5) * TELEPORT_SPREAD;
            let y = (py + f64::from(self.random.next_int_bounded(8) - 4)).clamp(bottom, top);
            let z = pz + (self.random.next_double() - 0.5) * TELEPORT_SPREAD;
            let level = &self.me.world.levels[self.me.level];
            if !level.has_structure_piece_of([x as i32, y as i32, z as i32], &[MINESHAFTS]) {
                continue;
            }
            let destination = Destination { world: self.me.world, level: self.me.level, size: self.me.size, hard: Hard::Store(self.store) };
            let Some(landing) = find_landing(&destination, [x, y, z], |_| false) else {
                continue;
            };
            let rotation = self.me.body.rotation;
            self.me.body.snap_to(landing, rotation);
            self.stop_navigation();
            let far = self.glimpse(target).is_some_and(|seen| (0..3).map(|axis| (seen.position[axis] - landing[axis]).powi(2)).sum::<f64>().sqrt() > HIDE_DISTANCE);
            if far {
                return;
            }
        }
    }

    fn player_playing(&self, id: i32) -> bool {
        self.players.iter().any(|player| player.glimpse.id == id && !player.spectator && !player.creative)
    }
}

/// `RascalFindInteractionTargetTask`: the nearest player it sees within six blocks, in survival or adventure, is the
/// one who found it.
struct FindInteractionTarget;

impl<'a> Trigger<MobCtx<'a>> for FindInteractionTarget {
    fn conditions(&self) -> &Conditions {
        &FIND_CONDITIONS
    }

    fn run(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        let player = type_id(PLAYER);
        let position = mob.me.body.position;
        let found = visible_closest(mob, |mob, living| {
            living.kind == player && living.glimpse.distance_to_sqr(position) <= FIND_DISTANCE_SQR && mob.player_playing(living.id())
        });
        let Some(found) = found else {
            return false;
        };
        mob.memories_mut().set(INTERACTION_TARGET, EntityRef(found.id()));
        mob.memories_mut().set(LOOK_TARGET, entity_tracker(found.id(), true));
        true
    }
}

/// `RascalWaitForPlayerTask`: caught, it stops and looks at the player, nods, and the third time gives a reward and
/// leaves for good; otherwise it vanishes and turns up elsewhere in the mineshaft.
#[derive(Default)]
struct WaitForPlayer {
    target: Option<i32>,
    ticks: i32,
}

impl WaitForPlayer {
    fn look_at_target(&self, mob: &mut MobCtx<'_>) {
        let Some(seen) = self.target.and_then(|target| mob.glimpse(target)) else {
            return;
        };
        let (body, controls) = mob.parts();
        controls.look.set_look_at(body, [seen.position[0], seen.eye_y, seen.position[2]]);
    }

    /// `startNodAnimation` and `startGiveRewardAnimation`: its sound, an action others can sense, and the pose.
    fn animate(mob: &mut MobCtx<'_>, pose: Pose, sound: &str) {
        if mob.rascal_pose() == pose as i32 {
            return;
        }
        mob.rascal_sound(sound, 1.0, VOICE_PITCH);
        mob.own_event(ENTITY_ACTION);
        mob.set_rascal_pose(pose);
    }
}

impl<'a> Task<MobCtx<'a>> for WaitForPlayer {
    fn entry_condition(&self) -> &Conditions {
        &WAIT_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if mob.rascal_named() {
            return false;
        }
        let target = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER).or_else(|| mob.memories().get_copy(INTERACTION_TARGET));
        let Some(EntityRef(target)) = target else {
            return false;
        };
        let Some(seen) = mob.glimpse(target) else {
            return false;
        };
        let distance: f64 = (0..3).map(|axis| (seen.position[axis] - mob.me.body.position[axis]).powi(2)).sum::<f64>().sqrt();
        let player = mob.players.iter().any(|player| player.glimpse.id == target);
        if distance as f32 > NOD_RANGE as f32 || !seen.alive || player && !mob.player_playing(target) {
            return false;
        }
        self.target = Some(target);
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.fnf_stop_movement(false);
        if let Some(target) = self.target {
            mob.memories_mut().set(LOOK_TARGET, entity_tracker(target, true));
        }
        self.look_at_target(mob);
        mob.tick_fnf_look(false);
        self.ticks = 0;
        let caught = mob.rascal_caught() + 1;
        mob.synched.push((rascal::caught_slot(), EntityValue::Int(caught)));
        mob.set_rascal_ambient(false);
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.ticks <= WAIT_TICKS
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let rewarding = mob.rascal_caught() == CAUGHT_TO_REWARD;
        if self.ticks == NOD_AT {
            mob.rascal_particles("minecraft:happy_villager");
            WaitForPlayer::animate(mob, Pose::Nod, rascal::NOD_SOUND);
            self.look_at_target(mob);
        }
        if self.ticks == REWARD_AT && rewarding {
            WaitForPlayer::animate(mob, Pose::GiveReward, rascal::REWARD_SOUND);
        }
        if self.ticks == THROW_AT
            && rewarding
            && let Some(target) = self.target
            && let Some(player) = mob.players.iter().find(|player| player.glimpse.id == target)
        {
            let [x, y, z] = player.glimpse.position;
            mob.effects.push(Effect::RascalReward(player.uuid, [x, y + 1.0, z]));
        }
        self.ticks += 1;
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.rascal_named() {
            mob.rascal_particles("minecraft:cloud");
            mob.rascal_sound(rascal::DISAPPEAR_SOUND, VANISH_VOLUME, VANISH_PITCH);
            if mob.rascal_caught() == CAUGHT_TO_REWARD {
                mob.effects.push(Effect::Discard);
                return;
            }
            let invisibility = EffectInstance::new(calcite_data::effect_ids::INVISIBILITY, INVISIBLE_TICKS, 0, false, true);
            mob.effects.push(Effect::Afflict(mob.id, Box::new(invisibility)));
            if let Some(target) = self.target {
                mob.rascal_hide(target);
            }
        }
        mob.set_rascal_pose(Pose::Idle);
        mob.set_nod_cooldown();
        mob.set_rascal_ambient(true);
    }
}
