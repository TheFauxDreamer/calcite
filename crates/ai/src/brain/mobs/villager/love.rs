use calcite_random::RandomSource;

use crate::brain::behavior::{Conditions, Task};
use crate::brain::behaviors::{entity_tracker, lock_gaze_and_walk_to_each_other, look_at_entity, set_walk_and_look_target_memories};
use crate::brain::keys::{BREED_TARGET, INTERACTION_TARGET, NEAREST_VISIBLE_PLAYER};
use crate::brain::kinds::MemoryKind;
use crate::brain::memory::{EntityRef, GlobalPos, MemoryStatus};

use super::social::{SocialView, can_breed, eat_and_digest_food, remembered, target_is_valid};
use super::view::PoiKinds;

const LOVE_TIME: i32 = 350;
const BIRTH_MIN: i32 = 275;
const BIRTH_SPREAD: i32 = 50;
const LOVE_EVENT: u8 = 18;
const HAPPY_EVENT: u8 = 12;
const ANGRY_EVENT: u8 = 13;
const HEART_CHANCE: i32 = 35;
const LOVE_DISTANCE_SQR: f64 = 5.0;
const LOVE_SPEED: f32 = 0.5;
const LOVE_CLOSE_ENOUGH: i32 = 2;
const BED_RANGE: i32 = 48;
const FIRST_GIFT_DELAY: i32 = 600;
const GIFT_DELAY_SPREAD: i32 = 6001;
const GIFT_DISTANCE: f64 = 5.0;
const HEAD_TURN_TICKS: i64 = 20;
const GIFT_SPEED: f32 = 0.5;
const GIFT_CLOSE_ENOUGH: i32 = 5;
const GIFT_TABLES: &str = "minecraft:gameplay/hero_of_the_village/";
const GIFTED_PROFESSIONS: [&str; 13] =
    ["armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith", "weaponsmith"];

pub const VILLAGER_LOVE_TIME: (i32, i32) = (LOVE_TIME, LOVE_TIME);
pub const GIFT_TIMEOUT: (i32, i32) = (100, 100);

const LOVE: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::BreedTarget, MemoryStatus::ValuePresent), (MemoryKind::VisibleMobs, MemoryStatus::ValuePresent)];

pub struct VillagerMakeLove {
    home: PoiKinds,
    birth: i64,
}

impl VillagerMakeLove {
    pub fn new(home: u16) -> VillagerMakeLove {
        VillagerMakeLove { home: PoiKinds(vec![home]), birth: 0 }
    }

    fn breeding_possible<C: SocialView>(mob: &mut C) -> bool {
        let villager = mob.social_kinds().villager;
        let Some(partner) = remembered(mob, BREED_TARGET).filter(|&partner| mob.living(partner).is_some_and(|living| living.kind == villager)) else {
            return false;
        };
        target_is_valid(mob, BREED_TARGET, villager) && can_breed(mob, mob.me()) && can_breed(mob, partner)
    }

    fn take_vacant_bed<C: SocialView>(&self, mob: &mut C) -> Option<[i32; 3]> {
        let center = mob.block_position();
        let beds = mob.pois_with_space(&self.home, center, BED_RANGE);
        let (bed, _) = beds.into_iter().find(|&(pos, kind)| {
            let range = mob.poi_valid_range(kind);
            mob.path_reaches(pos, range)
        })?;
        mob.take_poi(&self.home, bed);
        Some(bed)
    }

    fn try_to_give_birth<C: SocialView>(&self, mob: &mut C, partner: i32) {
        let me = mob.me();
        let Some(bed) = self.take_vacant_bed(mob) else {
            mob.entity_event(partner, ANGRY_EVENT);
            mob.entity_event(me, ANGRY_EVENT);
            return;
        };
        if !mob.breed(partner, bed) {
            let at = GlobalPos { dimension: mob.dimension(), pos: bed };
            mob.release_poi(&at);
            mob.note_poi_update(bed);
        }
    }
}

impl<C: SocialView> Task<C> for VillagerMakeLove {
    fn entry_condition(&self) -> &Conditions {
        &LOVE
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        VillagerMakeLove::breeding_possible(mob)
    }

    fn can_still_use(&mut self, mob: &mut C, time: i64) -> bool {
        time <= self.birth && VillagerMakeLove::breeding_possible(mob)
    }

    fn start(&mut self, mob: &mut C, time: i64) {
        let partner = remembered(mob, BREED_TARGET).expect("the entry condition holds a breed target");
        lock_gaze_and_walk_to_each_other(mob, partner, LOVE_SPEED, LOVE_CLOSE_ENOUGH);
        let me = mob.me();
        mob.entity_event(partner, LOVE_EVENT);
        mob.entity_event(me, LOVE_EVENT);
        let duration = BIRTH_MIN + mob.entity_random().next_int_bounded(BIRTH_SPREAD);
        self.birth = time + i64::from(duration);
    }

    fn tick(&mut self, mob: &mut C, time: i64) {
        let Some(partner) = remembered(mob, BREED_TARGET) else {
            return;
        };
        let close = mob.living(partner).is_some_and(|living| living.glimpse.distance_to_sqr(mob.position()) <= LOVE_DISTANCE_SQR);
        if !close {
            return;
        }
        lock_gaze_and_walk_to_each_other(mob, partner, LOVE_SPEED, LOVE_CLOSE_ENOUGH);
        let me = mob.me();
        if time >= self.birth {
            eat_and_digest_food(mob, me);
            eat_and_digest_food(mob, partner);
            self.try_to_give_birth(mob, partner);
        } else if mob.entity_random().next_int_bounded(HEART_CHANCE) == 0 {
            mob.entity_event(partner, HAPPY_EVENT);
            mob.entity_event(me, HAPPY_EVENT);
        }
    }

    fn stop(&mut self, mob: &mut C, _time: i64) {
        mob.memories_mut().erase(MemoryKind::BreedTarget);
    }
}

const GIFT: [(MemoryKind, MemoryStatus); 4] = [
    (MemoryKind::WalkTarget, MemoryStatus::Registered),
    (MemoryKind::LookTarget, MemoryStatus::Registered),
    (MemoryKind::InteractionTarget, MemoryStatus::Registered),
    (MemoryKind::NearestVisiblePlayer, MemoryStatus::ValuePresent),
];

pub struct GiveGiftToHero {
    time_until_next_gift: i32,
    gift_given: bool,
    started: i64,
}

impl Default for GiveGiftToHero {
    fn default() -> GiveGiftToHero {
        GiveGiftToHero { time_until_next_gift: FIRST_GIFT_DELAY, gift_given: false, started: 0 }
    }
}

fn nearest_hero<C: SocialView>(mob: &C) -> Option<i32> {
    mob.memories().get(NEAREST_VISIBLE_PLAYER).map(|player| player.0).filter(|&player| mob.hero(player))
}

fn gift_table<C: SocialView>(mob: &C) -> String {
    if mob.baby() {
        return format!("{GIFT_TABLES}baby_gift");
    }
    let key = mob.profession_key(mob.facts().profession);
    let gifted = key.as_deref().and_then(|key| key.strip_prefix("minecraft:")).filter(|name| GIFTED_PROFESSIONS.contains(name));
    match gifted {
        Some(name) => format!("{GIFT_TABLES}{name}_gift"),
        None => key.as_deref().and_then(|key| mob.mod_gift_table(key)).unwrap_or_else(|| format!("{GIFT_TABLES}unemployed_gift")),
    }
}

fn within_throwing_distance<C: SocialView>(mob: &C, player: i32) -> bool {
    let Some(at) = mob.living(player).map(|living| living.glimpse.position.map(|axis| axis.floor() as i32)) else {
        return false;
    };
    let me = mob.block_position();
    let distance: f64 = (0..3).map(|axis| f64::from(me[axis] - at[axis]).powi(2)).sum();
    distance < GIFT_DISTANCE * GIFT_DISTANCE
}

impl<C: SocialView> Task<C> for GiveGiftToHero {
    fn entry_condition(&self) -> &Conditions {
        &GIFT
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        if nearest_hero(mob).is_none() {
            return false;
        }
        if self.time_until_next_gift > 0 {
            self.time_until_next_gift -= 1;
            return false;
        }
        true
    }

    fn start(&mut self, mob: &mut C, time: i64) {
        self.gift_given = false;
        self.started = time;
        let player = nearest_hero(mob).expect("a hero was visible on start");
        mob.memories_mut().set(INTERACTION_TARGET, EntityRef(player));
        let me = mob.me();
        look_at_entity(mob, me, player);
    }

    fn can_still_use(&mut self, mob: &mut C, _time: i64) -> bool {
        nearest_hero(mob).is_some() && !self.gift_given
    }

    fn tick(&mut self, mob: &mut C, time: i64) {
        let Some(player) = nearest_hero(mob) else {
            return;
        };
        let me = mob.me();
        look_at_entity(mob, me, player);
        if !within_throwing_distance(mob, player) {
            set_walk_and_look_target_memories(mob, me, entity_tracker(player, true), GIFT_SPEED, GIFT_CLOSE_ENOUGH);
            return;
        }
        if time - self.started > HEAD_TURN_TICKS {
            let table = gift_table(mob);
            if let Some(at) = mob.living(player).map(|living| living.glimpse.position) {
                mob.throw_gift(&table, at);
            }
            self.gift_given = true;
        }
    }

    fn stop(&mut self, mob: &mut C, _time: i64) {
        self.time_until_next_gift = FIRST_GIFT_DELAY + mob.level_random().next_int_bounded(GIFT_DELAY_SPREAD);
        mob.memories_mut().erase(MemoryKind::InteractionTarget);
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        mob.memories_mut().erase(MemoryKind::LookTarget);
    }
}
