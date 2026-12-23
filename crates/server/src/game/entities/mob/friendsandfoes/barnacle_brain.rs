//! Friends & Foes' `BarnacleBrain` and the barnacle's own tasks and sensors.
//!
//! Its activities, first valid wins: fighting what it targets, keeping away from what it fears, hiding in kelp or
//! seagrass it found, else idling. Fighting, it reaches out with its tentacle for a player in the water (or the boat
//! they ride) and drags them down, and bites whatever comes close.

use calcite_ai::brain::behaviors::{
    CountDownCooldownTicks, LookAtTargetSink, MeleeAttack, MoveToTargetSink, SetWalkTargetFromAttackTargetIfTargetOutOfReach, SetWalkTargetFromLookTarget,
    StartAttacking, StopAttackingIfTargetInvalid, SwimStroll, look_at_entity, set_walk_and_look_target_memories,
};
use calcite_ai::brain::keys::{
    ANGRY_AT, ATTACK_COOLING_DOWN, AVOID_TARGET, HAS_HUNTING_COOLDOWN, NEAREST_ATTACKABLE, NEAREST_VISIBLE_ATTACKABLE_PLAYER, WALK_TARGET,
};
use calcite_ai::brain::sensors::{HurtBySensor, NearestLivingEntitySensor, PlayerSensor, attackable, attackable_ignoring_line_of_sight};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, EntityRef, Fixed, GateBehavior, GlobalPos, MemoryKind, MemoryStatus, OneShot, PackedMemory,
    PositionTracker, Seer, Sensor, Task, Trigger, WalkTarget, tracker_position, visible_closest,
};
use calcite_ai::brain::BrainMob;
use calcite_ai::{CombatView, Glimpse, MobView};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::timed;
use super::super::hurt::in_entity_tag;
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::barnacle::{
    self, AVOID_TARGETS, HIDING_SPOT, HIDING_SPOT_COOLDOWN, HIDING_SPOT_COOLDOWN_MEMORY, PREY, Pose, TENTACLE_COOLDOWN, TENTACLE_COOLDOWN_MEMORY,
    TENTACLE_RETRY_COOLDOWN, Tentacle,
};
use crate::game::entities::tick::Effect;

const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const DEFAULT: (i32, i32) = (60, 60);
const MELEE_COOLDOWN: i32 = 20;
const CHASE_SPEED: f32 = 1.0;
const WANDER_SPEED: f32 = 0.5;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE: (i32, i32) = (60, 120);
/// `SetSwimTargetAwayFrom.entity(AVOID_TARGET, 1.4F, 16, true)`.
const AVOID_SPEED: f32 = 1.4;
const AVOID_DISTANCE: f64 = 16.0;
const FLEE_HORIZONTAL: i32 = 16;
const FLEE_VERTICAL: i32 = 7;
const FLEE_TRIES: i32 = 10;
/// `BarnacleBrain.setHuntingCooldown` and `setAngerTarget`.
const HUNTING_COOLDOWN: i64 = 2400;
const ANGER: i64 = 400;
/// `BarnacleSpecificSensor`: what it fears, within 16 blocks, it keeps away from for 5 to 10 seconds.
const AVOID_DETECTION_SQR: f64 = 256.0;
const AVOID_MEMORY: (i32, i32) = (100, 200);
/// `BarnacleAttackablesSensor`: prey within 8 blocks.
const PREY_DETECTION_SQR: f64 = 64.0;
/// `BarnacleTentacleAttackTask`.
const TENTACLE_TICKS: i32 = 1014;
const APPROACH_TIMEOUT: i32 = 200;
const MAX_DRAG: i32 = 800;
const GRAB_TICKS: i32 = 14;
const ATTACK_RANGE: f64 = 6.0;
const MAX_TENTACLE_LENGTH: f64 = 9.0;
const TENTACLE_HOLD_DISTANCE: f64 = 1.0;
const PULL_SHARE: f64 = 0.3;
const MAX_PULL: f64 = 0.5;
const DIVE: f64 = 0.02;
const OUT_OF_WATER_TICKS: i32 = 20;
const APPROACH_SPEED: f64 = 0.8;
const SWIM_EVERY: i32 = 4;
const BOAT_SQUEEZE_EVERY: i32 = 10;
const BOAT_SQUEEZE: f32 = 1.2;
const SQUEEZE_EVERY: i32 = 20;
const SQUEEZE: f32 = 2.0;
const GRABBED_SEARCH: f64 = 16.0;
/// `BarnacleLocateHidingSpotTask`, `BarnacleTravelToHidingSpotTask` and `BarnacleHideTask`.
const SEARCH_HORIZONTAL: i32 = 16;
const SEARCH_VERTICAL: i32 = 8;
const TRAVEL_TICKS: i32 = 600;
const HIDE_TICKS: (i32, i32) = (400, 1200);
const HIDE_SPEED: f32 = 0.6;
const HIDE_CLOSE_ENOUGH: i32 = 1;
const AT_HIDING_SPOT: f64 = 1.5;
const MAX_DRIFT: f64 = 2.5;

const FIGHT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AttackTarget, MemoryStatus::ValuePresent)];
const FIGHT_ERASED: [MemoryKind; 1] = [MemoryKind::AttackTarget];
const AVOID_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AvoidTarget, MemoryStatus::ValuePresent)];
const AVOID_ERASED: [MemoryKind; 1] = [MemoryKind::AvoidTarget];
const HIDE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::BarnacleHidingSpotPos, MemoryStatus::ValuePresent)];
const TENTACLE_ENTRY: [(MemoryKind, MemoryStatus); 6] = [
    (MemoryKind::AttackTarget, MemoryStatus::ValuePresent),
    (MemoryKind::WalkTarget, MemoryStatus::Registered),
    (MemoryKind::LookTarget, MemoryStatus::Registered),
    (MemoryKind::CantReachWalkTargetSince, MemoryStatus::Registered),
    (MemoryKind::AttackCoolingDown, MemoryStatus::Registered),
    (MemoryKind::BarnacleTentacleAttackCooldown, MemoryStatus::ValueAbsent),
];
const LOCATE_ENTRY: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::BarnacleHidingSpotPos, MemoryStatus::ValueAbsent),
    (MemoryKind::BarnacleHidingSpotLocatingCooldown, MemoryStatus::ValueAbsent),
    (MemoryKind::AttackTarget, MemoryStatus::ValueAbsent),
];
const TRAVEL_ENTRY: [(MemoryKind, MemoryStatus); 5] = [
    (MemoryKind::BarnacleHidingSpotPos, MemoryStatus::ValuePresent),
    (MemoryKind::WalkTarget, MemoryStatus::Registered),
    (MemoryKind::LookTarget, MemoryStatus::Registered),
    (MemoryKind::AttackTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::AvoidTarget, MemoryStatus::ValueAbsent),
];
const HIDE_ENTRY: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::BarnacleHidingSpotPos, MemoryStatus::ValuePresent),
    (MemoryKind::AttackTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::AvoidTarget, MemoryStatus::ValueAbsent),
];
const AWAY_ENTRY: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::WalkTarget, MemoryStatus::Registered), (MemoryKind::AvoidTarget, MemoryStatus::ValuePresent)];

/// `BarnacleBrain.MEMORY_MODULES`, registered whether or not a task or sensor names them, as Java's brain does.
const REMEMBERED: [MemoryKind; 20] = [
    MemoryKind::Mobs,
    MemoryKind::VisibleMobs,
    MemoryKind::NearestPlayers,
    MemoryKind::NearestVisiblePlayer,
    MemoryKind::NearestVisibleTargetablePlayer,
    MemoryKind::NearestAttackable,
    MemoryKind::HurtBy,
    MemoryKind::HurtByEntity,
    MemoryKind::AngryAt,
    MemoryKind::Path,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::AvoidTarget,
    MemoryKind::AttackTarget,
    MemoryKind::AttackCoolingDown,
    MemoryKind::HasHuntingCooldown,
    MemoryKind::BarnacleTentacleAttackCooldown,
    MemoryKind::BarnacleHidingSpotPos,
    MemoryKind::BarnacleHidingSpotLocatingCooldown,
];

fn one_shot<T: for<'a> Trigger<MobCtx<'a>> + 'static>(trigger: T) -> Box<MobBehavior> {
    Box::new(OneShot::new(trigger))
}

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(CountDownCooldownTicks::new(TENTACLE_COOLDOWN_MEMORY), DEFAULT),
        timed(CountDownCooldownTicks::new(HIDING_SPOT_COOLDOWN_MEMORY), DEFAULT),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

/// `makeRandomWanderTask`: swim about, swim to what it looks at, or wait.
fn wander() -> Box<MobBehavior> {
    let choices: Vec<(Box<MobBehavior>, i32)> = vec![
        (one_shot(SwimStroll::new(WANDER_SPEED)), 2),
        (one_shot(SetWalkTargetFromLookTarget::new(Fixed(WANDER_SPEED), LOOK_WALK_CLOSE_ENOUGH)), 1),
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 2),
    ];
    Box::new(GateBehavior::run_one(&[], choices))
}

fn start_attacking() -> Box<MobBehavior> {
    one_shot(StartAttacking::new(nearest_valid_attack_target))
}

fn idle() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, start_attacking()), (1, timed(LocateHidingSpot, (1, 1))), (2, wander())];
    ActivityData::prioritized(Activity::Idle, behaviors)
}

fn hide() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> =
        vec![(0, start_attacking()), (1, timed(TravelToHidingSpot, (TRAVEL_TICKS, TRAVEL_TICKS))), (2, timed(Hide, HIDE_TICKS))];
    ActivityData::prioritized(Activity::BarnacleHide, behaviors).requiring(&HIDE_REQUIREMENTS)
}

fn fight() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, one_shot(StopAttackingIfTargetInvalid::with(out_of_reach_of_water, stopped_attacking, true))),
        (1, timed(TentacleAttack::default(), (TENTACLE_TICKS, TENTACLE_TICKS))),
        (2, one_shot(SetWalkTargetFromAttackTargetIfTargetOutOfReach::new(Fixed(CHASE_SPEED)))),
        (3, one_shot(MeleeAttack::new(MELEE_COOLDOWN))),
    ];
    ActivityData::prioritized(Activity::Fight, behaviors).requiring(&FIGHT_REQUIREMENTS).erasing(&FIGHT_ERASED)
}

fn avoid() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![one_shot(SwimAwayFrom), wander()];
    ActivityData::ranked(Activity::Avoid, 10, behaviors).requiring(&AVOID_REQUIREMENTS).erasing(&AVOID_ERASED)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> =
        vec![Box::new(NearestLivingEntitySensor), Box::new(PlayerSensor), Box::new(HurtBySensor), Box::new(AttackablesSensor), Box::new(SpecificSensor)];
    let activities = vec![core(), fight(), avoid(), hide(), idle()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `BarnacleEntity.customServerAiStep`, after the brain has ticked: `BarnacleBrain.updateActivities`, then a bite
/// that has shown long enough ends.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::Fight, Activity::Avoid, Activity::BarnacleHide, Activity::Idle]);
    if mob.barnacle_pose() != Pose::Attack {
        return;
    }
    let ended = mob.fnf.barnacle.as_deref_mut().is_some_and(|state| {
        state.attack_animation_ticks -= 1;
        state.attack_animation_ticks <= 0
    });
    if ended {
        mob.barnacle_set_pose(Pose::Idle);
    }
}

/// `hurtServer`'s `BarnacleBrain.setAngerTarget`: angry for 20 seconds at a living attacker it may attack.
pub fn hurt_by(mob: &mut MobCtx<'_>, attacker: i32) {
    if mob.fnf.barnacle.is_none() {
        return;
    }
    let uuid = match mob.barnacle_player(attacker) {
        Some(player) => player.uuid,
        None => match mob.store.get(attacker) {
            Some(entity) => entity.uuid,
            None => return,
        },
    };
    if !mob.combatant(attacker).is_some_and(|combatant| attackable_ignoring_line_of_sight(mob, &combatant)) {
        return;
    }
    mob.memories_mut().erase(MemoryKind::CantReachWalkTargetSince);
    mob.memories_mut().set_with_expiry(ANGRY_AT, uuid, ANGER);
}

/// `findNearestValidAttackTarget`: what it is angry at, if that is in the water or a boat; else a player it can
/// reach with its tentacle; else prey it sensed.
fn nearest_valid_attack_target(mob: &mut MobCtx<'_>) -> Option<i32> {
    let angry_at = mob.memories().get_copy(ANGRY_AT).and_then(|uuid| mob.living_by_uuid(uuid)).map(|(living, _)| living.id());
    if let Some(target) = angry_at
        && mob.combatant(target).is_some_and(|combatant| attackable_ignoring_line_of_sight(mob, &combatant))
        && mob.barnacle_in_water_or_boat(target)
    {
        return Some(target);
    }
    if let Some(EntityRef(player)) = mob.memories().get_copy(NEAREST_VISIBLE_ATTACKABLE_PLAYER)
        && mob.barnacle_valid_tentacle_target(player)
    {
        return Some(player);
    }
    mob.memories().get_copy(NEAREST_ATTACKABLE).map(|EntityRef(id)| id)
}

/// `shouldStopAttacking`: once its target is out of the water and any boat.
fn out_of_reach_of_water(mob: &mut MobCtx<'_>, target: i32) -> bool {
    !mob.barnacle_in_water_or_boat(target)
}

/// `onStopAttacking`: done with prey, it leaves fish alone for two minutes.
fn stopped_attacking(mob: &mut MobCtx<'_>, target: i32) {
    if mob.store.get(target).is_some_and(|entity| in_entity_tag(entity.kind, PREY)) {
        mob.memories_mut().set_with_expiry(HAS_HUNTING_COOLDOWN, true, HUNTING_COOLDOWN);
    }
}

/// `BarnacleAttackablesSensor`: the nearest fish or squid it sees within eight blocks, in the water, while it is not
/// done hunting.
struct AttackablesSensor;

fn is_prey(mob: &mut MobCtx<'_>, living: &calcite_ai::brain::Living) -> bool {
    living.glimpse.distance_to_sqr(mob.me.body.position) <= PREY_DETECTION_SQR
        && mob.store.get(living.id()).is_some_and(|entity| entity.in_water())
        && !mob.memories().has(MemoryKind::HasHuntingCooldown)
        && in_entity_tag(living.kind as usize, PREY)
        && mob.combatant(living.id()).is_some_and(|combatant| attackable(mob, &combatant))
}

impl<'a> Sensor<MobCtx<'a>> for AttackablesSensor {
    fn requires(&self) -> Vec<MemoryKind> {
        vec![MemoryKind::NearestAttackable, MemoryKind::HasHuntingCooldown]
    }

    fn sense(&mut self, mob: &mut MobCtx<'a>) {
        let nearest = if mob.memories().has(MemoryKind::VisibleMobs) { visible_closest(mob, is_prey) } else { None };
        mob.memories_mut().set_or_erase(NEAREST_ATTACKABLE, nearest.map(|living| EntityRef(living.id())));
    }
}

/// `BarnacleSpecificSensor`: the nearest axolotl, pufferfish or nautilus it sees within 16 blocks, kept away from for
/// 5 to 10 seconds by its own random.
struct SpecificSensor;

impl<'a> Sensor<MobCtx<'a>> for SpecificSensor {
    fn requires(&self) -> Vec<MemoryKind> {
        vec![MemoryKind::AvoidTarget]
    }

    fn sense(&mut self, mob: &mut MobCtx<'a>) {
        let feared = visible_closest(mob, |mob, living| {
            in_entity_tag(living.kind as usize, AVOID_TARGETS) && living.glimpse.distance_to_sqr(mob.me.body.position) <= AVOID_DETECTION_SQR
        });
        let Some(feared) = feared else {
            return;
        };
        let time_to_live = mob.random().next_int_between_inclusive(AVOID_MEMORY.0, AVOID_MEMORY.1);
        mob.memories_mut().set_with_expiry(AVOID_TARGET, EntityRef(feared.id()), i64::from(time_to_live));
    }
}

/// F&F's `SetSwimTargetAwayFrom`: within 16 blocks of what it fears, it swims to water away from it, unless it already
/// swims away; up to ten tries for a spot in water.
struct SwimAwayFrom;

impl<'a> Trigger<MobCtx<'a>> for SwimAwayFrom {
    fn conditions(&self) -> &Conditions {
        &AWAY_ENTRY
    }

    fn run(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        let Some(EntityRef(feared)) = mob.memories().get_copy(AVOID_TARGET) else {
            return false;
        };
        let Some(avoid) = mob.glimpse(feared).map(|glimpse| glimpse.position) else {
            return false;
        };
        let position = mob.me.body.position;
        if mob.distance_to_sqr(avoid) >= AVOID_DISTANCE * AVOID_DISTANCE {
            return false;
        }
        if let Some(current) = mob.memories().get_copy(WALK_TARGET)
            && current.speed == AVOID_SPEED
            && let Some(walking) = tracker_position(mob, current.target)
        {
            let heading = [0, 1, 2].map(|axis| walking[axis] - position[axis]);
            let away = [0, 1, 2].map(|axis| avoid[axis] - position[axis]);
            if heading[0] * away[0] + heading[1] * away[1] + heading[2] * away[2] < 0.0 {
                return false;
            }
        }
        for _ in 0..FLEE_TRIES {
            let flee = calcite_ai::pos_away(mob, FLEE_HORIZONTAL, FLEE_VERTICAL, avoid);
            if let Some(flee) = flee {
                let block = flee.map(|axis| axis.floor() as i32);
                if mob.me.block(block).fluid().is_water() {
                    mob.memories_mut().set(WALK_TARGET, WalkTarget { target: PositionTracker::Block(block), speed: AVOID_SPEED, close_enough: 0 });
                    break;
                }
            }
        }
        true
    }
}

/// `BarnacleLocateHidingSpotTask`: in the water, it picks at random a bit of kelp or seagrass on the sea floor within
/// 16 blocks, or waits 10 to 60 seconds to look again.
struct LocateHidingSpot;

impl<'a> Task<MobCtx<'a>> for LocateHidingSpot {
    fn entry_condition(&self) -> &Conditions {
        &LOCATE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.me.in_water
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let [x, y, z] = mob.me.body.block_position();
        let mut spots = Vec::new();
        for dz in -SEARCH_HORIZONTAL..=SEARCH_HORIZONTAL {
            for dy in -SEARCH_VERTICAL..=SEARCH_VERTICAL {
                for dx in -SEARCH_HORIZONTAL..=SEARCH_HORIZONTAL {
                    let within = dx * dx + dy * dy + dz * dz < SEARCH_HORIZONTAL * SEARCH_HORIZONTAL;
                    let spot = [x + dx, y + dy, z + dz];
                    if within && barnacle::is_hiding_spot(|block| mob.me.block(block), spot) {
                        spots.push(spot);
                    }
                }
            }
        }
        if spots.is_empty() {
            mob.barnacle_hiding_cooldown();
            return;
        }
        let spot = spots[mob.random().next_int_bounded(spots.len() as i32) as usize];
        let dimension = mob.me.world.levels[mob.me.level].name.clone();
        mob.memories_mut().set(HIDING_SPOT, GlobalPos { dimension, pos: spot });
    }
}

/// `BarnacleTravelToHidingSpotTask`: it swims to its hiding spot for up to 30 seconds, and forgets a spot it can't
/// reach, or that is gone.
struct TravelToHidingSpot;

impl<'a> Task<MobCtx<'a>> for TravelToHidingSpot {
    fn entry_condition(&self) -> &Conditions {
        &TRAVEL_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.barnacle_hiding_spot().is_some_and(|spot| mob.me.in_water && mob.barnacle_spot_still_hides(spot) && !mob.barnacle_at(spot, AT_HIDING_SPOT))
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.barnacle_swim_to_hiding_spot();
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.barnacle_hiding_spot().is_some_and(|spot| {
            mob.me.in_water
                && !mob.memories().has(MemoryKind::AttackTarget)
                && !mob.memories().has(MemoryKind::AvoidTarget)
                && mob.barnacle_spot_still_hides(spot)
                && (!mob.barnacle_at(spot, AT_HIDING_SPOT) || !mob.navigation_done())
        })
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if mob.navigation_done() {
            mob.barnacle_swim_to_hiding_spot();
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        if let Some(spot) = mob.barnacle_hiding_spot()
            && (!mob.barnacle_at(spot, AT_HIDING_SPOT) || !mob.barnacle_spot_still_hides(spot))
        {
            mob.memories_mut().erase(MemoryKind::BarnacleHidingSpotPos);
            mob.barnacle_hiding_cooldown();
        }
    }
}

/// `BarnacleHideTask`: at its spot it stops and hides for 20 to 60 seconds, unless it drifts off or has something to
/// fight or fear; then it forgets the spot and waits before it looks for another.
struct Hide;

impl<'a> Task<MobCtx<'a>> for Hide {
    fn entry_condition(&self) -> &Conditions {
        &HIDE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.barnacle_hiding_spot().is_some_and(|spot| mob.me.in_water && mob.barnacle_at(spot, AT_HIDING_SPOT))
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.stop_navigation();
        mob.memories_mut().erase(MemoryKind::WalkTarget);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.barnacle_hiding_spot().is_some_and(|spot| {
            mob.me.in_water && !mob.memories().has(MemoryKind::AttackTarget) && !mob.memories().has(MemoryKind::AvoidTarget) && mob.barnacle_at(spot, MAX_DRIFT)
        })
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::BarnacleHidingSpotPos);
        mob.barnacle_hiding_cooldown();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Grip {
    Approach,
    Grab,
    Drag,
    #[default]
    Done,
}

/// `BarnacleTentacleAttackTask`: it swims at a player in the water for up to ten seconds; within six blocks of its
/// mouth and in sight it grabs them (or the boat they ride), bites after the tentacle wraps, then drags them toward
/// its mouth and down, squeezing, for up to 40 seconds, until they get free, die, or leave the water for a second.
#[derive(Default)]
struct TentacleAttack {
    grip: Grip,
    ticks: i32,
    out_of_water: i32,
    grabbed_once: bool,
    target: i32,
    grabbed: Option<i32>,
}

impl TentacleAttack {
    fn approach(&mut self, mob: &mut MobCtx<'_>) {
        if !mob.barnacle_valid_tentacle_target(self.target) {
            self.grip = Grip::Done;
            return;
        }
        let grab = mob.barnacle_grab_point(self.target);
        if mob.barnacle_distance_from_mouth(grab).is_some_and(|distance| distance <= ATTACK_RANGE) && mob.barnacle_sees(self.target) {
            self.grab(mob, grab);
        } else if self.ticks >= APPROACH_TIMEOUT {
            self.grip = Grip::Done;
        } else if self.ticks % SWIM_EVERY == 0 {
            mob.move_to_entity(self.target, APPROACH_SPEED);
        }
    }

    fn grab(&mut self, mob: &mut MobCtx<'_>, grabbed: i32) {
        self.grip = Grip::Grab;
        self.ticks = 0;
        self.grabbed_once = true;
        self.grabbed = Some(grabbed);
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        mob.memories_mut().erase(MemoryKind::CantReachWalkTargetSince);
        mob.stop_navigation();
        mob.barnacle_set_tentacle_target(Some(grabbed));
        if mob.barnacle_pose() != Pose::TentacleAttack {
            mob.barnacle_set_pose(Pose::TentacleAttack);
        }
    }

    fn drag(&mut self, mob: &mut MobCtx<'_>) {
        let target = self.target;
        let mut grabbed = self.grabbed.unwrap_or(target);
        if grabbed != target && (!mob.barnacle_alive(grabbed) || !mob.barnacle_carries(grabbed, target)) {
            grabbed = target;
            self.grabbed = Some(target);
            mob.barnacle_set_tentacle_target(Some(target));
        }
        let too_far = mob.barnacle_distance_from_mouth(grabbed).is_none_or(|distance| distance > MAX_TENTACLE_LENGTH);
        if !mob.barnacle_alive(target) || !mob.me.in_water || self.ticks > MAX_DRAG || too_far {
            self.grip = Grip::Done;
            return;
        }
        if grabbed == target && !mob.barnacle_touching_water(grabbed) {
            self.out_of_water += 1;
        } else {
            self.out_of_water = 0;
        }
        if self.out_of_water > OUT_OF_WATER_TICKS {
            self.grip = Grip::Done;
            return;
        }
        mob.barnacle_pull(grabbed);
        mob.barnacle_dive();
        if grabbed != target && self.ticks % BOAT_SQUEEZE_EVERY == 0 {
            mob.effects.push(Effect::Tentacle(Tentacle::Squeeze { held: grabbed, amount: BOAT_SQUEEZE, from: mob.me.body.position }));
        }
        if grabbed == target && self.ticks % SQUEEZE_EVERY == 0 {
            mob.effects.push(Effect::Tentacle(Tentacle::Squeeze { held: target, amount: SQUEEZE, from: mob.me.body.position }));
        }
    }
}

impl<'a> Task<MobCtx<'a>> for TentacleAttack {
    fn entry_condition(&self) -> &Conditions {
        &TENTACLE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let Some(EntityRef(target)) = mob.memories().get_copy(calcite_ai::brain::keys::ATTACK_TARGET) else {
            return false;
        };
        if mob.me.in_water && mob.barnacle_valid_tentacle_target(target) && mob.barnacle_sees(target) && !mob.barnacle_grabbed_by_another(target) {
            self.target = target;
            return true;
        }
        false
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        self.grip = Grip::Approach;
        self.ticks = 0;
        self.out_of_water = 0;
        self.grabbed_once = false;
        self.grabbed = None;
        mob.memories_mut().set_with_expiry(ATTACK_COOLING_DOWN, true, i64::from(TENTACLE_TICKS));
        let me = mob.me();
        look_at_entity(mob, me, self.target);
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        mob.move_to_entity(self.target, APPROACH_SPEED);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.grip != Grip::Done
            && mob.barnacle_alive(self.target)
            && mob.memories().has(MemoryKind::AttackTarget)
            && !mob.memories().has(MemoryKind::BarnacleTentacleAttackCooldown)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.barnacle_look_at(self.target);
        self.ticks += 1;
        match self.grip {
            Grip::Approach => self.approach(mob),
            Grip::Grab => {
                mob.stop_navigation();
                if self.ticks >= GRAB_TICKS {
                    self.grip = Grip::Drag;
                    self.ticks = 0;
                    mob.hurt_target(self.target);
                }
            }
            Grip::Drag => {
                mob.stop_navigation();
                self.drag(mob);
            }
            Grip::Done => {}
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if let Some(boat) = self.grabbed.filter(|&grabbed| mob.barnacle_is_boat(grabbed)) {
            mob.effects.push(Effect::Tentacle(Tentacle::Release { boat }));
        }
        mob.barnacle_set_tentacle_target(None);
        if mob.barnacle_pose() == Pose::TentacleAttack {
            mob.barnacle_set_pose(Pose::Idle);
        }
        mob.stop_navigation();
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        mob.memories_mut().erase(MemoryKind::AttackCoolingDown);
        if !mob.memories().has(MemoryKind::BarnacleTentacleAttackCooldown) {
            let (low, high) = if self.grabbed_once { TENTACLE_COOLDOWN } else { TENTACLE_RETRY_COOLDOWN };
            let cooldown = mob.random().next_int_between_inclusive(low, high);
            mob.memories_mut().set(TENTACLE_COOLDOWN_MEMORY, cooldown);
        }
        self.grip = Grip::Done;
        self.grabbed = None;
    }
}

impl MobCtx<'_> {
    /// Its pose, as this brain tick last set it: Java's entity data changes at once.
    pub(in crate::game::entities::mob) fn barnacle_pose(&self) -> Pose {
        barnacle::pose_of(self.pending(barnacle::pose_slot())).unwrap_or(Pose::Idle)
    }

    pub(in crate::game::entities::mob) fn barnacle_set_pose(&mut self, pose: Pose) {
        if self.barnacle_pose() != pose {
            self.synched.push(barnacle::pose_value(pose));
        }
    }

    /// `doHurtTarget`, before the bite: unless its tentacle is out, it shows the bite for eight ticks.
    pub(in crate::game::entities::mob) fn barnacle_strike(&mut self) {
        if self.fnf.barnacle.is_none() || self.barnacle_pose() == Pose::TentacleAttack {
            return;
        }
        self.barnacle_set_pose(Pose::Attack);
        if let Some(state) = self.fnf.barnacle.as_deref_mut() {
            state.attack_animation_ticks = barnacle::ATTACK_ANIMATION_TICKS;
        }
    }

    fn barnacle_tentacle_target(&self) -> Option<i32> {
        barnacle::tentacle_target_of(self.pending(barnacle::tentacle_slot()))
    }

    fn barnacle_set_tentacle_target(&mut self, target: Option<i32>) {
        if self.barnacle_tentacle_target() != target {
            self.synched.push(barnacle::tentacle_value(target));
        }
    }

    fn barnacle_hiding_spot(&self) -> Option<[i32; 3]> {
        self.memories().get(HIDING_SPOT).map(|global| global.pos)
    }

    fn barnacle_hiding_cooldown(&mut self) {
        let cooldown = self.random().next_int_between_inclusive(HIDING_SPOT_COOLDOWN.0, HIDING_SPOT_COOLDOWN.1);
        self.memories_mut().set(HIDING_SPOT_COOLDOWN_MEMORY, cooldown);
    }

    fn barnacle_spot_still_hides(&self, spot: [i32; 3]) -> bool {
        barnacle::is_hiding_spot(|block| self.me.block(block), spot)
    }

    /// `closerToCenterThan`: within the distance of the block's middle.
    fn barnacle_at(&self, [x, y, z]: [i32; 3], distance: f64) -> bool {
        let [px, py, pz] = self.me.body.position;
        let (dx, dy, dz) = (f64::from(x) + 0.5 - px, f64::from(y) + 0.5 - py, f64::from(z) + 0.5 - pz);
        dx * dx + dy * dy + dz * dz < distance * distance
    }

    /// `swimTowardsHidingSpot`.
    fn barnacle_swim_to_hiding_spot(&mut self) {
        if let Some(spot) = self.barnacle_hiding_spot() {
            let me = self.me();
            set_walk_and_look_target_memories(self, me, PositionTracker::Block(spot), HIDE_SPEED, HIDE_CLOSE_ENOUGH);
        }
    }

    fn barnacle_player(&self, id: i32) -> Option<&calcite_ai::PlayerGlimpse> {
        self.players.iter().find(|player| player.glimpse.id == id)
    }

    /// What `level.getEntity` finds: a player of this level or an entity not yet removed.
    fn barnacle_live_glimpse(&self, id: i32) -> Option<Glimpse> {
        if let Some(player) = self.barnacle_player(id) {
            return Some(player.glimpse);
        }
        self.store.get(id).filter(|entity| !entity.removed).map(|_| self.glimpse(id)).flatten()
    }

    fn barnacle_is_boat(&self, id: i32) -> bool {
        self.store.get(id).is_some_and(|entity| crate::game::entities::boat::state(entity).is_some())
    }

    fn barnacle_vehicle(&self, id: i32) -> Option<i32> {
        match self.barnacle_player(id) {
            Some(player) => player.vehicle,
            None => self.store.get(id).and_then(|entity| entity.vehicle),
        }
    }

    fn barnacle_carries(&self, vehicle: i32, passenger: i32) -> bool {
        self.store.get(vehicle).is_some_and(|entity| entity.passengers.contains(&passenger))
    }

    /// `isAlive`: a player or mob with health left, anything else not yet removed.
    fn barnacle_alive(&self, id: i32) -> bool {
        self.barnacle_live_glimpse(id).is_some_and(|glimpse| glimpse.alive)
    }

    fn barnacle_in_water(&self, id: i32) -> bool {
        match self.barnacle_player(id) {
            Some(player) => player.in_water,
            None => self.store.get(id).is_some_and(|entity| entity.in_water()),
        }
    }

    /// `isTouchingWater`: in water, or with water where it stands or just below.
    fn barnacle_touching_water(&self, id: i32) -> bool {
        if self.barnacle_in_water(id) {
            return true;
        }
        let Some(glimpse) = self.barnacle_live_glimpse(id) else {
            return false;
        };
        let [x, y, z] = glimpse.position.map(|axis| axis.floor() as i32);
        self.me.block([x, y, z]).fluid().is_water() || self.me.block([x, y - 1, z]).fluid().is_water()
    }

    /// `isInWaterOrBoat`: touching water, or riding a boat that is in it.
    fn barnacle_in_water_or_boat(&self, id: i32) -> bool {
        if self.barnacle_touching_water(id) {
            return true;
        }
        self.barnacle_vehicle(id).is_some_and(|vehicle| self.barnacle_is_boat(vehicle) && self.barnacle_in_water(vehicle))
    }

    /// `isValidTentacleTarget`: a living player of this level in survival or adventure, in the water or a boat.
    fn barnacle_valid_tentacle_target(&self, id: i32) -> bool {
        let Some(player) = self.barnacle_player(id) else {
            return false;
        };
        player.glimpse.alive && !player.creative && !player.spectator && self.barnacle_in_water_or_boat(id)
    }

    /// `resolveGrabbedEntity`: the boat its target rides, if that is in the water, else the target.
    fn barnacle_grab_point(&self, target: i32) -> i32 {
        match self.barnacle_vehicle(target) {
            Some(vehicle) if self.barnacle_is_boat(vehicle) && self.barnacle_in_water(vehicle) => vehicle,
            _ => target,
        }
    }

    /// `LivingEntity.hasLineOfSight`, uncached.
    fn barnacle_sees(&self, id: i32) -> bool {
        self.barnacle_live_glimpse(id).is_some_and(|glimpse| self.line_of_sight(&glimpse))
    }

    fn barnacle_hold_position(&self, id: i32) -> Option<[f64; 3]> {
        let glimpse = self.barnacle_live_glimpse(id)?;
        Some(barnacle::hold_position(glimpse.position, glimpse.size[1], self.barnacle_is_boat(id)))
    }

    /// `getMouthPosition`, toward what its tentacle holds now.
    fn barnacle_mouth(&self) -> [f64; 3] {
        let held = self.barnacle_tentacle_target().and_then(|held| self.barnacle_hold_position(held));
        barnacle::mouth_position(self.me.body.position, self.me.living.y_body_rot, held)
    }

    fn barnacle_distance_from_mouth(&self, id: i32) -> Option<f64> {
        let hold = self.barnacle_hold_position(id)?;
        let mouth = self.barnacle_mouth();
        Some(barnacle::length([0, 1, 2].map(|axis| mouth[axis] - hold[axis])))
    }

    /// `isGrabbedByAnotherBarnacle`: another barnacle within 16 blocks already holds it.
    fn barnacle_grabbed_by_another(&self, target: i32) -> bool {
        let area = self.me.body.area(self.me.size).inflate([GRABBED_SEARCH; 3]);
        self.store.search(&area).into_iter().any(|id| {
            id != self.id && self.store.get(id).is_some_and(|other| barnacle::is_barnacle(other) && barnacle::tentacle_target(&other.data) == Some(target))
        })
    }

    /// `getLookControl().setLookAt(target)`: at its eyes.
    fn barnacle_look_at(&mut self, target: i32) {
        let Some(glimpse) = self.barnacle_live_glimpse(target) else {
            return;
        };
        let wanted = [glimpse.position[0], glimpse.eye_y, glimpse.position[2]];
        self.controls.look.set_look_at(&self.me, wanted);
    }

    /// `pull`: what it holds is drawn to a block from its mouth, at most half a block a tick, and moves with it.
    fn barnacle_pull(&mut self, held: i32) {
        let Some(hold) = self.barnacle_hold_position(held) else {
            return;
        };
        let mouth = self.barnacle_mouth();
        let from_mouth = barnacle::normalized([0, 1, 2].map(|axis| hold[axis] - mouth[axis]));
        let anchor = [0, 1, 2].map(|axis| mouth[axis] + from_mouth[axis] * TENTACLE_HOLD_DISTANCE);
        let mut pull = [0, 1, 2].map(|axis| (anchor[axis] - hold[axis]) * PULL_SHARE);
        if barnacle::length(pull) > MAX_PULL {
            pull = barnacle::normalized(pull).map(|axis| axis * MAX_PULL);
        }
        let delta = self.me.body.delta;
        let motion = [0, 1, 2].map(|axis| pull[axis] + delta[axis]);
        self.effects.push(Effect::Tentacle(Tentacle::Pull { held, motion }));
    }

    /// `dive`: with water below it, it sinks.
    fn barnacle_dive(&mut self) {
        let [x, y, z] = self.me.body.block_position();
        if self.me.block([x, y - 1, z]).fluid().is_water() {
            self.me.body.delta[1] += -DIVE;
        }
    }
}
