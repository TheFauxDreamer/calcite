//! Friends & Foes' `PenguinBrain` and the penguin's own tasks and sensor.
//!
//! Its activities, first valid wins: keeping away from pufferfish and drowned, laying an egg, idling (`FIGHT` is asked
//! for but never given behaviours, so it is never valid). The brain ticks, then the penguin's egg becomes a memory, then
//! the activity is chosen (`PenguinEntity.customServerAiStep`).

use calcite_ai::brain::behaviors::{
    AnimalMakeLove, AnimalPanic, BabyFollowAdult, CountDownCooldownTicks, FollowTemptation, LookAtTargetSink, Lookable, MoveToTargetSink, RandomStroll,
    SetEntityLookTargetSometimes, SetWalkTargetAwayFrom, SetWalkTargetFromLookTarget, entity_tracker, set_walk_and_look_target_memories,
};
use calcite_ai::brain::keys::{AVOID_TARGET, LOOK_TARGET, NEAREST_VISIBLE_PLAYER, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::sensors::{AdultSensor, NearestLivingEntitySensor, PlayerSensor, TemptingSensor};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, EntityRef, Fixed, GateBehavior, GlobalPos, MemoryKind, MemoryStatus, OneShot, PackedMemory,
    PositionTracker, Seer, Sensor, Task, visible_closest,
};
use calcite_ai::{Controlled, MobView};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::{timed, type_id};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::eggs::{closer_to_center, spots_around};
use super::penguin::{self, EGG_POS, HAS_EGG_MEMORY, PENGUIN, Pose, WING_FLAP_COOLDOWN_MEMORY};
use calcite_pathfinding::{BlockPathTypes, PathComputationType};
use calcite_protocol::play::EntityValue;

use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::EffectInstance;
use crate::game::play::body::Footstep;

const PANIC_SPEED: f32 = 1.4;
const PANIC: (i32, i32) = (100, 120);
const LOVE: (i32, i32) = (110, 110);
const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const DEFAULT: (i32, i32) = (60, 60);
const AVOID_SPEED: f32 = 1.4;
const AVOID_DISTANCE: i32 = 16;
const PLAYER_LOOK_DISTANCE: f32 = 6.0;
const PLAYER_LOOK_INTERVAL: (i32, i32) = (30, 60);
const TEMPTED_SPEED: f32 = 1.25;
const ADULT_FOLLOW_RANGE: (i32, i32) = (5, 16);
const FOLLOWING_ADULT_SPEED: f32 = 1.25;
const IDLE_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE: (i32, i32) = (30, 60);
const TRAVEL_TICKS: i32 = 600;
/// `PenguinWingFlapTask`: `ceil(25.0) + 1` ticks of flapping and ten to spare.
const WING_FLAP_TICKS: i32 = 26 + 10;
const WING_FLAP_WAIT: i32 = 5;
const FEATHER_EVERY: i32 = 10;
const FEATHER_CHANCE: f32 = 0.99;
const FEATHER_HEIGHT: f64 = 1.0;
const EGG_SPEED: f32 = 0.6;
const EGG_SEARCH: i32 = 16;
const AT_EGG_SPOT: f64 = 1.5;
const LAYING_REACH: f64 = 2.0;
const IN_LOVE_AFTER_EGG: i32 = 600;
const DESTROY_PARTICLES: i32 = 2014;
const LAY_EGG_VOLUME: f32 = 0.3;
const LAY_EGG_PITCH: (f32, f32) = (0.9, 0.2);
const PENGUIN_EGG: &str = "friendsandfoes:penguin_egg";
const SET_ALL: u32 = 3;
/// `PenguinSwimToAirTask`.
const LOW_AIR: i32 = 140;
const AIR_SEARCH_UP: i32 = 8;
const SWIM_TO_AIR_SPEED: f64 = 1.0;
/// `PenguinSwimWithPlayerTask`.
const SWIM_WITH_RANGE_SQR: f64 = 256.0;
const SWIM_WITH_CLOSE_SQR: f64 = 6.25;
const SWIM_WITH_SPEED: f64 = 1.0;
const GLIDE_TICKS: i32 = 100;
const GLIDE_AGAIN_ONE_IN: i32 = 6;
const HEAD_TURN_EXTRA: f32 = 20.0;
pub const PENGUINS_GLIDE: &str = "friendsandfoes:penguins_glide";
/// `PenguinSpecificSensor.AVOID_MEMORY_DURATION`: 5 to 10 seconds.
const AVOID_MEMORY: (i32, i32) = (100, 200);
const PUFFERFISH: &str = "minecraft:pufferfish";
const PLAYER: &str = "minecraft:player";
const BUBBLE_COLUMN: &str = "minecraft:bubble_column";
const DROWNED: &str = "minecraft:drowned";

const HAS_EGG: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::PenguinHasEgg, MemoryStatus::ValuePresent)];
const AVOID_REQUIREMENTS: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::AvoidTarget, MemoryStatus::ValuePresent)];
const AVOID_ERASED: [MemoryKind; 1] = [MemoryKind::AvoidTarget];
const IDLE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::PenguinHasEgg, MemoryStatus::ValueAbsent), (MemoryKind::PenguinEggPos, MemoryStatus::ValueAbsent)];
const LOCATE_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::PenguinHasEgg, MemoryStatus::ValuePresent), (MemoryKind::PenguinEggPos, MemoryStatus::ValueAbsent)];
const EGG_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::PenguinHasEgg, MemoryStatus::ValuePresent), (MemoryKind::PenguinEggPos, MemoryStatus::ValuePresent)];
const NO_ENTRY: [(MemoryKind, MemoryStatus); 0] = [];
const WING_FLAP_ENTRY: [(MemoryKind, MemoryStatus); 6] = [
    (MemoryKind::NearestVisiblePlayer, MemoryStatus::ValuePresent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::PenguinWingFlapCooldown, MemoryStatus::ValueAbsent),
    (MemoryKind::PenguinHasEgg, MemoryStatus::ValueAbsent),
    (MemoryKind::PenguinEggPos, MemoryStatus::ValueAbsent),
];
const SWIM_WITH_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::NearestVisiblePlayer, MemoryStatus::ValuePresent)];

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(AnimalPanic::new(PANIC_SPEED), PANIC),
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(SwimToAir, DEFAULT),
        timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS), DEFAULT),
        timed(CountDownCooldownTicks::new(WING_FLAP_COOLDOWN_MEMORY), DEFAULT),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn avoid() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![Box::new(OneShot::new(SetWalkTargetAwayFrom::entity(AVOID_TARGET, AVOID_SPEED, AVOID_DISTANCE, true)))];
    ActivityData::ranked(Activity::Avoid, 10, behaviors).requiring(&AVOID_REQUIREMENTS).erasing(&AVOID_ERASED)
}

fn lay_egg() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(LocateEggSpot, DEFAULT)),
        (1, timed(TravelToEggSpot, (TRAVEL_TICKS, TRAVEL_TICKS))),
        (2, timed(LayEgg, DEFAULT)),
    ];
    ActivityData::prioritized(Activity::PenguinLayEgg, behaviors).requiring(&HAS_EGG)
}

fn idle() -> ActivityData<MobBehavior> {
    let player = Lookable::Kind(type_id(PLAYER));
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (timed(WingFlap::default(), (WING_FLAP_TICKS, WING_FLAP_TICKS)), 3),
        (timed(SwimWithPlayer::default(), DEFAULT), 5),
        (Box::new(OneShot::new(RandomStroll::stroll(IDLE_SPEED))), 1),
        (Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(IDLE_SPEED), LOOK_WALK_CLOSE_ENOUGH))), 1),
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, Box::new(OneShot::new(SetEntityLookTargetSometimes::new(player, PLAYER_LOOK_DISTANCE, PLAYER_LOOK_INTERVAL)))),
        (1, timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)), DEFAULT)),
        (2, timed(AnimalMakeLove::new(type_id(PENGUIN)), LOVE)),
        (3, Box::new(OneShot::new(BabyFollowAdult::new(ADULT_FOLLOW_RANGE, Fixed(FOLLOWING_ADULT_SPEED))))),
        (4, Box::new(GateBehavior::run_one(&[], strolling))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![
        Box::new(NearestLivingEntitySensor),
        Box::new(PlayerSensor),
        Box::new(AdultSensor),
        Box::new(PenguinSpecificSensor),
        Box::new(TemptingSensor),
    ];
    let activities = vec![core(), idle(), lay_egg(), avoid()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `PenguinBrain.MEMORY_MODULES`, registered whether or not a task or sensor names them, as Java's brain does.
const REMEMBERED: [MemoryKind; 15] = [
    MemoryKind::TemptingPlayer,
    MemoryKind::TemptationCooldownTicks,
    MemoryKind::VisibleMobs,
    MemoryKind::Path,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::BreedTarget,
    MemoryKind::IsPanicking,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::NearestVisiblePlayer,
    MemoryKind::NearestVisibleWantedItem,
    MemoryKind::AvoidTarget,
    MemoryKind::PenguinHasEgg,
    MemoryKind::PenguinEggPos,
    MemoryKind::PenguinWingFlapCooldown,
];

/// `PenguinBrain.updateMemories` and `updateActivities`, after the brain has ticked. Its move control rests while it
/// flaps its wings (`PenguinSmoothSwimmingMoveControl`), which the brain has just decided.
pub fn after_brain(mob: &mut MobCtx<'_>) {
    if mob.penguin_has_egg() {
        mob.memories_mut().set(HAS_EGG_MEMORY, true);
    } else {
        mob.memories_mut().erase(MemoryKind::PenguinHasEgg);
    }
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::Avoid, Activity::Fight, Activity::PenguinLayEgg, Activity::Idle]);
    let flapping = mob.penguin_pose() == Pose::WingFlap as i32;
    mob.parts().1.move_paused = flapping;
}

/// `PenguinSpecificSensor`: the nearest pufferfish or drowned it sees is to be avoided for 5 to 10 seconds.
struct PenguinSpecificSensor;

impl<'a> Sensor<MobCtx<'a>> for PenguinSpecificSensor {
    fn requires(&self) -> Vec<MemoryKind> {
        vec![MemoryKind::AvoidTarget]
    }

    fn sense(&mut self, mob: &mut MobCtx<'a>) {
        let pufferfish = type_id(PUFFERFISH);
        let drowned = type_id(DROWNED);
        let Some(hostile) = visible_closest(mob, |_, living| living.kind == pufferfish || living.kind == drowned) else {
            return;
        };
        let (low, high) = AVOID_MEMORY;
        let time_to_live = mob.random().next_int_between_inclusive(low, high);
        mob.memories_mut().set_with_expiry(AVOID_TARGET, EntityRef(hostile.id()), i64::from(time_to_live));
    }
}

impl MobCtx<'_> {
    pub fn penguin_has_egg(&self) -> bool {
        matches!(self.pending(penguin::has_egg_value(false).0), EntityValue::Bool(true))
    }

    fn penguin_pose(&self) -> i32 {
        match self.pending(penguin::pose_slot()) {
            EntityValue::Id(_, pose) => *pose,
            _ => Pose::Idle as i32,
        }
    }

    fn set_penguin_has_egg(&mut self, has: bool) {
        self.synched.push(penguin::has_egg_value(has));
    }

    fn set_penguin_pose(&mut self, pose: Pose) {
        self.synched.push(penguin::pose_value(pose));
    }

    fn egg_spot(&self) -> Option<[i32; 3]> {
        self.memories().get(EGG_POS).map(|global| global.pos)
    }

    /// `isEggSpotAccessible`: something to stand on below, as the penguin would stand there, and room for it.
    fn egg_spot_accessible(&self, [x, y, z]: [i32; 3]) -> bool {
        let level = &self.me.world.levels[self.me.level];
        let below = level.block([x, y - 1, z]);
        let context = self.collision_context();
        calcite_physics::entity_can_stand_on(below, level, [x, y, z], &context) && level.block([x, y, z]).is_air() && level.block([x, y + 1, z]).is_air()
    }

    fn walk_to_egg_spot(&mut self) {
        if let Some(spot) = self.egg_spot() {
            let me = self.me();
            set_walk_and_look_target_memories(self, me, PositionTracker::Block(spot), EGG_SPEED, 0);
        }
    }

    fn give_up_egg(&mut self) {
        self.set_penguin_has_egg(false);
        self.set_fnf_in_love_time(IN_LOVE_AFTER_EGG);
    }

    /// `startWingFlapAnimation`: an action others can sense, the flap's sound, and the pose.
    fn start_wing_flap(&mut self) {
        if self.penguin_pose() == Pose::WingFlap as i32 {
            return;
        }
        self.own_event("minecraft:entity_action");
        let sound = Footstep { sound: crate::game::sounds::sound_id(penguin::WING_FLAP_SOUND).into(), volume: 1.0, pitch: penguin::wing_flap_pitch(), position: self.me.body.position };
        if !self.data.boolean(SILENT) {
            self.effects.push(Effect::Sound(sound, crate::game::sounds::NEUTRAL));
        }
        self.set_penguin_pose(Pose::WingFlap);
    }
}

/// `PenguinSwimToAirTask`: short of breath, it heads for the nearest open block above, or straight up.
struct SwimToAir;

impl SwimToAir {
    fn swim_towards_air(mob: &mut MobCtx<'_>) {
        let [x, y, z] = mob.me.body.block_position();
        let level = &mob.me.world.levels[mob.me.level];
        let mut target = None;
        'search: for dz in -1..=1 {
            for dy in 0..=AIR_SEARCH_UP {
                for dx in -1..=1 {
                    let pos = [x + dx, y + dy, z + dz];
                    let state = level.block(pos);
                    let open = state.fluid().is_empty() || state.block().name() == BUBBLE_COLUMN;
                    if open && BlockPathTypes::current().is_pathfindable(state, PathComputationType::Land) {
                        target = Some(pos);
                        break 'search;
                    }
                }
            }
        }
        let [tx, ty, tz] = target.unwrap_or_else(|| {
            let [px, py, pz] = mob.me.body.position;
            [px.floor() as i32, (py + f64::from(AIR_SEARCH_UP)).floor() as i32, pz.floor() as i32]
        });
        mob.move_to([f64::from(tx), f64::from(ty + 1), f64::from(tz)], SWIM_TO_AIR_SPEED);
    }
}

impl<'a> Task<MobCtx<'a>> for SwimToAir {
    fn entry_condition(&self) -> &Conditions {
        &NO_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.data.air() < LOW_AIR
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        SwimToAir::swim_towards_air(mob);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.data.air() < LOW_AIR
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        SwimToAir::swim_towards_air(mob);
    }
}

/// `PenguinWingFlapTask`: it stops, faces the nearest player it sees, and flaps; now and then a feather falls.
#[derive(Default)]
struct WingFlap {
    target: Option<i32>,
    ticks: i32,
    dropped_feather: bool,
}

impl<'a> Task<MobCtx<'a>> for WingFlap {
    fn entry_condition(&self) -> &Conditions {
        &WING_FLAP_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if mob.fnf_navigating() || mob.wetness.under_water() || mob.baby {
            return false;
        }
        self.target = mob.memories().get_copy(NEAREST_VISIBLE_PLAYER).map(|player| player.0);
        true
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.fnf_stop_movement(false);
        if let Some(target) = self.target {
            mob.memories_mut().set(LOOK_TARGET, entity_tracker(target, true));
            if let Some(seen) = mob.glimpse(target) {
                let (body, controls) = mob.parts();
                controls.look.set_look_at(body, [seen.position[0], seen.eye_y, seen.position[2]]);
            }
        }
        mob.tick_fnf_look(false);
        self.dropped_feather = false;
        self.ticks = 0;
        mob.start_wing_flap();
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        self.ticks <= WING_FLAP_TICKS
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks += 1;
        if self.ticks <= WING_FLAP_WAIT || self.ticks % FEATHER_EVERY != 0 {
            return;
        }
        if mob.random().next_float() > FEATHER_CHANCE && !self.dropped_feather && mob.mob_drops {
            self.dropped_feather = true;
            let [x, y, z] = mob.me.body.position;
            if let Some(feather) = calcite_data::entry_id("minecraft:item", penguin::FEATHER) {
                let stack = calcite_items::ItemStack::new(feather as u32, 1, Default::default());
                mob.effects.push(Effect::DropWhenMobDrops(stack, [x, y + FEATHER_HEIGHT, z]));
            }
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.set_penguin_pose(Pose::Idle);
        let cooldown = penguin::wing_flap_cooldown(mob.random());
        mob.memories_mut().set(WING_FLAP_COOLDOWN_MEMORY, cooldown);
    }
}

/// `PenguinSwimWithPlayerTask`: in water beside a player in a boat, it keeps them company and lends them speed.
#[derive(Default)]
struct SwimWithPlayer {
    player: Option<i32>,
}

impl SwimWithPlayer {
    /// The player is alive and rides a boat or raft.
    fn boating(mob: &MobCtx<'_>, player: i32) -> bool {
        let in_boat = |vehicle: Option<i32>| vehicle.and_then(|vehicle| mob.store.get(vehicle)).is_some_and(|vehicle| crate::game::entities::boat::is_boat(vehicle.kind));
        mob.players.iter().any(|seen| seen.glimpse.id == player && seen.glimpse.alive && in_boat(seen.vehicle))
    }

    fn give_glide(mob: &mut MobCtx<'_>, player: i32) {
        let Some(glide) = calcite_data::entry_id("minecraft:mob_effect", PENGUINS_GLIDE) else {
            return;
        };
        let instance = EffectInstance::new(glide as usize, GLIDE_TICKS, 0, false, true);
        mob.effects.push(Effect::Afflict(player, Box::new(instance)));
    }
}

impl<'a> Task<MobCtx<'a>> for SwimWithPlayer {
    fn entry_condition(&self) -> &Conditions {
        &SWIM_WITH_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let player = mob.memories().get_copy(NEAREST_VISIBLE_PLAYER).map(|player| player.0);
        match player {
            Some(player) if mob.me.in_water && !mob.baby && SwimWithPlayer::boating(mob, player) => {
                self.player = Some(player);
                true
            }
            _ => false,
        }
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let Some(player) = self.player else {
            return;
        };
        mob.memories_mut().set(LOOK_TARGET, entity_tracker(player, true));
        if let Some(seen) = mob.glimpse(player) {
            let (body, controls) = mob.parts();
            controls.look.set_look_at(body, [seen.position[0], seen.eye_y, seen.position[2]]);
        }
        SwimWithPlayer::give_glide(mob, player);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        match self.player {
            Some(player) if mob.me.in_water && SwimWithPlayer::boating(mob, player) => {
                mob.glimpse(player).is_some_and(|seen| distance_sqr(mob.me.body.position, seen.position) < SWIM_WITH_RANGE_SQR)
            }
            _ => false,
        }
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let Some(player) = self.player else {
            return;
        };
        let Some(seen) = mob.glimpse(player) else {
            return;
        };
        {
            let (body, controls) = mob.parts();
            let (max_y, max_x) = (body.max_head_y_rot() as f32 + HEAD_TURN_EXTRA, body.max_head_x_rot() as f32);
            controls.look.set_look_at_with([seen.position[0], seen.eye_y, seen.position[2]], max_y, max_x);
        }
        if distance_sqr(mob.me.body.position, seen.position) < SWIM_WITH_CLOSE_SQR {
            mob.stop_navigation();
        } else {
            mob.move_to_entity(player, SWIM_WITH_SPEED);
        }
        if SwimWithPlayer::boating(mob, player) && mob.level_random.next_int_bounded(GLIDE_AGAIN_ONE_IN) == 0 {
            SwimWithPlayer::give_glide(mob, player);
        }
    }
}

fn distance_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// `PenguinLocateEggSpotTask`: a random spot within 16 blocks it could stand on, or no egg after all.
struct LocateEggSpot;

impl<'a> Task<MobCtx<'a>> for LocateEggSpot {
    fn entry_condition(&self) -> &Conditions {
        &LOCATE_ENTRY
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let origin = mob.me.body.block_position();
        let spots = spots_around(origin, EGG_SEARCH, |spot| mob.egg_spot_accessible(spot));
        if spots.is_empty() {
            mob.give_up_egg();
            return;
        }
        let spot = spots[mob.random().next_int_bounded(spots.len() as i32) as usize];
        let dimension = mob.me.world.levels[mob.me.level].name.clone();
        mob.memories_mut().set(EGG_POS, GlobalPos { dimension, pos: spot });
    }
}

/// `PenguinTravelToEggSpotTask`: as the crab's trip to its burrow.
struct TravelToEggSpot;

impl<'a> Task<MobCtx<'a>> for TravelToEggSpot {
    fn entry_condition(&self) -> &Conditions {
        &EGG_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.egg_spot().is_some()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.walk_to_egg_spot();
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.egg_spot().is_some_and(|spot| mob.egg_spot_accessible(spot))
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.fnf_navigating() {
            mob.walk_to_egg_spot();
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        let Some(spot) = mob.egg_spot() else {
            return;
        };
        if !closer_to_center(spot, mob.me.body.position, AT_EGG_SPOT) || !mob.egg_spot_accessible(spot) {
            mob.give_up_egg();
            mob.memories_mut().erase(MemoryKind::PenguinEggPos);
        }
    }
}

/// `PenguinLayEggTask`: once beside its spot and still, it lays at once.
struct LayEgg;

impl<'a> Task<MobCtx<'a>> for LayEgg {
    fn entry_condition(&self) -> &Conditions {
        &EGG_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.egg_spot().is_some_and(|spot| mob.egg_spot_accessible(spot) && closer_to_center(spot, mob.me.body.position, LAYING_REACH)) && !mob.fnf_navigating()
    }

    fn can_still_use(&mut self, _mob: &mut MobCtx<'a>, _time: i64) -> bool {
        false
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if let Some(spot) = mob.egg_spot() {
            let below = mob.me.world.levels[mob.me.level].block([spot[0], spot[1] - 1, spot[2]]);
            mob.effects.push(Effect::LevelEvent(DESTROY_PARTICLES, spot, i32::from(below.id())));
            let pitch = LAY_EGG_PITCH.0 + mob.level_random.next_float() * LAY_EGG_PITCH.1;
            let center = spot.map(|axis| f64::from(axis) + 0.5);
            let sound = Footstep { sound: crate::game::sounds::sound_id(penguin::LAY_EGG_SOUND).into(), volume: LAY_EGG_VOLUME, pitch, position: center };
            mob.effects.push(Effect::Sound(sound, crate::game::sounds::BLOCKS));
            if let Some(egg) = calcite_data::Block::from_name(PENGUIN_EGG) {
                mob.effects.push(Effect::SetBlock(spot, egg.default_state(), SET_ALL));
            }
        }
        mob.give_up_egg();
        mob.memories_mut().erase(MemoryKind::PenguinEggPos);
    }
}
