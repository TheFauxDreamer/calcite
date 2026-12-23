use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HoldGroundAttackGoal, JohnnyAttackGoal, HurtByTargetGoal, LookAtMobGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RaiderOpenDoorGoal,
    RandomStrollGoal, RangedCrossbowAttackGoal, Threats, VindicatorBreakDoorGoal,
};
use calcite_items::EquipmentSlot;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::simple_container::SimpleContainer;
use super::super::spawn_gear::{Hazard, enchant_spawned_armor, enchant_spawned_weapon};
use super::super::{MobState, mob_mut};
use super::super::enchant_with_provider;
use super::gear::{gear, weapon};
use super::{RAIDER_CLASS, RaiderClass, raider};
use crate::game::component::{Component, Contents};
use crate::game::entities::entity::Entity;

pub const PILLAGER: &str = "minecraft:pillager";
pub const VINDICATOR: &str = "minecraft:vindicator";
pub const PILLAGER_CLASS: &str = "Pillager";
pub const VINDICATOR_CLASS: &str = "Vindicator";
const INVENTORY_SIZE: usize = 5;
const JOHNNY: &str = "Johnny";
const CREAKING_AVOID_PRIORITY: i32 = 1;
const CREAKING_AVOID_DISTANCE: f32 = 8.0;
const CREAKING_AVOID_WALK: f64 = 1.0;
const CREAKING_AVOID_SPRINT: f64 = 1.2;
const HOLD_GROUND_RADIUS: f32 = 10.0;
const CROSSBOW_SPEED: f64 = 1.0;
const CROSSBOW_RANGE: f32 = 8.0;
const STROLL_SPEED: f64 = 0.6;
const PILLAGER_LOOK: f32 = 15.0;
const VINDICATOR_PLAYER_LOOK: f32 = 3.0;
const VINDICATOR_MOB_LOOK: f32 = 8.0;
const FULL_PROBABILITY: f32 = 1.0;
const MELEE_SPEED: f64 = 1.0;
const PLAYER: &[&str] = &["minecraft:player"];
const VILLAGERS: &str = "AbstractVillager";
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const LIVING: &str = "LivingEntity";

pub struct Pillager {
    pub inventory: SimpleContainer,
}

impl Default for Pillager {
    fn default() -> Pillager {
        Pillager { inventory: SimpleContainer::new(INVENTORY_SIZE) }
    }
}

#[derive(Default)]
pub struct Vindicator {
    pub johnny: bool,
}

pub fn save(class: &RaiderClass, put: &mut impl FnMut(&str, Tag)) {
    match class {
        RaiderClass::Pillager(pillager) => put("Inventory", pillager.inventory.save()),
        RaiderClass::Vindicator(vindicator) if vindicator.johnny => put(JOHNNY, Tag::Byte(1)),
        RaiderClass::Evoker(caster) | RaiderClass::Illusioner(caster) | RaiderClass::Iceologer(caster) => caster.save(put),
        RaiderClass::FnfIllusioner(caster, illusion) => {
            caster.save(put);
            illusion.save(put);
        }
        RaiderClass::Ravager(ravager) => ravager.save(put),
        _ => {}
    }
}

pub fn load(class: &mut RaiderClass, tag: &Compound) {
    match class {
        RaiderClass::Pillager(pillager) => pillager.inventory.load(tag.list("Inventory").unwrap_or_default()),
        RaiderClass::Vindicator(vindicator) => vindicator.johnny = tag.boolean(JOHNNY).unwrap_or(false),
        RaiderClass::Evoker(caster) | RaiderClass::Illusioner(caster) | RaiderClass::Iceologer(caster) => caster.load(tag),
        RaiderClass::FnfIllusioner(caster, illusion) => {
            caster.load(tag);
            illusion.load(tag);
        }
        RaiderClass::Ravager(ravager) => ravager.load(tag),
        RaiderClass::Witch(_) => {}
    }
}

pub fn picks_up_after_load(class: &RaiderClass) -> bool {
    matches!(class, RaiderClass::Pillager(_))
}

fn literal(name: &Component) -> Option<String> {
    let Contents::Text(text) = &name.contents else {
        return None;
    };
    let mut whole = text.clone();
    for sibling in &name.siblings {
        whole.push_str(&literal(sibling)?);
    }
    Some(whole)
}

pub fn named(entity: &mut Entity) {
    let is_johnny = entity.custom_name.as_ref().and_then(literal).is_some_and(|name| name == JOHNNY);
    if let super::super::MobKind::Raider(raider) = &mut mob_mut(&mut entity.behavior).kind
        && let RaiderClass::Vindicator(vindicator) = &mut raider.class
        && is_johnny
    {
        vindicator.johnny = true;
    }
}

fn avoid_creakings() -> Box<AvoidEntityGoal> {
    Box::new(AvoidEntityGoal::new(Threats::Creakings, CREAKING_AVOID_DISTANCE, CREAKING_AVOID_WALK, CREAKING_AVOID_SPRINT))
}

pub fn register_pillager_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(CREAKING_AVOID_PRIORITY, avoid_creakings());
    goals.add_goal(2, Box::new(HoldGroundAttackGoal::new(HOLD_GROUND_RADIUS)));
    goals.add_goal(3, Box::new(RangedCrossbowAttackGoal::new(CROSSBOW_SPEED, CROSSBOW_RANGE)));
    goals.add_goal(8, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(9, Box::new(LookAtPlayerGoal::with(PILLAGER_LOOK, FULL_PROBABILITY, false)));
    goals.add_goal(10, Box::new(LookAtMobGoal::new(PILLAGER_LOOK)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Class(VILLAGERS), false)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
}

pub fn register_vindicator_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(CREAKING_AVOID_PRIORITY, avoid_creakings());
    goals.add_goal(2, Box::new(VindicatorBreakDoorGoal::default()));
    goals.add_goal(3, Box::new(RaiderOpenDoorGoal::default()));
    goals.add_goal(4, Box::new(HoldGroundAttackGoal::new(HOLD_GROUND_RADIUS)));
    goals.add_goal(5, Box::new(MeleeAttackGoal::new(MELEE_SPEED, false)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Class(VILLAGERS), true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
    targets.add_goal(4, Box::new(JohnnyAttackGoal::new(Prey::Class(LIVING))));
    let goals = &mut mob.selectors.goals;
    goals.add_goal(8, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(9, Box::new(LookAtPlayerGoal::with(VINDICATOR_PLAYER_LOOK, FULL_PROBABILITY, false)));
    goals.add_goal(10, Box::new(LookAtMobGoal::new(VINDICATOR_MOB_LOOK)));
}

pub fn equip(entity: &mut Entity, random: &mut impl RandomSource, hazard: &Hazard) {
    let Some(raider) = super::super::state(entity).and_then(raider) else {
        return;
    };
    let pillager = matches!(raider.class, RaiderClass::Pillager(_));
    let held = match raider.class {
        RaiderClass::Pillager(_) => weapon(&gear().weapons.pillager),
        RaiderClass::Vindicator(_) if raider.raid.is_none() => weapon(&gear().weapons.vindicator),
        _ => None,
    };
    let mob = mob_mut(&mut entity.behavior);
    if let Some(stack) = held {
        mob.equipment.set(EquipmentSlot::MainHand, Some(stack));
    }
    enchant_spawned_weapon(mob, random, hazard);
    if pillager {
        enchant_pillager_crossbow(mob, random, hazard);
    }
    enchant_spawned_armor(mob, random, hazard);
}

fn enchant_pillager_crossbow(mob: &mut MobState, random: &mut impl RandomSource, hazard: &Hazard) {
    let spawn = &gear().spawn_crossbow;
    if random.next_int_bounded(spawn.one_in) != 0 {
        return;
    }
    let Some(mut held) = mob.equipment.get(EquipmentSlot::MainHand).cloned() else {
        return;
    };
    if weapon(&gear().weapons.pillager).is_none_or(|crossbow| crossbow.item != held.item) {
        return;
    }
    enchant_with_provider(&mut held, &spawn.provider, random, hazard.special());
    mob.equipment.set(EquipmentSlot::MainHand, Some(held));
}
