use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal,
    RandomStrollGoal, SwellGoal, Threats,
};
use calcite_data::entity_data_ids::{CREEPER_DATA_IS_IGNITED, CREEPER_DATA_IS_POWERED, CREEPER_DATA_SWELL_DIR};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::MobState;
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;

pub const CREEPER: &str = "minecraft:creeper";
const DEFAULT_FUSE: i32 = 30;
const DEFAULT_RADIUS: i32 = 3;
const FALL_SWELL_SCALE: f64 = 1.5;
const FALL_SWELL_MARGIN: i32 = 5;
const POWERED: &str = "powered";
const FUSE: &str = "Fuse";
const EXPLOSION_RADIUS: &str = "ExplosionRadius";
const IGNITED: &str = "ignited";
const AVOID_DISTANCE: f32 = 6.0;
const AVOID_WALK_SPEED: f64 = 1.0;
const AVOID_SPRINT_SPEED: f64 = 1.2;
const ATTACK_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 0.8;
const LOOK_DISTANCE: f32 = 8.0;
const POWERED_MULTIPLIER: f32 = 2.0;

pub struct Creeper {
    pub old_swell: i32,
    pub swell: i32,
    pub max_swell: i32,
    pub explosion_radius: i32,
    pub dropped_skulls: bool,
}

impl Default for Creeper {
    fn default() -> Creeper {
        Creeper { old_swell: 0, swell: 0, max_swell: DEFAULT_FUSE, explosion_radius: DEFAULT_RADIUS, dropped_skulls: false }
    }
}

pub struct Swelled {
    pub primed: bool,
    pub explosion: Option<f32>,
}

pub fn swell_dir(data: &SynchedData) -> i32 {
    data.int(CREEPER_DATA_SWELL_DIR)
}

pub fn set_swell_dir(data: &mut SynchedData, dir: i32) {
    data.set(CREEPER_DATA_SWELL_DIR, EntityValue::Int(dir));
}

pub fn ignite(data: &mut SynchedData) {
    data.set(CREEPER_DATA_IS_IGNITED, EntityValue::Bool(true));
}

pub fn power(data: &mut SynchedData) {
    data.set(CREEPER_DATA_IS_POWERED, EntityValue::Bool(true));
}

impl Creeper {
    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let name = match voice {
            Voice::Hurt => "minecraft:entity.creeper.hurt",
            Voice::Death => "minecraft:entity.creeper.death",
            Voice::Ambient | Voice::Step | Voice::Eat => return None,
        };
        Some(sound_id(name))
    }

    pub fn swell(&mut self, data: &mut SynchedData) -> Swelled {
        self.old_swell = self.swell;
        if data.boolean(CREEPER_DATA_IS_IGNITED) {
            set_swell_dir(data, 1);
        }
        let dir = swell_dir(data);
        let primed = dir > 0 && self.swell == 0;
        self.swell = (self.swell + dir).max(0);
        if self.swell < self.max_swell {
            return Swelled { primed, explosion: None };
        }
        self.swell = self.max_swell;
        let multiplier = if data.boolean(CREEPER_DATA_IS_POWERED) { POWERED_MULTIPLIER } else { 1.0 };
        Swelled { primed, explosion: Some(self.explosion_radius as f32 * multiplier) }
    }

    pub fn is_calm(&self, data: &SynchedData) -> bool {
        self.swell == 0 && swell_dir(data) <= 0 && !data.boolean(CREEPER_DATA_IS_IGNITED)
    }

    pub fn drops_skulls(&self, data: &SynchedData) -> bool {
        data.boolean(CREEPER_DATA_IS_POWERED) && !self.dropped_skulls
    }

    pub fn fell(&mut self, fall_distance: f64) {
        self.swell += (fall_distance * FALL_SWELL_SCALE) as i32;
        self.swell = self.swell.min(self.max_swell - FALL_SWELL_MARGIN);
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(POWERED, Tag::Byte(i8::from(data.boolean(CREEPER_DATA_IS_POWERED))));
        put(FUSE, Tag::Short(self.max_swell as i16));
        put(EXPLOSION_RADIUS, Tag::Byte(self.explosion_radius as i8));
        put(IGNITED, Tag::Byte(i8::from(data.boolean(CREEPER_DATA_IS_IGNITED))));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        data.set(CREEPER_DATA_IS_POWERED, EntityValue::Bool(tag.boolean(POWERED).unwrap_or(false)));
        self.max_swell = tag.int(FUSE).map_or(DEFAULT_FUSE, |fuse| i32::from(fuse as i16));
        self.explosion_radius = tag.byte(EXPLOSION_RADIUS).map_or(DEFAULT_RADIUS, i32::from);
        if tag.boolean(IGNITED).unwrap_or(false) {
            ignite(data);
        }
    }
}

pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(SwellGoal::default()));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Ocelots, AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Cats, AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(4, Box::new(MeleeAttackGoal::new(ATTACK_SPEED, false)));
    goals.add_goal(5, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    mob.navigation.path.set_can_float(true);
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
    targets.add_goal(2, Box::new(HurtByTargetGoal::new()));
}
