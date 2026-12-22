//! Friends & Foes' `GlareBrain`, the glare's tasks and its sensor.
//!
//! Its activities, first valid wins: showing its owner a dark spot, eating glow berries, keeping away from monsters,
//! idling. The brain ticks, then its memories follow the glare's state, then the activity is chosen
//! (`GlareEntity.customServerAiStep`).

use calcite_ai::brain::behaviors::{
    AnimalMakeLove, BabyFollowAdult, CountDownCooldownTicks, FollowTemptation, GoToWantedItem, LookAtTargetSink, Lookable, MoveToTargetSink,
    SetEntityLookTargetSometimes, SetWalkTargetAwayFrom, SetWalkTargetFromLookTarget, StayCloseToTarget, Swim, entity_tracker,
    set_walk_and_look_target_memories,
};
use calcite_ai::brain::keys::{AVOID_TARGET, ITEM_PICKUP_COOLDOWN_TICKS, LOOK_TARGET, TEMPTATION_COOLDOWN_TICKS};
use calcite_ai::brain::sensors::{AdultSensor, NearestItemSensor, NearestLivingEntitySensor, PlayerSensor, TemptingSensor};
use calcite_ai::brain::{
    Activity, ActivityData, Brain, BrainView, Conditions, DoNothing, EntityRef, Fixed, GateBehavior, GlobalPos, MemoryKind, MemoryStatus, OneShot,
    PackedMemory, PositionTracker, Seer, Sensor, Task, visible_closest,
};
use calcite_ai::MobView;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::brain_build::{timed, type_id};
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::{MobBehavior, MobSensor as BoxedSensor};
use super::eggs::closer_to_center;
use super::glare::{
    self, DARK_SPOT, DARK_SPOT_COOLDOWN, DARK_SPOT_COOLDOWN_MEMORY, GLARE, GLOW_BERRIES_COOLDOWN, GLOW_BERRIES_COOLDOWN_MEMORY, GLOW_BERRIES_POS, IS_IDLE,
    IS_TAMED, ITEM_PICKUP_COOLDOWN, RETRY_COOLDOWN,
};
use crate::game::entities::tick::Effect;

const SWIM_CHANCE: f32 = 0.8;
const LOOK: (i32, i32) = (45, 90);
const WALK: (i32, i32) = (150, 250);
const DEFAULT: (i32, i32) = (60, 60);
const AVOID_SPEED: f32 = 1.25;
const AVOID_DISTANCE: i32 = 16;
const TEMPTED_SPEED: f32 = 1.25;
const ADULT_FOLLOW_RANGE: (i32, i32) = (5, 16);
const FOLLOWING_ADULT_SPEED: f32 = 1.25;
const OWNER_CLOSE_ENOUGH: i32 = 3;
const OWNER_TOO_FAR: i32 = 8;
const OWNER_SPEED: f32 = 2.0;
const LOOK_DISTANCE: f32 = 3.0;
const LOOK_INTERVAL: (i32, i32) = (30, 60);
const LOOK_WALK_SPEED: f32 = 1.0;
const LOOK_WALK_CLOSE_ENOUGH: i32 = 3;
const IDLE: (i32, i32) = (30, 60);
const LOVE: (i32, i32) = (110, 110);
const WANTED_ITEM_SPEED: f32 = 1.25;
const WANTED_ITEM_DISTANCE: i32 = 32;
const TRAVEL_TICKS: i32 = 300;
const GRUMPY_TICKS: i32 = 200;
const SHAKING_TICKS: i32 = 200;
const AT_SPOT: f64 = 1.5;
const BESIDE_SPOT: f64 = 2.0;
const DARK_SEARCH: (i32, i32) = (16, 8);
const BERRY_SEARCH: (i32, i32) = (16, 8);
const GLOW_RANGE: f64 = 24.0;
const GLOW_TICKS: i32 = 200;
const TELEPORT_DISTANCE_SQR: f64 = 1024.0;
/// `GlareSpecificSensor.AVOID_MEMORY_DURATION`: 5 to 10 seconds.
const AVOID_MEMORY: (i32, i32) = (100, 200);
const STROLL_ATTEMPTS: i32 = 10;
const STROLL_RANGE: i32 = 12;
const CACHED_REUSES: i32 = 20;
const SLOW: f64 = 0.05;
const NEAR_TARGET: i32 = 4;
/// `instanceof Monster`.
const MONSTER: &str = "Monster";
const CAVE_VINES: &str = "minecraft:cave_vines";
const CAVE_VINES_PLANT: &str = "minecraft:cave_vines_plant";

const SHOW_DARK_SPOT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 6] = [
    (MemoryKind::AvoidTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareIsTamed, MemoryStatus::ValuePresent),
    (MemoryKind::GlareIsIdle, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareDarkSpotLocatingCooldown, MemoryStatus::ValueAbsent),
];
const EAT_REQUIREMENTS: [(MemoryKind, MemoryStatus); 5] = [
    (MemoryKind::AvoidTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::BreedTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::TemptingPlayer, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareIsIdle, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareLocatingGlowBerriesCooldown, MemoryStatus::ValueAbsent),
];
const AVOID_REQUIREMENTS: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::AvoidTarget, MemoryStatus::ValuePresent),
    (MemoryKind::GlareIsTamed, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareIsIdle, MemoryStatus::ValueAbsent),
];
const IDLE_REQUIREMENTS: [(MemoryKind, MemoryStatus); 4] = [
    (MemoryKind::AvoidTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareIsIdle, MemoryStatus::ValueAbsent),
    (MemoryKind::GlareDarkSpotLocatingCooldown, MemoryStatus::ValuePresent),
    (MemoryKind::GlareLocatingGlowBerriesCooldown, MemoryStatus::ValuePresent),
];
const LOCATE_DARK_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::GlareDarkSpotLocatingCooldown, MemoryStatus::ValueAbsent), (MemoryKind::GlareDarkSpotPos, MemoryStatus::ValueAbsent)];
const DARK_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::GlareDarkSpotPos, MemoryStatus::ValuePresent)];
const LOCATE_BERRIES_ENTRY: [(MemoryKind, MemoryStatus); 2] =
    [(MemoryKind::GlareLocatingGlowBerriesCooldown, MemoryStatus::ValueAbsent), (MemoryKind::GlareGlowBerriesPos, MemoryStatus::ValueAbsent)];
const BERRIES_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::GlareGlowBerriesPos, MemoryStatus::ValuePresent)];
const STROLL_ENTRY: [(MemoryKind, MemoryStatus); 1] = [(MemoryKind::WalkTarget, MemoryStatus::ValueAbsent)];
const NO_ENTRY: [(MemoryKind, MemoryStatus); 0] = [];

fn core() -> ActivityData<MobBehavior> {
    let behaviors: Vec<Box<MobBehavior>> = vec![
        timed(Swim::new(SWIM_CHANCE), DEFAULT),
        timed(LookAtTargetSink, LOOK),
        timed(MoveToTargetSink::default(), WALK),
        timed(CountDownCooldownTicks::new(TEMPTATION_COOLDOWN_TICKS), DEFAULT),
        timed(CountDownCooldownTicks::new(ITEM_PICKUP_COOLDOWN_TICKS), DEFAULT),
        timed(CountDownCooldownTicks::new(GLOW_BERRIES_COOLDOWN_MEMORY), DEFAULT),
        timed(CountDownCooldownTicks::new(DARK_SPOT_COOLDOWN_MEMORY), DEFAULT),
    ];
    ActivityData::ranked(Activity::Core, 0, behaviors)
}

fn show_dark_spot() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(LocateDarkSpot, (1, 1))),
        (1, timed(TravelToDarkSpot, (TRAVEL_TICKS, TRAVEL_TICKS))),
        (2, timed(BeGrumpyAtDarkSpot::default(), (GRUMPY_TICKS, GRUMPY_TICKS))),
    ];
    ActivityData::prioritized(Activity::GlareShowDarkSpot, behaviors).requiring(&SHOW_DARK_SPOT_REQUIREMENTS)
}

fn eat_glow_berries() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, Box::new(OneShot::new(GoToWantedItem::new(Fixed(true), WANTED_ITEM_SPEED, true, WANTED_ITEM_DISTANCE)))),
        (1, timed(LocateGlowBerries, DEFAULT)),
        (2, timed(TravelToGlowBerries, (TRAVEL_TICKS, TRAVEL_TICKS))),
        (3, timed(ShakeGlowBerries::default(), (SHAKING_TICKS, SHAKING_TICKS))),
    ];
    ActivityData::prioritized(Activity::GlareEatGlowBerries, behaviors).requiring(&EAT_REQUIREMENTS)
}

fn avoid() -> ActivityData<MobBehavior> {
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![(0, Box::new(OneShot::new(SetWalkTargetAwayFrom::entity(AVOID_TARGET, AVOID_SPEED, AVOID_DISTANCE, false))))];
    ActivityData::prioritized(Activity::Avoid, behaviors).requiring(&AVOID_REQUIREMENTS)
}

fn owner_tracker(mob: &mut MobCtx) -> Option<PositionTracker> {
    let owner = mob.pet.as_ref()?.owner.as_ref()?;
    mob.fnf_tame().then(|| entity_tracker(owner.glimpse.id, true))
}

fn always(_: &MobCtx) -> bool {
    true
}

fn idle() -> ActivityData<MobBehavior> {
    let strolling: Vec<(Box<MobBehavior>, i32)> = vec![
        (Box::new(OneShot::new(SetWalkTargetFromLookTarget::new(Fixed(LOOK_WALK_SPEED), LOOK_WALK_CLOSE_ENOUGH))), 3),
        (timed(Stroll, DEFAULT), 2),
        (Box::new(DoNothing::new(IDLE.0, IDLE.1)), 1),
    ];
    let behaviors: Vec<(i32, Box<MobBehavior>)> = vec![
        (0, timed(FollowTemptation::new(Fixed(TEMPTED_SPEED)), DEFAULT)),
        (1, timed(AnimalMakeLove::new(type_id(GLARE)), LOVE)),
        (2, Box::new(OneShot::new(BabyFollowAdult::new(ADULT_FOLLOW_RANGE, Fixed(FOLLOWING_ADULT_SPEED))))),
        (3, timed(TeleportToOwner, DEFAULT)),
        (4, Box::new(OneShot::new(StayCloseToTarget::new(owner_tracker as fn(&mut MobCtx) -> Option<PositionTracker>, always as fn(&MobCtx) -> bool, OWNER_CLOSE_ENOUGH, OWNER_TOO_FAR, OWNER_SPEED)))),
        (5, Box::new(OneShot::new(SetEntityLookTargetSometimes::new(Lookable::Any, LOOK_DISTANCE, LOOK_INTERVAL)))),
        (6, Box::new(GateBehavior::run_one(&[], strolling))),
    ];
    ActivityData::prioritized(Activity::Idle, behaviors).requiring(&IDLE_REQUIREMENTS)
}

pub fn make_brain(packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
    let sensors: Vec<Box<BoxedSensor>> = vec![
        Box::new(NearestLivingEntitySensor),
        Box::new(PlayerSensor),
        Box::new(NearestItemSensor),
        Box::new(AdultSensor),
        Box::new(TemptingSensor),
        Box::new(GlareSpecificSensor),
    ];
    let activities = vec![core(), avoid(), idle(), show_dark_spot(), eat_glow_berries()];
    let (brain, mind) = Brain::build_remembering::<MobCtx<'_>>(&REMEMBERED, sensors, activities, packed, random);
    Thinker { mind, brain }
}

/// `GlareBrain.MEMORY_MODULES`. Its activities ask after `glare_is_idle`, which no task or sensor names, and Java's
/// brain finds an unregistered memory neither present nor absent.
const REMEMBERED: [MemoryKind; 19] = [
    MemoryKind::IsPanicking,
    MemoryKind::TemptingPlayer,
    MemoryKind::TemptationCooldownTicks,
    MemoryKind::ItemPickupCooldownTicks,
    MemoryKind::VisibleMobs,
    MemoryKind::Path,
    MemoryKind::LookTarget,
    MemoryKind::WalkTarget,
    MemoryKind::AteRecently,
    MemoryKind::BreedTarget,
    MemoryKind::AvoidTarget,
    MemoryKind::CantReachWalkTargetSince,
    MemoryKind::NearestVisibleWantedItem,
    MemoryKind::GlareDarkSpotPos,
    MemoryKind::GlareGlowBerriesPos,
    MemoryKind::GlareIsIdle,
    MemoryKind::GlareIsTamed,
    MemoryKind::GlareDarkSpotLocatingCooldown,
    MemoryKind::GlareLocatingGlowBerriesCooldown,
];

/// `GlareBrain.updateMemories` and `updateActivities`, after the brain has ticked. Its move control rests while it
/// sits (`GlareMoveControl`).
pub fn after_brain(mob: &mut MobCtx<'_>) {
    let can_locate = mob.can_locate_dark_spot();
    if (!mob.baby && !mob.fnf_tame() || !can_locate) && !mob.memories().has(MemoryKind::GlareDarkSpotLocatingCooldown) {
        mob.set_glare_cooldown(DARK_SPOT_COOLDOWN_MEMORY, DARK_SPOT_COOLDOWN);
    }
    if !crate::modded::friendsandfoes::config::config().enable_glare_griefing && !mob.memories().has(MemoryKind::GlareLocatingGlowBerriesCooldown) {
        mob.set_glare_cooldown(GLOW_BERRIES_COOLDOWN_MEMORY, GLOW_BERRIES_COOLDOWN);
    }
    if mob.glare_idle() {
        mob.memories_mut().set(IS_IDLE, true);
    } else {
        mob.memories_mut().erase(MemoryKind::GlareIsIdle);
    }
    if mob.fnf_tame() {
        mob.memories_mut().set(IS_TAMED, true);
    } else {
        mob.memories_mut().erase(MemoryKind::GlareIsTamed);
    }
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::GlareShowDarkSpot, Activity::GlareEatGlowBerries, Activity::Avoid, Activity::Idle]);
    let sitting = mob.glare_sitting();
    mob.parts().1.move_paused = sitting;
    mob.sync_cached_path();
}

/// `GlareSpecificSensor`: a wild glare keeps away from the nearest monster it sees, for 5 to 10 seconds.
struct GlareSpecificSensor;

impl<'a> Sensor<MobCtx<'a>> for GlareSpecificSensor {
    fn requires(&self) -> Vec<MemoryKind> {
        vec![MemoryKind::AvoidTarget]
    }

    fn sense(&mut self, mob: &mut MobCtx<'a>) {
        if mob.fnf_tame() {
            return;
        }
        let Some(monster) = visible_closest(mob, |_, living| calcite_data::entity_is(living.kind as usize, MONSTER)) else {
            return;
        };
        let time_to_live = mob.random().next_int_between_inclusive(AVOID_MEMORY.0, AVOID_MEMORY.1);
        mob.memories_mut().set_with_expiry(AVOID_TARGET, EntityRef(monster.id()), i64::from(time_to_live));
    }
}

impl MobCtx<'_> {
    pub(super) fn fnf_tame(&self) -> bool {
        match self.pending(calcite_data::entity_data_ids::TAMABLE_ANIMAL_DATA_FLAGS_ID) {
            EntityValue::Byte(flags) => flags & 4 != 0,
            _ => false,
        }
    }

    pub(super) fn glare_resting(&self) -> bool {
        self.glare_sitting() || self.glare_grumpy()
    }

    fn glare_sitting(&self) -> bool {
        self.pet.as_ref().is_some_and(|pet| pet.pet.ordered_to_sit)
    }

    fn glare_grumpy(&self) -> bool {
        match self.pending(glare::flags_slot()) {
            EntityValue::Byte(flags) => flags & 2 != 0,
            _ => false,
        }
    }

    fn set_glare_grumpy(&mut self, grumpy: bool) {
        let flags = match self.pending(glare::flags_slot()) {
            EntityValue::Byte(flags) => *flags,
            _ => 0,
        };
        self.synched.push(glare::grumpy_value(flags, grumpy));
    }

    /// `isOrderedToSit || isLeashed || isPassenger`, as `updateMemories` asks.
    fn glare_idle(&self) -> bool {
        self.glare_sitting() || self.leash.is_some() || self.vehicle.is_some()
    }

    fn set_glare_cooldown(&mut self, memory: calcite_ai::brain::Memory<i32>, (low, high): (i32, i32)) {
        let cooldown = self.random().next_int_between_inclusive(low, high);
        self.memories_mut().set(memory, cooldown);
    }

    fn holding_item(&self) -> bool {
        self.equipment.get(calcite_items::EquipmentSlot::MainHand).is_some()
    }

    /// `GlareLocateDarkSpotTask.canLocateDarkSpot`: a free, grown, tamed glare, at night or under cover.
    fn can_locate_dark_spot(&self) -> bool {
        if self.leash.is_some() || self.glare_sitting() || self.vehicle.is_some() || self.baby || !self.fnf_tame() {
            return false;
        }
        let level = &self.me.world.levels[self.me.level];
        !level.is_bright_outside() || !level.can_see_sky(self.me.body.block_position())
    }

    fn dark_spot(&self) -> Option<[i32; 3]> {
        self.memories().get(DARK_SPOT).map(|global| global.pos)
    }

    fn glow_berries(&self) -> Option<[i32; 3]> {
        self.memories().get(GLOW_BERRIES_POS).map(|global| global.pos)
    }

    fn is_dark(&self, pos: [i32; 3]) -> bool {
        self.me.world.levels[self.me.level].brightness(calcite_lighting::LightLayer::Block, pos) == 0
    }

    fn has_glow_berries(&self, pos: [i32; 3]) -> bool {
        has_glow_berries(self.me.world.levels[self.me.level].block(pos))
    }

    /// `GlareTravelToDarkSpotTask.canTravelToDarkSpot`.
    fn can_travel_to_dark_spot(&self) -> bool {
        self.can_locate_dark_spot() && self.dark_spot().is_some_and(|spot| self.is_dark(spot))
    }

    fn owner_id(&self) -> Option<i32> {
        self.pet.as_ref()?.owner.as_ref().map(|owner| owner.glimpse.id)
    }

    fn look_at_owner(&mut self) {
        if let Some(owner) = self.owner_id() {
            self.memories_mut().set(LOOK_TARGET, entity_tracker(owner, true));
        }
    }

    fn glare_sound(&mut self, sound: &str, volume: f32, pitch: f32) {
        let position = self.me.body.position;
        if let Some(effect) = glare::sound_at(self.data, position, sound, volume, pitch) {
            self.effects.push(effect);
        }
    }

    /// `ParticleSpawner.spawnParticles` of a block's particles, from the brain.
    fn glare_particles(&mut self, block: &str, count: i32) {
        let size = self.me.size;
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        let state = calcite_data::Block::from_name(block).map(|block| block.default_state());
        for _ in 0..count {
            let [x, y, z] = self.me.body.position;
            let random = &mut *self.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02];
            if let Some(state) = state {
                self.effects.push(Effect::BlockParticles(state, at, spread.map(|axis| axis as f32), 0.1));
            }
        }
    }

    /// Keeps the stroll's cached path as far along as the navigation has taken it, as Java shares the one object.
    pub(in super::super) fn sync_cached_path(&mut self) {
        let Some(state) = self.fnf.glare.as_deref_mut() else {
            return;
        };
        glare::sync_cached_path(state, self.navigation.path.path());
    }
}

/// `getBreedOffspring`: F&F resets the parent's cooldowns, not the young one's.
pub fn reset_cooldowns(mob: &mut MobCtx<'_>) {
    mob.set_glare_cooldown(DARK_SPOT_COOLDOWN_MEMORY, DARK_SPOT_COOLDOWN);
    mob.set_glare_cooldown(GLOW_BERRIES_COOLDOWN_MEMORY, GLOW_BERRIES_COOLDOWN);
    mob.set_glare_cooldown(calcite_ai::brain::Memory::of(MemoryKind::ItemPickupCooldownTicks), ITEM_PICKUP_COOLDOWN);
}

pub fn has_glow_berries(state: calcite_data::BlockState) -> bool {
    let name = state.block().name();
    (name == CAVE_VINES || name == CAVE_VINES_PLANT) && crate::world::interaction::is_true(state, "berries")
}

/// `GlareLocateDarkSpotTask`: any spot within 16 blocks, and 8 up or down, that is dark, open, and over something it
/// could stand on.
struct LocateDarkSpot;

impl<'a> Task<MobCtx<'a>> for LocateDarkSpot {
    fn entry_condition(&self) -> &Conditions {
        &LOCATE_DARK_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.can_locate_dark_spot()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let [ox, oy, oz] = mob.me.body.block_position();
        let (horizontal, vertical) = DARK_SEARCH;
        let level = &mob.me.world.levels[mob.me.level];
        let context = mob.collision_context();
        let mut spots = Vec::new();
        for z in oz - horizontal..=oz + horizontal {
            for y in oy - vertical..=oy + vertical {
                for x in ox - horizontal..=ox + horizontal {
                    let pos = [x, y, z];
                    let distance = f64::from((x - ox).pow(2) + (y - oy).pow(2) + (z - oz).pow(2));
                    let below = [x, y - 1, z];
                    if distance < f64::from(horizontal * horizontal)
                        && level.block(pos).is_air()
                        && level.block([x, y + 1, z]).is_air()
                        && level.brightness(calcite_lighting::LightLayer::Block, pos) == 0
                        && calcite_physics::entity_can_stand_on(level.block(below), level, below, &context)
                    {
                        spots.push(pos);
                    }
                }
            }
        }
        if spots.is_empty() {
            mob.set_glare_cooldown(DARK_SPOT_COOLDOWN_MEMORY, DARK_SPOT_COOLDOWN);
            return;
        }
        let spot = spots[mob.random().next_int_bounded(spots.len() as i32) as usize];
        let dimension = mob.me.world.levels[mob.me.level].name.clone();
        mob.memories_mut().set(DARK_SPOT, GlobalPos { dimension, pos: spot });
    }
}

/// `GlareTravelToDarkSpotTask`.
struct TravelToDarkSpot;

impl TravelToDarkSpot {
    fn fly_towards(mob: &mut MobCtx<'_>) {
        if let Some(spot) = mob.dark_spot() {
            let me = mob.me();
            set_walk_and_look_target_memories(mob, me, PositionTracker::Block(spot), 1.0, 0);
        }
    }
}

impl<'a> Task<MobCtx<'a>> for TravelToDarkSpot {
    fn entry_condition(&self) -> &Conditions {
        &DARK_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.can_travel_to_dark_spot() && mob.dark_spot().is_some_and(|spot| !closer_to_center(spot, mob.me.body.position, AT_SPOT))
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        TravelToDarkSpot::fly_towards(mob);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.can_travel_to_dark_spot() && mob.dark_spot().is_some_and(|spot| !closer_to_center(spot, mob.me.body.position, AT_SPOT) || mob.fnf_navigating())
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.fnf_navigating() {
            TravelToDarkSpot::fly_towards(mob);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        let Some(spot) = mob.dark_spot() else {
            return;
        };
        if !closer_to_center(spot, mob.me.body.position, AT_SPOT) || !mob.is_dark(spot) {
            mob.memories_mut().erase(MemoryKind::GlareDarkSpotPos);
            mob.set_glare_cooldown(DARK_SPOT_COOLDOWN_MEMORY, RETRY_COOLDOWN);
        }
    }
}

/// `GlareBeGrumpyAtDarkSpotTask`: beside the dark spot, it is grumpy at its owner for ten seconds, rustling and
/// shedding azalea leaves, and every monster within 24 blocks glows.
#[derive(Default)]
struct BeGrumpyAtDarkSpot {
    ticks: i32,
}

impl BeGrumpyAtDarkSpot {
    fn can(mob: &MobCtx<'_>) -> bool {
        mob.can_travel_to_dark_spot() && mob.owner_id().is_some() && mob.dark_spot().is_some_and(|spot| closer_to_center(spot, mob.me.body.position, BESIDE_SPOT))
    }
}

impl<'a> Task<MobCtx<'a>> for BeGrumpyAtDarkSpot {
    fn entry_condition(&self) -> &Conditions {
        &DARK_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        BeGrumpyAtDarkSpot::can(mob)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks = 0;
        mob.set_glare_grumpy(true);
        mob.look_at_owner();
        mob.effects.push(Effect::GlowMonsters(mob.me.body.block_position(), GLOW_RANGE, GLOW_TICKS));
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        BeGrumpyAtDarkSpot::can(mob)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks += 1;
        mob.look_at_owner();
        if !mob.glare_grumpy() {
            mob.set_glare_grumpy(true);
        }
        if self.ticks == 10 {
            mob.glare_sound(glare::GRUMPINESS_SOUND, glare::GRUMPY_VOLUME, glare::unseeded_pitch(glare::GRUMPY_PITCH));
        }
        if self.ticks % 3 == 0 && mob.random().next_boolean() {
            mob.glare_sound(glare::RUSTLE_SOUND, glare::RUSTLE_VOLUME, glare::RUSTLE_PITCH);
        }
        if self.ticks % 2 == 0 && mob.random().next_boolean() {
            let count = mob.random().next_int_between_inclusive(4, 10);
            mob.glare_particles("minecraft:azalea", count);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.set_glare_grumpy(false);
        mob.memories_mut().erase(MemoryKind::GlareDarkSpotPos);
        mob.set_glare_cooldown(DARK_SPOT_COOLDOWN_MEMORY, DARK_SPOT_COOLDOWN);
    }
}

fn griefing() -> bool {
    crate::modded::friendsandfoes::config::config().enable_glare_griefing
}

/// `GlareLocateGlowBerriesTask`: a random cave vine with berries within 16 blocks, and 8 up or down, by Manhattan
/// distance.
struct LocateGlowBerries;

impl<'a> Task<MobCtx<'a>> for LocateGlowBerries {
    fn entry_condition(&self) -> &Conditions {
        &LOCATE_BERRIES_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        griefing() && mob.leash.is_none() && !mob.glare_sitting() && mob.vehicle.is_none() && !mob.holding_item()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let origin = mob.me.body.block_position();
        let (horizontal, vertical) = BERRY_SEARCH;
        let berries: Vec<[i32; 3]> = calcite_ai::brain::ManhattanBox::new(origin, horizontal, vertical, horizontal).filter(|&pos| mob.has_glow_berries(pos)).collect();
        if berries.is_empty() {
            mob.set_glare_cooldown(GLOW_BERRIES_COOLDOWN_MEMORY, GLOW_BERRIES_COOLDOWN);
            return;
        }
        let pos = berries[mob.random().next_int_bounded(berries.len() as i32) as usize];
        let dimension = mob.me.world.levels[mob.me.level].name.clone();
        mob.memories_mut().set(GLOW_BERRIES_POS, GlobalPos { dimension, pos });
    }
}

/// `GlareTravelToGlowBerriesTask`.
struct TravelToGlowBerries;

impl TravelToGlowBerries {
    fn can_go(mob: &MobCtx<'_>) -> bool {
        griefing() && mob.leash.is_none() && !mob.glare_sitting() && !mob.holding_item()
    }

    fn fly_towards(mob: &mut MobCtx<'_>) {
        if let Some(pos) = mob.glow_berries() {
            let me = mob.me();
            set_walk_and_look_target_memories(mob, me, PositionTracker::Block(pos), 1.0, 0);
        }
    }
}

impl<'a> Task<MobCtx<'a>> for TravelToGlowBerries {
    fn entry_condition(&self) -> &Conditions {
        &BERRIES_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        TravelToGlowBerries::can_go(mob)
            && mob.glow_berries().is_some_and(|pos| !closer_to_center(pos, mob.me.body.position, AT_SPOT) && mob.has_glow_berries(pos))
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        TravelToGlowBerries::fly_towards(mob);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.glow_berries().is_some_and(|pos| {
            TravelToGlowBerries::can_go(mob) && (!closer_to_center(pos, mob.me.body.position, AT_SPOT) || mob.fnf_navigating()) && mob.has_glow_berries(pos)
        })
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        if !mob.fnf_navigating() {
            TravelToGlowBerries::fly_towards(mob);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        let Some(pos) = mob.glow_berries() else {
            return;
        };
        if !closer_to_center(pos, mob.me.body.position, AT_SPOT) || !mob.has_glow_berries(pos) {
            mob.memories_mut().erase(MemoryKind::GlareGlowBerriesPos);
            mob.set_glare_cooldown(GLOW_BERRIES_COOLDOWN_MEMORY, RETRY_COOLDOWN);
        }
    }
}

/// `GlareShakeGlowBerriesTask`: beside the vine, it rustles it until, after five seconds, the berries may fall.
#[derive(Default)]
struct ShakeGlowBerries {
    ticks: i32,
}

impl ShakeGlowBerries {
    fn can(mob: &MobCtx<'_>) -> bool {
        mob.mob_griefing()
            && griefing()
            && mob.leash.is_none()
            && !mob.glare_sitting()
            && !mob.holding_item()
            && mob.glow_berries().is_some_and(|pos| closer_to_center(pos, mob.me.body.position, BESIDE_SPOT) && mob.has_glow_berries(pos))
    }
}

impl<'a> Task<MobCtx<'a>> for ShakeGlowBerries {
    fn entry_condition(&self) -> &Conditions {
        &BERRIES_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        ShakeGlowBerries::can(mob)
    }

    fn start(&mut self, _mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks = 0;
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        ShakeGlowBerries::can(mob)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        self.ticks += 1;
        if self.ticks % 5 == 0 && mob.random().next_float() > 0.85 {
            mob.glare_sound(glare::RUSTLE_SOUND, glare::RUSTLE_VOLUME, glare::RUSTLE_PITCH);
        }
        if mob.random().next_float() < 0.05 && self.ticks > 100 {
            let position = mob.me.body.position;
            if let Some(sound) = glare::ambient_sound(mob.data, position) {
                mob.effects.push(sound);
            }
            if mob.mob_griefing()
                && griefing()
                && let Some(pos) = mob.glow_berries()
                && mob.has_glow_berries(pos)
            {
                mob.effects.push(Effect::PickBerries(pos));
            }
            mob.set_glare_cooldown(GLOW_BERRIES_COOLDOWN_MEMORY, GLOW_BERRIES_COOLDOWN);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        mob.memories_mut().erase(MemoryKind::GlareGlowBerriesPos);
    }
}

/// `GlareStrollTask`: a flight to a random open spot about it, near the ground under the sky, or through the cave; or the
/// last such flight again, if it was cut short.
struct Stroll;

impl Stroll {
    fn ground(mob: &MobCtx<'_>) -> [i32; 3] {
        let level = &mob.me.world.levels[mob.me.level];
        let mut pos = mob.me.body.block_position();
        while level.block(pos).is_air() && pos[1] > level.min_y() {
            pos[1] -= 1;
        }
        pos
    }

    fn update_cached_path(mob: &mut MobCtx<'_>) {
        mob.sync_cached_path();
        let here = mob.me.body.block_position();
        let speed = mob.me.body.delta.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
        let (timer, cached) = match mob.fnf.glare.as_deref() {
            Some(state) => (state.path_timer, state.cached_path.clone()),
            None => return,
        };
        if let Some(cached) = cached
            && timer <= CACHED_REUSES
            && (speed > SLOW || timer <= 5)
            && (0..3).map(|axis| (here[axis] - cached.target()[axis]).abs()).sum::<i32>() > NEAR_TARGET
        {
            mob.move_along(Some(cached), 1.0);
            if let Some(state) = mob.fnf.glare.as_deref_mut() {
                state.path_timer += 1;
            }
            return;
        }
        let level = &mob.me.world.levels[mob.me.level];
        let ground = Stroll::ground(mob)[1];
        let sky = level.can_see_sky(here);
        let close_to_ground = (f64::from(ground) - mob.me.body.position[1]).abs() < 3.0;
        let mut target = here;
        for attempt in 0..STROLL_ATTEMPTS {
            let range = STROLL_RANGE - attempt;
            let x = here[0] + mob.random().next_int_between_inclusive(-range, range);
            let z = here[2] + mob.random().next_int_between_inclusive(-range, range);
            let (low, high) = match (sky, close_to_ground) {
                (true, true) => (ground, ground + range / 2),
                (true, false) => (ground - range / 4, ground + range / 4),
                (false, true) => (ground, ground + range),
                (false, false) => (ground - range / 2, ground + range / 2),
            };
            let y = mob.random().next_int_between_inclusive(low, high);
            target = [x, y, z];
            if mob.me.world.levels[mob.me.level].block(target).is_air() {
                break;
            }
        }
        if !mob.me.world.levels[mob.me.level].block(target).is_air() {
            return;
        }
        let path = mob.create_path_to_block(target, 1);
        let created = path.clone();
        mob.move_along(path, 1.0);
        if let Some(path) = created
            && let Some(state) = mob.fnf.glare.as_deref_mut()
        {
            state.cached_path = Some(path);
            state.path_timer = 0;
        }
    }
}

impl<'a> Task<MobCtx<'a>> for Stroll {
    fn entry_condition(&self) -> &Conditions {
        &STROLL_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.fnf_navigating()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        Stroll::update_cached_path(mob);
    }

    fn can_still_use(&mut self, mob: &mut MobCtx<'a>, _time: i64) -> bool {
        mob.fnf_navigating()
    }
}

/// `GlareTeleportToOwnerTask`: more than 32 blocks from its owner, it tries ten spots about them.
struct TeleportToOwner;

impl<'a> Task<MobCtx<'a>> for TeleportToOwner {
    fn entry_condition(&self) -> &Conditions {
        &NO_ENTRY
    }

    fn check_extra_start_conditions(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let Some(owner) = mob.pet.as_ref().and_then(|pet| pet.owner.as_ref()) else {
            return false;
        };
        let distance: f64 = (0..3).map(|axis| (owner.glimpse.position[axis] - mob.me.body.position[axis]).powi(2)).sum();
        !owner.spectator && mob.leash.is_none() && !mob.glare_sitting() && mob.vehicle.is_none() && distance >= TELEPORT_DISTANCE_SQR
    }

    fn start(&mut self, mob: &mut MobCtx<'a>, _time: i64) {
        let Some(owner) = mob.pet.as_ref().and_then(|pet| pet.owner.as_ref()).map(|owner| owner.glimpse.position) else {
            return;
        };
        let block = owner.map(|axis| axis.floor() as i32);
        for _ in 0..10 {
            let dx = mob.random().next_int_bounded(7) - 3;
            let dy = mob.random().next_int_bounded(3) - 1;
            let dz = mob.random().next_int_bounded(7) - 3;
            let [x, y, z] = [block[0] + dx, block[1] + dy, block[2] + dz];
            if (f64::from(x) - owner[0]).abs() < 2.0 && (f64::from(z) - owner[2]).abs() < 2.0 {
                continue;
            }
            let here = mob.me.body.block_position();
            let shift = [f64::from(x - here[0]), f64::from(y - here[1]), f64::from(z - here[2])];
            if !mob.no_collision_moved(shift) {
                continue;
            }
            let rotation = mob.me.body.rotation;
            mob.me.body.snap_to([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], rotation);
            mob.stop_navigation();
            return;
        }
    }
}
