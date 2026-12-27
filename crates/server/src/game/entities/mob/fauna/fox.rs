use calcite_ai::{
    ClimbOnTopOfPowderSnowGoal, DefendTrustedTargetGoal, FOX_CROUCHING, FOX_SITTING, FOX_SLEEPING, FaceplantGoal, FoxAvoidGoal, FoxBreedGoal, FoxEatBerriesGoal, FoxFloatGoal,
    FoxFollowParentGoal, FoxLookAtPlayerGoal, FoxMeleeAttackGoal, FoxPanicGoal, FoxPounceGoal, FoxSearchForItemsGoal, FoxStrollThroughVillageGoal, LeapAtTargetGoal,
    NearestAttackableTargetGoal, PerchAndSearchGoal, Prey, RandomStrollGoal, SeekShelterGoal, SleepGoal, StalkPreyGoal, Threats,
};
use calcite_data::attribute_ids::FOLLOW_RANGE;
use calcite_data::entity_data_ids::{FOX_DATA_FLAGS_ID, FOX_DATA_TRUSTED_ID_0, FOX_DATA_TRUSTED_ID_1, FOX_DATA_TYPE_ID};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::combat::uuid_of;
use super::super::MobState;
use super::super::ageable::{Animal, in_item_tag};
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::game::entities::wire_values::{reference_of, reference_value};
use crate::physics::Dimensions;

pub const FOX: &str = "minecraft:fox";
pub const CLASS_NAME: &str = "Fox";
const BABY_SCALE: f32 = 0.6;
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 0.6 * BABY_SCALE, height: 0.7 * BABY_SCALE, eye_height: 0.343_75 };
pub const SNOW_FOX_BIOMES: &str = "minecraft:spawns_snow_foxes";
pub const SCREECH_VOLUME: f32 = 2.0;
pub const MAX_CROUCH: f32 = 5.0;
const CROUCH_STEP: f32 = 0.2;
const RED: i32 = 0;
const SNOW: i32 = 1;
const VARIANT_NAMES: [&str; 2] = ["red", "snow"];
const FOX_FOOD: &str = "minecraft:fox_food";
const TRUSTED: &str = "Trusted";
const SLEEPING: &str = "Sleeping";
const TYPE: &str = "Type";
const SITTING: &str = "Sitting";
const CROUCHING: &str = "Crouching";
const PANIC_SPEED: f64 = 2.2;
const BREED_SPEED: f64 = 1.0;
const PLAYER_AVOID_DISTANCE: f32 = 16.0;
const BEAST_AVOID_DISTANCE: f32 = 8.0;
const AVOID_WALK_SPEED: f64 = 1.6;
const AVOID_SPRINT_SPEED: f64 = 1.4;
const SHELTER_SPEED: f64 = 1.25;
const MELEE_SPEED: f64 = 1.2000000476837158;
const FOLLOW_SPEED: f64 = 1.25;
const VILLAGE_INTERVAL: i32 = 200;
const BERRY_SPEED: f64 = 1.2000000476837158;
const BERRY_RANGE: i32 = 12;
const BERRY_VERTICAL_RANGE: i32 = 1;
const LEAP_HEIGHT: f32 = 0.4;
const STROLL_SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 24.0;
const TARGET_INTERVAL: i32 = 10;
const FISH_INTERVAL: i32 = 20;
const PREY: &[&str] = &["minecraft:chicken", "minecraft:rabbit"];
const TURTLES: &[&str] = &["minecraft:turtle"];
const SCHOOLING_FISH: &str = "AbstractSchoolingFish";
const LAND_PRIORITY: [i32; 2] = [4, 6];
const FISH_PRIORITY: [i32; 2] = [6, 4];

#[derive(Default)]
pub struct Fox {
    pub animal: Animal,
    pub ticks_since_eaten: i32,
    pub crouch_amount: f32,
    pub target_goals: bool,
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, FOX_FOOD)
}

fn baby_on_land(target: &calcite_ai::Combatant) -> bool {
    target.baby && !target.in_water
}

pub fn register_goals(mob: &mut MobState, random: &mut impl RandomSource) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FoxFloatGoal));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(0, Box::new(ClimbOnTopOfPowderSnowGoal));
    goals.add_goal(1, Box::new(FaceplantGoal::default()));
    goals.add_goal(2, Box::new(FoxPanicGoal::new(PANIC_SPEED)));
    goals.add_goal(3, Box::new(FoxBreedGoal::new(BREED_SPEED)));
    goals.add_goal(4, Box::new(FoxAvoidGoal::new(Threats::Players, PLAYER_AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(4, Box::new(FoxAvoidGoal::new(Threats::Wolves, BEAST_AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(4, Box::new(FoxAvoidGoal::new(Threats::PolarBears, BEAST_AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(5, Box::new(StalkPreyGoal));
    goals.add_goal(6, Box::new(FoxPounceGoal));
    goals.add_goal(6, Box::new(SeekShelterGoal::new(SHELTER_SPEED)));
    goals.add_goal(7, Box::new(FoxMeleeAttackGoal::new(MELEE_SPEED, true)));
    goals.add_goal(7, Box::new(SleepGoal::new(random)));
    goals.add_goal(8, Box::new(FoxFollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(9, Box::new(FoxStrollThroughVillageGoal::new(VILLAGE_INTERVAL)));
    goals.add_goal(10, Box::new(FoxEatBerriesGoal::new(BERRY_SPEED, BERRY_RANGE, BERRY_VERTICAL_RANGE)));
    goals.add_goal(10, Box::new(LeapAtTargetGoal::new(LEAP_HEIGHT)));
    goals.add_goal(11, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(11, Box::new(FoxSearchForItemsGoal));
    goals.add_goal(12, Box::new(FoxLookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(13, Box::new(PerchAndSearchGoal::default()));
    if crate::modded::aether::present() {
        goals.add_goal(10, Box::new(FoxEatBerriesGoal::blue(BERRY_SPEED, BERRY_RANGE, BERRY_VERTICAL_RANGE)));
    }
    let built_range = mob.living.attributes.value(FOLLOW_RANGE);
    mob.selectors.targets.add_goal(3, Box::new(DefendTrustedTargetGoal::new(built_range)));
    mob.can_pick_up_loot = true;
}

pub fn set_target_goals(mob: &mut MobState, data: &SynchedData) {
    let snow = variant(data) == SNOW;
    let super::super::MobKind::Fauna(super::Fauna::Fox(fox)) = &mut mob.kind else {
        return;
    };
    if fox.target_goals {
        return;
    }
    fox.target_goals = true;
    let [land, fish] = if snow { [LAND_PRIORITY[1], FISH_PRIORITY[1]] } else { [LAND_PRIORITY[0], FISH_PRIORITY[0]] };
    let land_goal = Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(PREY), TARGET_INTERVAL, false, None));
    let turtle_goal = Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(TURTLES), TARGET_INTERVAL, false, Some(baby_on_land)));
    let fish_goal = Box::new(NearestAttackableTargetGoal::with(Prey::Class(SCHOOLING_FISH), FISH_INTERVAL, false, None));
    let targets = &mut mob.selectors.targets;
    if snow {
        targets.add_goal(fish, fish_goal);
        targets.add_goal(land, land_goal);
        targets.add_goal(land, turtle_goal);
    } else {
        targets.add_goal(land, land_goal);
        targets.add_goal(land, turtle_goal);
        targets.add_goal(fish, fish_goal);
    }
}

pub fn variant(data: &SynchedData) -> i32 {
    let id = data.int(FOX_DATA_TYPE_ID);
    if id == SNOW { SNOW } else { RED }
}

pub fn variant_name(data: &SynchedData) -> &'static str {
    if variant(data) == SNOW { "snow" } else { "red" }
}

pub fn set_variant(data: &mut SynchedData, variant: i32) {
    data.set(FOX_DATA_TYPE_ID, EntityValue::Int(variant));
}

pub fn biome_variant(snowy: bool) -> i32 {
    if snowy { SNOW } else { RED }
}

pub fn flags(data: &SynchedData) -> u8 {
    data.byte(FOX_DATA_FLAGS_ID)
}

pub fn has(data: &SynchedData, flag: u8) -> bool {
    flags(data) & flag != 0
}

pub fn flag_value(flags: u8, flag: u8, on: bool) -> (u8, EntityValue) {
    let flags = if on { flags | flag } else { flags & !flag };
    (FOX_DATA_FLAGS_ID, EntityValue::Byte(flags))
}

pub fn set_flag(data: &mut SynchedData, flag: u8, on: bool) {
    let (id, value) = flag_value(flags(data), flag, on);
    data.set(id, value);
}

pub fn trusted(data: &SynchedData) -> Vec<u128> {
    [FOX_DATA_TRUSTED_ID_0, FOX_DATA_TRUSTED_ID_1].into_iter().filter_map(|slot| reference_of(data.get(slot))).collect()
}

pub fn add_trusted(data: &mut SynchedData, uuid: u128) {
    let slot = if reference_of(data.get(FOX_DATA_TRUSTED_ID_0)).is_some() { FOX_DATA_TRUSTED_ID_1 } else { FOX_DATA_TRUSTED_ID_0 };
    data.set(slot, reference_value(Some(uuid)));
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Hurt => Some(sound_id("minecraft:entity.fox.hurt")),
        Voice::Death => Some(sound_id("minecraft:entity.fox.death")),
        Voice::Ambient | Voice::Eat | Voice::Step => None,
    }
}

pub fn screech() -> u32 {
    sound_id("minecraft:entity.fox.screech")
}

pub fn ambient_voice(data: &SynchedData, random: &mut impl RandomSource, dark: bool, alone: bool) -> (u32, Option<f32>) {
    let first = ambient_pick(data, random, dark, alone);
    if first == screech() {
        return (first, Some(SCREECH_VOLUME));
    }
    (ambient_pick(data, random, dark, alone), None)
}

fn ambient_pick(data: &SynchedData, random: &mut impl RandomSource, dark: bool, alone: bool) -> u32 {
    if has(data, FOX_SLEEPING) {
        return sound_id("minecraft:entity.fox.sleep");
    }
    if dark && random.next_float() < 0.1 && alone {
        return screech();
    }
    sound_id("minecraft:entity.fox.ambient")
}

impl Fox {
    pub fn tick_crouch(&mut self, crouching: bool) {
        self.crouch_amount = if crouching { (self.crouch_amount + CROUCH_STEP).min(MAX_CROUCH) } else { 0.0 };
    }

    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(TRUSTED, Tag::List(trusted(data).into_iter().map(Tag::from_uuid).collect()));
        put(SLEEPING, Tag::Byte(i8::from(has(data, FOX_SLEEPING))));
        put(TYPE, Tag::String(VARIANT_NAMES[variant(data) as usize].to_owned()));
        put(SITTING, Tag::Byte(i8::from(has(data, FOX_SITTING))));
        put(CROUCHING, Tag::Byte(i8::from(has(data, FOX_CROUCHING))));
    }

    pub fn load(tag: &Compound, data: &mut SynchedData) {
        data.set(FOX_DATA_TRUSTED_ID_0, reference_value(None));
        data.set(FOX_DATA_TRUSTED_ID_1, reference_value(None));
        let listed: Option<Vec<u128>> = tag.list(TRUSTED).map_or(Some(Vec::new()), |list| list.iter().map(|entry| uuid_of(Some(entry))).collect());
        for uuid in listed.unwrap_or_default() {
            add_trusted(data, uuid);
        }
        set_flag(data, FOX_SLEEPING, tag.boolean(SLEEPING).unwrap_or(false));
        let named = tag.string(TYPE).and_then(|name| VARIANT_NAMES.iter().position(|variant| *variant == name));
        set_variant(data, named.map_or(RED, |index| index as i32));
        set_flag(data, FOX_SITTING, tag.boolean(SITTING).unwrap_or(false));
        set_flag(data, FOX_CROUCHING, tag.boolean(CROUCHING).unwrap_or(false));
    }
}
