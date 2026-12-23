use calcite_random::LegacyRandom;

use crate::brain::behavior::{Behavior, BrainView, DoNothing, OneShot};
use crate::brain::behaviors::{Lookable, SetEntityLookTarget};
use crate::brain::gate::GateBehavior;
use crate::brain::memory::{EntityRef, Memory};
use crate::brain::view::{Category, Seer, is_visible};

use super::view::VillagerView;

const BREEDING_FOOD_THRESHOLD: i32 = 12;
const EXCESS_FOOD: i32 = 24;
const LOOK_DISTANCE: f32 = 8.0;
const THROW_KEEP: i32 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocialKinds {
    pub villager: u32,
    pub player: u32,
    pub cat: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldSeen {
    pub main: Option<u32>,
    pub off: Option<u32>,
    pub selected: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub item: u32,
    pub count: i32,
    pub max_stack: i32,
    pub nutrition: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferFace<S> {
    pub cost_a: u32,
    pub cost_b: Option<u32>,
    pub out_of_stock: bool,
    pub result: S,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pantry {
    pub food_level: i32,
    pub age: i32,
    pub sleeping: bool,
    pub stacks: Vec<Option<Stack>>,
}

pub trait SocialView: VillagerView {
    type Shown: Clone;

    fn social_kinds(&self) -> SocialKinds;

    fn entity_random(&mut self) -> &mut LegacyRandom;

    fn alive(&self) -> bool;

    fn pantry(&self, villager: i32) -> Option<Pantry>;

    fn set_food_level(&mut self, villager: i32, level: i32);

    fn remove_items(&mut self, villager: i32, slot: usize, count: i32);

    fn requested_items(&self, profession: u32) -> Vec<u32>;

    fn wheat(&self) -> u32;

    fn throw_from_slot(&mut self, slot: usize, count: i32, target: [f64; 3]);

    fn gossip_with(&mut self, other: i32, time: i64);

    fn breed(&mut self, partner: i32, bed: [i32; 3]) -> bool;

    fn path_reaches(&mut self, target: [i32; 3], accuracy: i32) -> bool;

    fn is_village(&self, block: [i32; 3]) -> bool;

    fn land_random_pos(&mut self, horizontal: i32, vertical: i32) -> Option<[f64; 3]>;

    fn trading_player(&self) -> Option<i32>;

    fn touching_water(&self) -> bool;

    fn hurt_recently(&self) -> bool;

    fn held_by(&self, player: i32) -> HeldSeen;

    fn offers(&mut self) -> Option<Vec<OfferFace<Self::Shown>>>;

    fn hold_in_main_hand(&mut self, shown: Option<&Self::Shown>, drop_chance: f32);

    fn hero(&self, player: i32) -> bool;

    fn profession_key(&self, profession: u32) -> Option<String>;

    /// A gift table a mod adds to `GiveGiftToHero`'s map for its profession (Friends & Foes' beekeeper).
    fn mod_gift_table(&self, _profession: &str) -> Option<String> {
        None
    }

    fn throw_gift(&mut self, table: &str, target: [f64; 3]);

    fn bell_at(&self, pos: [i32; 3]) -> bool;

    fn ring_bell(&mut self, pos: [i32; 3]);

    fn raid_at(&self, block: [i32; 3]) -> bool;
}

pub fn food_points(pantry: &Pantry) -> i32 {
    pantry.stacks.iter().flatten().filter_map(|stack| stack.nutrition.map(|nutrition| stack.count * nutrition)).sum()
}

pub fn can_breed<C: SocialView>(mob: &C, villager: i32) -> bool {
    mob.pantry(villager)
        .is_some_and(|pantry| pantry.food_level + food_points(&pantry) >= BREEDING_FOOD_THRESHOLD && !pantry.sleeping && pantry.age == 0)
}

pub fn has_excess_food(pantry: &Pantry) -> bool {
    food_points(pantry) >= EXCESS_FOOD
}

pub fn wants_more_food(pantry: &Pantry) -> bool {
    food_points(pantry) < BREEDING_FOOD_THRESHOLD
}

pub fn eat_and_digest_food<C: SocialView>(mob: &mut C, villager: i32) {
    let Some(pantry) = mob.pantry(villager) else {
        return;
    };
    let mut food = pantry.food_level;
    if food < BREEDING_FOOD_THRESHOLD {
        for (slot, stack) in pantry.stacks.iter().enumerate() {
            let Some(Stack { count, nutrition: Some(nutrition), .. }) = *stack else {
                continue;
            };
            let mut eaten = 0;
            while eaten < count && food < BREEDING_FOOD_THRESHOLD {
                food += nutrition;
                eaten += 1;
            }
            mob.remove_items(villager, slot, eaten);
            if food >= BREEDING_FOOD_THRESHOLD {
                break;
            }
        }
    }
    mob.set_food_level(villager, food - BREEDING_FOOD_THRESHOLD);
}

pub fn throw_half_stack<C: SocialView>(mob: &mut C, wanted: impl Fn(&Stack) -> bool, target: [f64; 3]) {
    let Some(pantry) = mob.pantry(mob.me()) else {
        return;
    };
    let thrown = pantry.stacks.iter().enumerate().find_map(|(slot, stack)| {
        let stack = stack.as_ref().filter(|stack| stack.count > 0 && wanted(stack))?;
        if stack.count > stack.max_stack / 2 {
            Some((slot, stack.count / 2))
        } else if stack.count > THROW_KEEP {
            Some((slot, stack.count - THROW_KEEP))
        } else {
            None
        }
    });
    if let Some((slot, count)) = thrown.filter(|&(_, count)| count > 0) {
        mob.throw_from_slot(slot, count, target);
    }
}

pub fn remembered<C: BrainView>(mob: &C, memory: Memory<EntityRef>) -> Option<i32> {
    mob.memories().get(memory).map(|target| target.0)
}

pub fn target_is_valid<C: Seer>(mob: &mut C, memory: Memory<EntityRef>, kind: u32) -> bool {
    let Some(id) = remembered(mob, memory) else {
        return false;
    };
    mob.living(id).is_some_and(|living| living.kind == kind && living.glimpse.alive) && is_visible(mob, id)
}

pub struct LookChoices {
    pub targets: Vec<(Lookable, i32)>,
    pub idle: i32,
    pub distance: f32,
}

pub fn full_look_choices(kinds: SocialKinds) -> LookChoices {
    let categories = [Category::Creature, Category::WaterCreature, Category::Axolotls, Category::UndergroundWaterCreature, Category::WaterAmbient, Category::Monster];
    let mut targets = vec![(Lookable::Kind(kinds.cat), 8), (Lookable::Kind(kinds.villager), 2), (Lookable::Kind(kinds.player), 2)];
    targets.extend(categories.into_iter().map(|category| (Lookable::Category(category), 1)));
    LookChoices { targets, idle: 2, distance: LOOK_DISTANCE }
}

pub fn minimal_look_choices(kinds: SocialKinds) -> LookChoices {
    LookChoices { targets: vec![(Lookable::Kind(kinds.villager), 2), (Lookable::Kind(kinds.player), 2)], idle: 8, distance: LOOK_DISTANCE }
}

fn looks<C: Seer + 'static>(choices: LookChoices) -> GateBehavior<dyn Behavior<C>> {
    let mut gated: Vec<(Box<dyn Behavior<C>>, i32)> = choices
        .targets
        .into_iter()
        .map(|(lookable, weight)| (Box::new(OneShot::new(SetEntityLookTarget::new(lookable, choices.distance))) as Box<dyn Behavior<C>>, weight))
        .collect();
    gated.push((Box::new(DoNothing::new(30, 60)), choices.idle));
    GateBehavior::run_one(&[], gated)
}

pub fn full_look<C: Seer + 'static>(kinds: SocialKinds) -> GateBehavior<dyn Behavior<C>> {
    looks(full_look_choices(kinds))
}

pub fn minimal_look<C: Seer + 'static>(kinds: SocialKinds) -> GateBehavior<dyn Behavior<C>> {
    looks(minimal_look_choices(kinds))
}
