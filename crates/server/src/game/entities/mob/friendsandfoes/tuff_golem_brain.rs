//! Friends & Foes' `TuffGolemBrain` and the tuff golem's own tasks.
//!
//! Its activities, first valid wins: going home to sleep once its sleep cooldown runs out, else idling. While it is
//! new, mid-change, glued or asleep it neither turns to look nor walks.

use calcite_ai::brain::behaviors::{
    CountDownCooldownTicks, Gated, Lookable, LookAtTargetSink, MoveToTargetSink, RandomStroll, SetEntityLookTargetSometimes, SetWalkTargetFromLookTarget,
    set_walk_and_look_target_memories,
};
use calcite_ai::brain::sensors::{NearestLivingEntitySensor, PlayerSensor};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, Fixed, GateBehavior, MemoryKind, MemoryStatus, OneShot, PackedMemory, PositionTracker, Seer, Task,
    Timed,
};
use calcite_ai::MobView;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::{timed, type_id};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::tuff_golem::{self, Home, Pose, SLEEP_COOLDOWN, SLEEP_COOLDOWN_MEMORY, TUFF_GOLEM};

const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const LOOK_DISTANCE: f32 = 6.0;
const LOOK_INTERVAL: (i32, i32) = (30, 60);
const IDLE: (i32, i32) = (60, 80);
const STROLL_SPEED: f32 = 0.6;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 2;
/// `TuffGolemGoToHomePositionTask.GO_TO_SLEEP_POSITION_DURATION`.
const GO_HOME_TICKS: i32 = 2400;
const HOME_SPEED: f32 = 0.6;
/// `TuffGolemSleepTask`: five to ten minutes.
const SLEEP_TICKS: (i32, i32) = (6000, 12000);
/// `isCloseToHomePos(2.0F)`, from where it slides the rest of the way home, and `(1.5F)`, from where it is set there.
const SLIDE_HOME: f64 = 2.0;
const SET_HOME: f64 = 1.5;
const PLAYER: &str = "minecraft:player";
const IRON_GOLEM: &str = "minecraft:iron_golem";

const HOME_REQUIREMENTS: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::LookTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::WalkTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TuffGolemSleepCooldown, MemoryStatus::ValueAbsent),
];
const IDLE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::TuffGolemSleepCooldown, MemoryStatus::ValuePresent)];
const SLEEP_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::TuffGolemSleepCooldown, MemoryStatus::ValueAbsent)];
const STROLL_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::WalkTarget, MemoryStatus::ValueAbsent)];

/// `TuffGolemBrain.MEMORY_MODULES`, registered whether or not a task or sensor names them, as Java's brain does.
const REMEMBERED: [MemoryKind; 6] = [
    MemoryKind::VisibleMobs,
    MemoryKind::Path,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::TuffGolemSleepCooldown,
];

fn mobile(mob: &MobCtx<'_>) -> bool {
    mob.fnf.tuff_golem.as_deref().is_some_and(|state| !state.in_pose_transition() && state.inactive_ticks == 0)
        && !tuff_golem::glued(mob.data)
        && !mob.golem_pose().sleeping()
}

/// `TuffGolemLookAroundTask` and `TuffGolemWanderAroundTask`: vanilla's sinks, which start only while it may move.
struct WhileMobile<T>(T);

impl<'a, T: Task<MobCtx<'a>>> Task<MobCtx<'a>> for WhileMobile<T> {
    fn entry_condition(&self) -> &Conditions {
        self.0.entry_condition()
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mobile(mob) && self.0.check_extra_start_conditions(mob)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, time: i64) {
        self.0.start(mob, time);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, time: i64) -> bool {
        self.0.can_still_use(mob, time)
    }

    fn times_out(&self) -> bool {
        self.0.times_out()
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, time: i64) {
        self.0.tick(mob, time);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, time: i64) {
        self.0.stop(mob, time);
    }

    fn resume(&mut self, mob: &mut MobCtx<'a>) {
        self.0.resume(mob);
    }

    fn stop_timed_out(&mut self, mob: &mut MobCtx<'a>, time: i64, timed_out: bool) {
        self.0.stop_timed_out(mob, time, timed_out);
    }
}

fn core() -> ActivityData<MobBehavior> {
    let default = Timed::<()>::DEFAULT_DURATION;
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(WhileMobile(LookAtTargetSink), LOOK),
        timed(WhileMobile(MoveToTargetSink::default()), WALK),
        timed(CountDownCooldownTicks::new(SLEEP_COOLDOWN_MEMORY), (default, default)),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn home() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, timed(GoToHome, (GO_HOME_TICKS, GO_HOME_TICKS))), (1, timed(Sleep, SLEEP_TICKS))];
    ActivityData::prioritized(Activity::TuffGolemHome, behaviors).requiring(&HOME_REQUIREMENTS)
}

fn idle() -> ActivityData<MobBehavior> {
    let looking: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(SetEntityLookTargetSometimes::new(Lookable::Kind(type_id(PLAYER)), LOOK_DISTANCE, LOOK_INTERVAL))), 3),
        (Box::new(OneShot::new(SetEntityLookTargetSometimes::new(Lookable::Kind(type_id(TUFF_GOLEM)), LOOK_DISTANCE, LOOK_INTERVAL))), 2),
        (Box::new(OneShot::new(SetEntityLookTargetSometimes::new(Lookable::Kind(type_id(IRON_GOLEM)), LOOK_DISTANCE, LOOK_INTERVAL))), 1),
    ];
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 2),
        (Box::new(OneShot::new(Gated::new(mobile, RandomStroll::stroll(STROLL_SPEED)))), 1),
        (Box::new(OneShot::new(Gated::new(mobile, SetWalkTargetFromLookTarget::new(Fixed(STROLL_SPEED), LOOK_WALK_CLOSE_ENOUGH)))), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> =
        vec![(0, Box::new(GateBehavior::run_one(&[], looking))), (1, Box::new(GateBehavior::run_one(&STROLL_ENTRY, strolling)))];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![Box::new(NearestLivingEntitySensor), Box::new(PlayerSensor)];
    let activities = vec![core(), home(), idle()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `TuffGolemBrain.updateActivities`, after the brain has ticked.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::TuffGolemHome, Activity::Idle]);
}

impl MobCtx<'_> {
    fn golem_home(&self) -> Home {
        self.fnf.tuff_golem.as_deref().map(|state| state.home).unwrap_or_default()
    }

    /// Its pose, as this brain tick last set it: Java's entity data changes at once.
    fn golem_pose(&self) -> Pose {
        let slot = tuff_golem::pose_slot();
        self.synched.iter().rev().find(|(index, _)| *index == slot).and_then(|(_, value)| tuff_golem::pose_of(value)).unwrap_or_else(|| tuff_golem::pose(self.data))
    }

    fn golem_at_home_pos(&self) -> bool {
        tuff_golem::at_home_pos(self.me.body.position, &self.golem_home())
    }

    fn golem_close_to_home(&self, distance: f64) -> bool {
        tuff_golem::distance_sqr(self.me.body.position, self.golem_home().position()) < distance
    }

    /// `isAtHomeYaw`: every turn it has, now and last tick, is home's (a living entity's visual turn is its body's).
    fn golem_at_home_yaw(&self) -> bool {
        let yaw = self.golem_home().yaw;
        let living = &self.me.living;
        living.y_rot_o == yaw
            && self.me.body.rotation[0] == yaw
            && living.y_body_rot_o == yaw
            && living.y_body_rot == yaw
            && living.y_head_rot_o == yaw
            && self.me.body.head == yaw
    }

    fn golem_at_home(&self) -> bool {
        self.golem_at_home_pos() && self.golem_at_home_yaw()
    }

    fn golem_free(&self) -> bool {
        !tuff_golem::glued(self.data) && self.leash.is_none() && self.vehicle.is_none() && !self.memories().has(MemoryKind::TuffGolemSleepCooldown)
    }

    /// `setSpawnYaw`.
    fn golem_face(&mut self, yaw: f32) {
        self.me.body.rotation[0] = yaw;
        self.me.body.head = yaw;
        let living = &mut *self.me.living;
        living.y_rot_o = yaw;
        living.y_body_rot = yaw;
        living.y_body_rot_o = yaw;
        living.y_head_rot_o = yaw;
    }

    fn golem_set_pose(&mut self, pose: Pose) {
        let old = self.golem_pose();
        if old == pose {
            return;
        }
        let (values, ticks) = tuff_golem::pose_change(old, pose);
        self.synched.extend(values);
        if let Some(state) = self.fnf.tuff_golem.as_deref_mut() {
            state.pose_animation_ticks = ticks;
        }
    }

    fn golem_sound(&mut self, sound: &str) {
        let pitch = 1.05 + self.random().next_float() * 0.05;
        if self.data.boolean(crate::game::entities::data::SILENT) {
            return;
        }
        let step = crate::game::play::body::Footstep { sound: super::super::voice::sound_id(sound).into(), volume: 1.0, pitch, position: self.me.body.position };
        self.effects.push(crate::game::entities::tick::Effect::Sound(step, crate::game::sounds::NEUTRAL));
    }

    /// `walkTowardsHomePos`: to the block home is in, as Java's `(int)` casts round it, toward zero.
    fn golem_walk_home(&mut self) {
        let home = self.golem_home();
        let block = [home.x as i32, home.y as i32, home.z as i32];
        let me = self.me();
        set_walk_and_look_target_memories(self, me, PositionTracker::Block(block), HOME_SPEED, 0);
    }
}

/// `TuffGolemGoToHomePositionTask`: once awake long enough it walks home, slides the last two blocks, and faces home's
/// way.
struct GoToHome;

impl<'a> Task<MobCtx<'a>> for GoToHome {
    fn entry_condition(&self) -> &Conditions {
        &HOME_REQUIREMENTS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.golem_pose().sleeping() && !mob.golem_at_home_pos() && mob.golem_free()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.golem_walk_home();
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        !mob.golem_at_home() && mob.golem_free()
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.fnf_navigating() {
            mob.golem_walk_home();
        }
        let home = mob.golem_home();
        let [x, y, z] = mob.me.body.position;
        if mob.golem_close_to_home(SLIDE_HOME) && ((y as i32) - (home.y as i32)).abs() <= 1 {
            mob.me.body.delta = [home.x - x, home.y - y, home.z - z];
            mob.golem_face(home.yaw);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if mob.golem_close_to_home(SET_HOME) {
            mob.me.body.set_position(mob.golem_home().position());
        }
        mob.fnf_stop_movement(false);
    }
}

/// `TuffGolemSleepTask`: at home and facing its way, it sleeps (with what it holds) until it is woken or its time is
/// up, then wakes and waits five to seven minutes before it goes home again.
struct Sleep;

impl<'a> Task<MobCtx<'a>> for Sleep {
    fn entry_condition(&self) -> &Conditions {
        &SLEEP_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.golem_at_home() && !mob.memories().has(MemoryKind::TuffGolemSleepCooldown)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let home = mob.golem_home();
        mob.me.body.set_position(home.position());
        mob.golem_face(home.yaw);
        match mob.golem_pose() {
            Pose::STANDING => {
                mob.golem_sound(tuff_golem::SLEEP_SOUND);
                mob.golem_set_pose(Pose::SLEEPING);
            }
            Pose::STANDING_WITH_ITEM => {
                mob.golem_sound(tuff_golem::SLEEP_SOUND);
                mob.golem_set_pose(Pose::SLEEPING_WITH_ITEM);
            }
            _ => {}
        }
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.golem_pose().sleeping() && !mob.memories().has(MemoryKind::TuffGolemSleepCooldown)
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let cooldown = mob.random().next_int_between_inclusive(SLEEP_COOLDOWN.0, SLEEP_COOLDOWN.1);
        mob.memories_mut().set(SLEEP_COOLDOWN_MEMORY, cooldown);
        mob.fnf_stop_movement(false);
        match mob.golem_pose() {
            Pose::SLEEPING => {
                mob.golem_set_pose(Pose::STANDING);
                mob.golem_sound(tuff_golem::WAKE_SOUND);
            }
            Pose::SLEEPING_WITH_ITEM => {
                mob.golem_set_pose(Pose::STANDING_WITH_ITEM);
                mob.golem_sound(tuff_golem::WAKE_SOUND);
            }
            _ => {}
        }
    }
}
