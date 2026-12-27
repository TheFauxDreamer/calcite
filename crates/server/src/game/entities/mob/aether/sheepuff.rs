//! `Sheepuff`: a sheep that puffs up when it has eaten twice, and then floats down instead of falling.

use calcite_ai::{BreedGoal, EatBlockGoal, FloatGoal, FollowParentGoal, LookAtPlayerGoal, PanicGoal, RandomLookAroundGoal, RandomStrollGoal, TemptGoal};
use calcite_items::{ItemStack, Patch, Value};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::NavigationKind;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::conversion::{Shearing, Shorn};
use super::super::interact::{Held, Interacted, Interactor, Swing, sheared_by};
use super::super::navigation::Navigation;
use super::super::voice::sound_id;
use super::super::{MobState, mob_mut, state};
use super::Aether;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::{Effect, Heard};
use crate::game::play::body::Footstep;
use crate::game::sounds::PLAYERS;

pub const SHEEPUFF: &str = "aether:sheepuff";
/// How far a puffed one drops without a second thought.
pub const FALL_DISTANCE: i32 = 20;
const FOOD: &str = "aether:sheepuff_temptation_items";
const SHEARS: &str = "minecraft:shears";
const SHEAR_TOOLS: &str = "c:tools/shear";
const DYES: &str = "minecraft:dyes";
const DYE: &str = "minecraft:dye";
const SHEAR_SOUND: &str = "aether:entity.sheepuff.shear";
const LOOT: &str = "aether:entities/sheepuff";
const WOOL: u8 = 18;
const PUFFED: u8 = 19;
const COLOR_MASK: u8 = 15;
const SHEARED_BIT: u8 = 16;
const MEALS_TO_PUFF: i32 = 2;
const ATE_SECONDS: i32 = 60;
const PUFFED_DYES: i32 = 2;
const EXTRA_WOOL: i32 = 3;
const PUFFED_HOP: f64 = 1.8;
const FALL_OF_GRAVITY: f64 = -0.625;
const FALL_SPEED: f64 = -0.05;
const LOOK_DISTANCE: f32 = 6.0;
const PURPLE_ODDS: i32 = 500;
const WHITE: usize = 0;
const LIGHT_BLUE: usize = 3;
const LIME: usize = 5;
const PINK: usize = 6;
const CYAN: usize = 9;
const PURPLE: usize = 10;

#[derive(Default)]
pub struct Sheepuff {
    pub animal: Animal,
    meals: i32,
    /// The navigations of a puffed and a flat one, the one not in use kept here; `None` until its first tick ends, for
    /// the one it was made with is neither.
    navigations: Option<Spare>,
}

struct Spare {
    falling: bool,
    other: Navigation,
}

pub fn eats(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(PanicGoal::new(1.25)));
    goals.add_goal(2, Box::new(BreedGoal::new(1.0)));
    goals.add_goal(3, Box::new(TemptGoal::new(1.1, Box::new(eats), false)));
    goals.add_goal(4, Box::new(FollowParentGoal::new(1.1)));
    goals.add_goal(5, Box::new(EatBlockGoal::default()));
    goals.add_goal(6, Box::new(RandomStrollGoal::falling(1.0)));
    goals.add_goal(7, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
}

fn wool(data: &SynchedData) -> u8 {
    match data.get(WOOL) {
        EntityValue::Byte(wool) => *wool,
        _ => 0,
    }
}

pub fn color(data: &SynchedData) -> usize {
    usize::from(wool(data) & COLOR_MASK)
}

pub fn set_color(data: &mut SynchedData, color: usize) {
    let kept = wool(data) & !COLOR_MASK;
    data.set(WOOL, EntityValue::Byte(kept | color as u8 & COLOR_MASK));
}

pub fn sheared(data: &SynchedData) -> bool {
    wool(data) & SHEARED_BIT != 0
}

fn set_sheared(data: &mut SynchedData, sheared: bool) {
    let kept = wool(data) & !SHEARED_BIT;
    data.set(WOOL, EntityValue::Byte(if sheared { kept | SHEARED_BIT } else { kept }));
}

pub fn puffed(data: &SynchedData) -> bool {
    data.boolean(PUFFED)
}

fn set_puffed(data: &mut SynchedData, puffed: bool) {
    data.set(PUFFED, EntityValue::Bool(puffed));
}

/// `getRandomSheepuffColor`.
pub fn random_color(random: &mut impl RandomSource) -> usize {
    match random.next_int_bounded(100) {
        ..5 => LIGHT_BLUE,
        5..10 => CYAN,
        10..15 => LIME,
        15..18 => PINK,
        _ if random.next_int_bounded(PURPLE_ODDS) == 0 => PURPLE,
        _ => WHITE,
    }
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put("Sheared", Tag::Byte(i8::from(sheared(data))));
    put("Puffed", Tag::Byte(i8::from(puffed(data))));
    put("Color", Tag::Byte(color(data) as i8));
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    if tag.get("Sheared").is_some() {
        set_sheared(data, tag.boolean("Sheared").unwrap_or(false));
    }
    if tag.get("Puffed").is_some() {
        set_puffed(data, tag.boolean("Puffed").unwrap_or(false));
    }
    if tag.get("Color").is_some() {
        let saved = tag.int("Color").map_or(0, |color| color as i8);
        set_color(data, usize::try_from(saved).ok().filter(|&color| color <= usize::from(COLOR_MASK)).unwrap_or(WHITE));
    }
}

/// `ate`: two meals puff it up, or one grows its wool back.
pub fn ate(sheepuff: &mut Sheepuff, data: &mut SynchedData) {
    sheepuff.meals += 1;
    if !sheared(data) {
        if sheepuff.meals >= MEALS_TO_PUFF {
            set_puffed(data, true);
            sheepuff.meals = 0;
        }
    } else if sheepuff.meals == 1 {
        set_sheared(data, false);
        sheepuff.meals = 0;
    }
    if sheepuff.animal.ageable.age < 0 {
        sheepuff.animal.ageable.age_up(data, ATE_SECONDS, false);
    }
}

/// `Sheepuff.tick` after the animal's own.
pub fn tick_end(entity: &mut Entity) {
    let falling = puffed(&entity.data);
    if falling {
        super::check_slow_fall(&mut entity.body);
        let fall_speed = super::fall_speed(entity, FALL_OF_GRAVITY, FALL_SPEED);
        if entity.body.delta[1] < fall_speed {
            entity.body.delta[1] = fall_speed;
        }
    }
    let mob = mob_mut(&mut entity.behavior);
    let super::super::MobKind::Aether(Aether::Sheepuff(sheepuff)) = &mut mob.kind else {
        return;
    };
    let of = |falling: bool| Navigation::of(if falling { NavigationKind::Fall } else { NavigationKind::Ground }, &mob.living);
    match &mut sheepuff.navigations {
        Some(spare) if spare.falling == falling => {}
        Some(spare) => {
            swap_paths(&mut mob.navigation, &mut spare.other);
            spare.falling = falling;
        }
        None => {
            let mut in_use = of(falling);
            swap_paths(&mut mob.navigation, &mut in_use);
            sheepuff.navigations = Some(Spare { falling, other: of(!falling) });
        }
    }
}

/// The mob's own malus stays with it, whichever navigation it uses.
fn swap_paths(one: &mut Navigation, other: &mut Navigation) {
    std::mem::swap(&mut one.path, &mut other.path);
    std::mem::swap(&mut one.created, &mut other.created);
}

/// `jumpFromGround` after the animal's own: a puffed one bounds up.
pub fn jumped(entity: &mut Entity) {
    if puffed(&entity.data) {
        entity.body.delta[1] += PUFFED_HOP;
        entity.body.needs_sync = true;
    }
}

fn dye_of(stack: &ItemStack) -> Option<usize> {
    match stack.component(DYE) {
        Some(Value::Enum(dye)) => Some(usize::from(*dye)),
        _ => None,
    }
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let baby = state(entity)?.baby();
    if let Some(dye) = dye_of(player.held).filter(|_| in_item_tag(player.held.item, DYES) && !sheared(&entity.data)) {
        let needed = if puffed(&entity.data) { PUFFED_DYES } else { 1 };
        if color(&entity.data) == dye || player.held.count < needed {
            return None;
        }
        set_color(&mut entity.data, dye);
        return Some(Interacted { swing: Some(Swing::Passed), held: Held::ConsumedCount(needed), effects: Vec::new() });
    }
    let shears = super::super::interact::held_is(player.held, SHEARS) || in_item_tag(player.held.item, SHEAR_TOOLS);
    if !shears || sheared(&entity.data) || baby {
        return None;
    }
    let mut effects = shear(entity, PLAYERS);
    effects.push(sheared_by(entity, player));
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Worn, effects })
}

/// `Sheepuff.shear`: a puffed one goes flat and gives a wool more; a flat one is shorn.
pub fn shear(entity: &mut Entity, source: i32) -> Vec<Effect> {
    let sound = Footstep { sound: sound_id(SHEAR_SOUND).into(), volume: 1.0, pitch: 1.0, position: entity.body.position };
    let heard = Heard { sound, source, entity: true, except: None };
    if let Some(Aether::Sheepuff(sheepuff)) = super::aether_mut(entity) {
        sheepuff.meals = 0;
    }
    let puffs = puffed(&entity.data);
    if puffs {
        set_puffed(&mut entity.data, false);
    } else {
        set_sheared(&mut entity.data, true);
    }
    let count = if puffs { 2 } else { 1 } + entity.random.next_int_bounded(EXTRA_WOOL);
    let wool = calcite_data::dye_name(color(&entity.data)).and_then(|color| calcite_data::entry_id("minecraft:item", &format!("minecraft:{color}_wool")));
    let wool = wool.map(|wool| ItemStack::new(wool, count, Patch::default()));
    let shearing = wool.map(|wool| Effect::Shear(Box::new(Shearing { table: LOOT, tool: wool, shorn: Shorn::Given })));
    std::iter::once(Effect::Heard(heard)).chain(shearing).collect()
}

/// `dropFromLootTable`: its colour's own table, unless it is sheared.
pub fn death_table(entity: &Entity) -> Option<String> {
    let color = calcite_data::dye_name(color(&entity.data)).filter(|_| !sheared(&entity.data))?;
    Some(format!("{LOOT}/{color}"))
}
