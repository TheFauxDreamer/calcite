//! Friends & Foes' `CrabBrain` and the crab's own tasks.
//!
//! Its activities, first valid wins: laying an egg, dancing, waving, idling. The brain ticks, then the crab's egg and
//! dancing become memories, then the activity is chosen (`CrabEntity.customServerAiStep`).

use calcite_ai::brain::behaviors::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, CountDownCooldownTicks, FollowTemptation, LookAtTargetSink, MoveToTargetSink, RandomStroll,
    SetWalkTargetFromLookTarget, entity_tracker, set_walk_and_look_target_memories,
};
use calcite_ai::brain::keys::{LOOK_TARGET, NEAREST_VISIBLE_PLAYER, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::sensors::{AdultSensor, NearestLivingEntitySensor, PlayerSensor, TemptingSensor};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, Fixed, GateBehavior, GlobalPos, MemoryKind, MemoryStatus, OneShot, PackedMemory, PositionTracker,
    Seer, Task, Timed,
};
use calcite_ai::MobView;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::{timed, type_id};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::crab::{self, BURROW, CRAB, DANCING_MEMORY, HAS_EGG_MEMORY, Pose, WAVE_COOLDOWN_MEMORY};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;

const PANIC_SPEED: f32 = 2.0;
const PANIC: (i32, i32) = (100, 120);
const LOVE: (i32, i32) = (110, 110);
const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const TEMPTED_SPEED: f32 = 1.25;
const ADULT_FOLLOW_RANGE: (i32, i32) = (5, 16);
const FOLLOWING_ADULT_SPEED: f32 = 1.25;
const IDLE_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE: (i32, i32) = (30, 60);
const GO_HOME_TICKS: i32 = 2400;
const TRAVEL_TICKS: i32 = 600;
const LAY_EGG_TICKS: i32 = 100;
/// `AnimationMath.toLengthInTicks(2.0F)`, which is `ceil(seconds * 20) + 1`.
const WAVE_TICKS: i32 = 41;
/// `AnimationMath.toLengthInTicks(1.0F) * 60`.
const DANCE_TICKS: i32 = 21 * 60;
const HOME_SPEED: f32 = 1.0;
const BURROW_SPEED: f32 = 0.6;
const NEAR_HOME: f64 = 3.0;
const LOCATE_NEAR_HOME: f64 = 6.0;
const AT_HOME: f64 = 0.1;
const BURROW_SEARCH: i32 = 16;
const AT_BURROW: f64 = 1.5;
const LAYING_REACH: f64 = 2.0;
const IN_LOVE_AFTER_EGG: i32 = 600;
const DESTROY_PARTICLES: i32 = 2014;
const PARTICLES_EVERY: i64 = 5;
const LAY_EGG_VOLUME: f32 = 0.3;
const LAY_EGG_PITCH: (f32, f32) = (0.9, 0.2);
const CRAB_EGG: &str = "friendsandfoes:crab_egg";
const SET_ALL: u32 = 3;

const HAS_EGG: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::CrabHasEgg, MemoryStatus::ValuePresent)];
const DANCE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 5] = [
    (MemoryKind::CrabIsDancing, MemoryStatus::ValuePresent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabHasEgg, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabBurrowPos, MemoryStatus::ValueAbsent),
];
const WAVE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 7] = [
    (MemoryKind::NearestVisiblePlayer, MemoryStatus::ValuePresent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabWaveCooldown, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabHasEgg, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabIsDancing, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabBurrowPos, MemoryStatus::ValueAbsent),
];
const IDLE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 4] = [
    (MemoryKind::CrabWaveCooldown, MemoryStatus::ValuePresent),
    (MemoryKind::CrabHasEgg, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabIsDancing, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabBurrowPos, MemoryStatus::ValueAbsent),
];
const GO_HOME_ENTRY: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::LookTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::WalkTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabHasEgg, MemoryStatus::ValuePresent),
];
const LOCATE_ENTRY: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::CrabHasEgg, MemoryStatus::ValuePresent), (MemoryKind::CrabBurrowPos, MemoryStatus::ValueAbsent)];
const BURROW_ENTRY: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::CrabHasEgg, MemoryStatus::ValuePresent), (MemoryKind::CrabBurrowPos, MemoryStatus::ValuePresent)];
const WAVE_ENTRY: [(MemoryKind, MemoryStatus); 6] = [
    (MemoryKind::NearestVisiblePlayer, MemoryStatus::ValuePresent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabWaveCooldown, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabHasEgg, MemoryStatus::ValueAbsent),
    (MemoryKind::CrabBurrowPos, MemoryStatus::ValueAbsent),
];

fn core() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(AnimalPanic::new(PANIC_SPEED), PANIC),
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS), (default, default)),
        timed(CountDownCooldownTicks::new(WAVE_COOLDOWN_MEMORY), (default, default)),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn idle() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 2),
        (Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH))), 2),
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)), (default, default))),
        (1, timed(AnimalMakeLove::new(type_id(CRAB)), LOVE)),
        (2, Box::new(OneShot::new(BabyFollowAdult::new(ADULT_FOLLOW_RANGE, Fixed(FOLLOWING_ADULT_SPEED))))),
        (3, Box::new(GateBehavior::run_one(&[], strolling))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

fn lay_egg() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(GoToHome, (GO_HOME_TICKS, GO_HOME_TICKS))),
        (1, timed(LocateBurrowSpot, (default, default))),
        (2, timed(TravelToBurrowSpot, (TRAVEL_TICKS, TRAVEL_TICKS))),
        (3, timed(LayEgg, (LAY_EGG_TICKS, LAY_EGG_TICKS))),
    ];
    ActivityData::prioritized(Activity::CrabLayEgg, behaviors).requiring(&HAS_EGG)
}

fn dance() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, timed(Dance, (DANCE_TICKS, DANCE_TICKS)))];
    ActivityData::prioritized(Activity::CrabDance, behaviors).requiring(&DANCE_REQUIREMENTS)
}

fn wave() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, timed(Wave::default(), (WAVE_TICKS, WAVE_TICKS)))];
    ActivityData::prioritized(Activity::CrabWave, behaviors).requiring(&WAVE_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![Box::new(NearestLivingEntitySensor), Box::new(PlayerSensor), Box::new(AdultSensor), Box::new(TemptingSensor)];
    let activities = vec![core(), idle(), lay_egg(), dance(), wave()];
    let (brain, mind) = Brain::build::<MobCtx<'_>>(sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `CrabBrain.updateMemories` and `updateActivities`, after the brain has ticked.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    let has_egg = mob.crab_has_egg();
    let dancing = mob.crab_dancing() && !mob.crab_on_climbable();
    let memories = mob.memories_mut();
    if has_egg {
        memories.set(HAS_EGG_MEMORY, true);
    } else {
        memories.erase(MemoryKind::CrabHasEgg);
    }
    if dancing {
        memories.set(DANCING_MEMORY, true);
    } else {
        memories.erase(MemoryKind::CrabIsDancing);
    }
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::CrabLayEgg, Activity::CrabDance, Activity::CrabWave, Activity::Idle]);
}

impl MobCtx<'_> {
    fn crab_state(&self) -> &crab::CrabState {
        self.crab.as_deref().expect("only crabs think as crabs")
    }

    pub fn crab_has_egg(&self) -> bool {
        self.synched.iter().rev().find(|(slot, _)| *slot == crab::has_egg_value(false).0).map_or_else(|| crab::has_egg(self.data), |(_, value)| matches!(value, calcite_protocol::play::EntityValue::Bool(true)))
    }

    fn crab_dancing(&self) -> bool {
        crab::dancing(self.data)
    }

    pub fn crab_on_climbable(&self) -> bool {
        self.crab_state().on_climbable(self.data)
    }

    fn set_crab_has_egg(&mut self, has: bool) {
        self.synched.push(crab::has_egg_value(has));
    }

    fn set_crab_pose(&mut self, pose: Pose) {
        self.synched.push(crab::pose_value(pose));
    }

    fn set_in_love_time(&mut self, ticks: i32) {
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.in_love = ticks;
        }
    }

    fn home(&self) -> [f64; 3] {
        self.crab_state().home
    }

    fn home_distance_sqr(&self) -> f64 {
        let home = self.home();
        let position = self.me.body.position;
        (0..3).map(|axis| (position[axis] - home[axis]).powi(2)).sum()
    }

    fn walk_home(&mut self) {
        let block = self.home().map(|axis| axis.floor() as i32);
        let me = self.me();
        set_walk_and_look_target_memories(self, me, PositionTracker::Block(block), HOME_SPEED, 0);
    }

    fn burrow(&self) -> Option<[i32; 3]> {
        self.memories().get(BURROW).map(|global| global.pos)
    }

    /// `isBurrowSpotAccessible`: sand, or another burrow block, below, and room for the crab.
    fn burrow_accessible(&self, [x, y, z]: [i32; 3]) -> bool {
        let block = |pos| self.me.world.block_state(self.me.level, pos);
        crab::burrow_spot_block(block([x, y - 1, z])) && block([x, y, z]).is_air() && block([x, y + 1, z]).is_air()
    }

    fn walk_to_burrow(&mut self) {
        if let Some(burrow) = self.burrow() {
            let me = self.me();
            set_walk_and_look_target_memories(self, me, PositionTracker::Block(burrow), BURROW_SPEED, 0);
        }
    }

    fn navigating(&self) -> bool {
        !self.navigation_done()
    }

    fn passenger(&self) -> bool {
        self.vehicle.is_some()
    }

    /// F&F's `MovementUtil.stopMovement`: the crab stands still, forgets where it was going, and its move and look
    /// controls tick at once, the look turned to the world's origin.
    fn stop_movement(&mut self) {
        self.me.living.jumping = false;
        self.me.living.xxa = 0.0;
        self.me.living.yya = 0.0;
        self.me.living.speed = 0.0;
        for kind in [MemoryKind::Path, MemoryKind::AvoidTarget, MemoryKind::WalkTarget, MemoryKind::LookTarget] {
            self.memories_mut().erase(kind);
        }
        let position = self.me.body.position;
        let navigating = self.navigating();
        let (body, controls) = self.parts();
        controls.movement.set_wanted_position(position, 0.0);
        controls.movement.tick(body, &mut controls.jump, navigating);
        controls.look.set_look_at(body, [0.0; 3]);
        self.tick_crab_look();
        self.navigation.path.set_speed_modifier(0.0);
        self.stop_navigation();
    }

    /// `CrabLookControl.tick`: it rests while the crab climbs.
    fn tick_crab_look(&mut self) {
        if self.crab_on_climbable() {
            return;
        }
        let navigating = self.navigating();
        let (body, controls) = self.parts();
        controls.look.tick(body, navigating);
    }
}

struct GoToHome;

impl<'a> Task<MobCtx<'a>> for GoToHome {
    fn entry_condition(&self) -> &Conditions {
        &GO_HOME_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.home_distance_sqr() >= NEAR_HOME && !mob.leashed() && !mob.passenger()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.walk_home();
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.home_distance_sqr() >= AT_HOME && !mob.leashed() && !mob.passenger()
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.navigating() {
            mob.walk_home();
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::LookTarget);
        mob.memories_mut().erase(MemoryKind::WalkTarget);
    }
}

struct LocateBurrowSpot;

/// The order `findBurrowSpots` tries: each of y, then 1, -1, 2, -2..., outwards ring by ring, as it alternates sides.
fn alternating(limit: i32) -> impl Iterator<Item = i32> {
    std::iter::successors(Some(0), |&step| Some(if step > 0 { -step } else { 1 - step })).take_while(move |&step| step <= limit)
}

impl<'a> Task<MobCtx<'a>> for LocateBurrowSpot {
    fn entry_condition(&self) -> &Conditions {
        &LOCATE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.home_distance_sqr() < LOCATE_NEAR_HOME
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let origin = mob.me.body.block_position();
        let mut spots = Vec::new();
        for y in alternating(BURROW_SEARCH) {
            for radius in 0..BURROW_SEARCH {
                for x in alternating(radius) {
                    let first = if x < radius && x > -radius { radius } else { 0 };
                    let mut z = first;
                    while z <= radius {
                        let spot = [origin[0] + x, origin[1] + y - 1, origin[2] + z];
                        let distance: i64 = (0..3).map(|axis| i64::from(spot[axis] - origin[axis]).pow(2)).sum();
                        if distance < i64::from(BURROW_SEARCH * BURROW_SEARCH) && mob.burrow_accessible(spot) {
                            spots.push(spot);
                        }
                        z = if z > 0 { -z } else { 1 - z };
                    }
                }
            }
        }
        if spots.is_empty() {
            mob.set_crab_has_egg(false);
            mob.set_in_love_time(IN_LOVE_AFTER_EGG);
            return;
        }
        let spot = spots[mob.random().next_int_bounded(spots.len() as i32) as usize];
        let dimension = mob.me.world.levels[mob.me.level].name.clone();
        mob.memories_mut().set(BURROW, GlobalPos { dimension, pos: spot });
    }
}

struct TravelToBurrowSpot;

impl<'a> Task<MobCtx<'a>> for TravelToBurrowSpot {
    fn entry_condition(&self) -> &Conditions {
        &BURROW_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.burrow().is_some()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.walk_to_burrow();
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.burrow().is_some_and(|burrow| mob.burrow_accessible(burrow))
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.navigating() {
            mob.walk_to_burrow();
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        let Some(burrow) = mob.burrow() else {
            return;
        };
        if !closer_to_center(burrow, mob.me.body.position, AT_BURROW) || !mob.burrow_accessible(burrow) {
            mob.set_crab_has_egg(false);
            mob.set_in_love_time(IN_LOVE_AFTER_EGG);
            mob.memories_mut().erase(MemoryKind::CrabBurrowPos);
        }
    }
}

fn closer_to_center(block: [i32; 3], position: [f64; 3], distance: f64) -> bool {
    let squared: f64 = (0..3).map(|axis| (f64::from(block[axis]) + 0.5 - position[axis]).powi(2)).sum();
    squared < distance * distance
}

struct LayEgg;

impl<'a> Task<MobCtx<'a>> for LayEgg {
    fn entry_condition(&self) -> &Conditions {
        &BURROW_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.burrow().is_some_and(|burrow| mob.burrow_accessible(burrow) && closer_to_center(burrow, mob.me.body.position, LAYING_REACH)) && !mob.navigating()
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, time: i64) {
        let Some(burrow) = mob.burrow() else {
            return;
        };
        if time % PARTICLES_EVERY == 0 {
            let below = mob.me.world.block_state(mob.me.level, [burrow[0], burrow[1] - 1, burrow[2]]);
            mob.effects.push(Effect::LevelEvent(DESTROY_PARTICLES, burrow, i32::from(below.id())));
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if let Some(burrow) = mob.burrow() {
            let pitch = LAY_EGG_PITCH.0 + mob.level_random.next_float() * LAY_EGG_PITCH.1;
            let center = burrow.map(|axis| f64::from(axis) + 0.5);
            let sound = Footstep { sound: crate::game::sounds::sound_id(crab::LAY_EGG_SOUND).into(), volume: LAY_EGG_VOLUME, pitch, position: center };
            mob.effects.push(Effect::Sound(sound, crate::game::sounds::BLOCKS));
            let eggs = mob.random().next_int_bounded(4) + 1;
            if let Some(egg) = calcite_data::Block::from_name(CRAB_EGG).and_then(|block| block.default_state().with_named("eggs", &eggs.to_string())) {
                mob.effects.push(Effect::SetBlock(burrow, egg, SET_ALL));
            }
        }
        mob.set_crab_has_egg(false);
        mob.set_in_love_time(IN_LOVE_AFTER_EGG);
        mob.memories_mut().erase(MemoryKind::CrabBurrowPos);
    }
}

#[derive(Default)]
struct Wave {
    target: Option<i32>,
    ticks: i32,
}

impl<'a> Task<MobCtx<'a>> for Wave {
    fn entry_condition(&self) -> &Conditions {
        &WAVE_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if mob.navigating() {
            return false;
        }
        self.target = mob.memories().get_copy(NEAREST_VISIBLE_PLAYER).map(|player| player.0);
        self.target.is_some()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.stop_movement();
        let Some(target) = self.target else {
            return;
        };
        mob.memories_mut().set(LOOK_TARGET, entity_tracker(target, true));
        if let Some(seen) = mob.glimpse(target) {
            let (body, controls) = mob.parts();
            controls.look.set_look_at(body, [seen.position[0], seen.eye_y, seen.position[2]]);
        }
        mob.tick_crab_look();
        self.ticks = 0;
        mob.set_crab_pose(Pose::Wave);
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.ticks <= WAVE_TICKS
    }

    fn tick(&mut self, _mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks += 1;
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.set_crab_pose(Pose::Idle);
        let cooldown = crab::wave_cooldown(mob.random());
        mob.memories_mut().set(WAVE_COOLDOWN_MEMORY, cooldown);
    }
}

struct Dance;

impl<'a> Task<MobCtx<'a>> for Dance {
    fn entry_condition(&self) -> &Conditions {
        &DANCE_REQUIREMENTS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.crab_on_climbable() && mob.crab_dancing()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.stop_movement();
        mob.set_crab_pose(Pose::Dance);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        !mob.crab_on_climbable() && mob.crab_dancing()
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.set_crab_pose(Pose::Idle);
    }
}
