use calcite_ai::{
    BreedGoal, FloatGoal, LeapAtTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, OcelotAttackGoal, Prey, RandomStrollGoal, ShyAvoidGoal, ShyTemptGoal, TemptGoal,
};
use calcite_data::entity_data_ids::OCELOT_DATA_TRUSTING;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::{MobState, mob_mut};
use super::super::ageable::{Animal, in_item_tag};
use super::super::view::MobCtx;
use super::super::voice::{Voice, sound_id};
use super::feline::Feline;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::physics::Dimensions;

pub const OCELOT: &str = "minecraft:ocelot";
pub const CLASS_NAME: &str = "Ocelot";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.3, height: 0.35, eye_height: 0.343_75 };
pub const AMBIENT_INTERVAL: i32 = 900;
pub const DESPAWN_AGE: i32 = 2400;
pub const BABY_CHANCE: f32 = 1.0;
pub const TRUST_ODDS: i32 = 3;
pub const TRUST_EVENT: u8 = 41;
pub const DISTRUST_EVENT: u8 = 40;
pub const FEED_RANGE_SQR: f64 = 9.0;
const TRUSTING: &str = "Trusting";
const OCELOT_FOOD: &str = "minecraft:ocelot_food";
const TEMPT_SPEED: f64 = 0.6;
const LEAP_HEIGHT: f32 = 0.3;
const BREED_SPEED: f64 = 0.8;
const STROLL_SPEED: f64 = 0.8;
const STROLL_PROBABILITY: f32 = 1.000_000_1E-5;
const LOOK_DISTANCE: f32 = 10.0;
const AVOID_PRIORITY: i32 = 4;
const AVOID_DISTANCE: f32 = 16.0;
const WALK_SPEED: f64 = 0.8;
const SPRINT_SPEED: f64 = 1.33;
const TURTLE_INTERVAL: i32 = 10;
const CHICKENS: &[&str] = &["minecraft:chicken"];
const TURTLES: &[&str] = &["minecraft:turtle"];

#[derive(Default)]
pub struct Ocelot {
    pub animal: Animal,
    pub feline: Feline,
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, OCELOT_FOOD)
}

fn baby_on_land(target: &calcite_ai::Combatant) -> bool {
    target.baby && !target.in_water
}

pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(3, Box::new(ShyTemptGoal::ocelot(TemptGoal::new(TEMPT_SPEED, Box::new(is_food), true))));
    goals.add_goal(7, Box::new(LeapAtTargetGoal::new(LEAP_HEIGHT)));
    goals.add_goal(8, Box::new(OcelotAttackGoal::default()));
    goals.add_goal(9, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(10, Box::new(RandomStrollGoal::water_avoiding_with(STROLL_SPEED, STROLL_PROBABILITY)));
    goals.add_goal(11, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(CHICKENS), false)));
    targets.add_goal(1, Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(TURTLES), TURTLE_INTERVAL, false, Some(baby_on_land))));
    reassess_trusting_goals(mob, false);
}

pub fn reassess_trusting_goals(mob: &mut MobState, trusting: bool) {
    let goals = &mut mob.selectors.goals;
    let avoid = goals.take_where::<MobCtx>(|goal| goal.shy()).unwrap_or_else(|| Box::new(ShyAvoidGoal::ocelot(AVOID_DISTANCE, WALK_SPEED, SPRINT_SPEED)));
    if !trusting {
        goals.add_goal(AVOID_PRIORITY, avoid);
    }
}

pub fn trust(entity: &mut Entity) {
    set_trusting(&mut entity.data, true);
    reassess_trusting_goals(mob_mut(&mut entity.behavior), true);
}

pub fn trusting(data: &SynchedData) -> bool {
    data.boolean(OCELOT_DATA_TRUSTING)
}

pub fn set_trusting(data: &mut SynchedData, trusting: bool) {
    data.set(OCELOT_DATA_TRUSTING, EntityValue::Bool(trusting));
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Ambient => Some(sound_id("minecraft:entity.ocelot.ambient")),
        Voice::Hurt => Some(sound_id("minecraft:entity.ocelot.hurt")),
        Voice::Death => Some(sound_id("minecraft:entity.ocelot.death")),
        Voice::Eat | Voice::Step => None,
    }
}

impl Ocelot {
    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(TRUSTING, Tag::Byte(i8::from(trusting(data))));
    }

    pub fn load(tag: &Compound, data: &mut SynchedData) {
        set_trusting(data, tag.boolean(TRUSTING).unwrap_or(false));
    }
}
