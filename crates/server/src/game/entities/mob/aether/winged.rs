//! `WingedAnimal`: the phyg and the flying cow, which glide down instead of falling.

use calcite_ai::{BreedGoal, FloatGoal, FollowParentGoal, LookAtPlayerGoal, PanicGoal, RandomLookAroundGoal, RandomStrollGoal, TemptGoal};
use calcite_pathfinding::NavigationKind;

use super::super::ageable::{Animal, in_item_tag};
use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use super::super::{MobState, no_ai, state};
use super::mount::{self, Mount};
use crate::game::entities::entity::Entity;
use crate::physics::Dimensions;

pub const PHYG: &str = "aether:phyg";
pub const FLYING_COW: &str = "aether:flying_cow";
pub const FALL_DISTANCE: i32 = 14;
const PHYG_FOOD: &str = "aether:phyg_temptation_items";
const COW_FOOD: &str = "aether:flying_cow_temptation_items";
/// A baby cow's size as the mod has it: half a cow, with eyes of its own.
const COW_BABY: Dimensions = Dimensions { width: 0.45, height: 0.7, eye_height: 0.665 };
/// Half of where a rider sits on a cow.
pub const COW_BABY_SEAT: f32 = 0.684_375;
pub const COW_STEERING: f32 = 0.75;
pub const COW_VOLUME: f32 = 0.4;
const LOOK_DISTANCE: f32 = 6.0;
const FALL_OF_GRAVITY: f64 = -1.25;
const FALL_SPEED: f64 = -0.1;
const LOOSE_AIR_SPEED: f32 = 0.24;
const AIR_FRICTION: f32 = 0.91;

#[derive(Default)]
pub struct Winged {
    pub animal: Animal,
    pub mount: Mount,
}

pub fn phyg_eats(item: u32) -> bool {
    in_item_tag(item, PHYG_FOOD)
}

pub fn cow_eats(item: u32) -> bool {
    in_item_tag(item, COW_FOOD)
}

/// The two animals' goals: the same ones, at their own speeds and priorities.
struct Habits {
    panic: f64,
    breed: i32,
    tempt: f64,
    follow: f64,
    eats: fn(u32) -> bool,
}

const PHYG_HABITS: Habits = Habits { panic: 1.25, breed: 3, tempt: 1.2, follow: 1.1, eats: phyg_eats };
const COW_HABITS: Habits = Habits { panic: 2.0, breed: 2, tempt: 1.25, follow: 1.25, eats: cow_eats };

pub fn constructed(mob: &mut MobState, cow: bool) {
    let habits = if cow { &COW_HABITS } else { &PHYG_HABITS };
    mob.navigation = Navigation::of(NavigationKind::Fall, &mob.living);
    mob.navigation.path.set_can_float(true);
    let (goals, first, eats) = (&mut mob.selectors.goals, habits.breed, habits.eats);
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(PanicGoal::new(habits.panic)));
    goals.add_goal(first, Box::new(BreedGoal::new(1.0)));
    goals.add_goal(first + 1, Box::new(TemptGoal::new(habits.tempt, Box::new(eats), false)));
    goals.add_goal(first + 2, Box::new(FollowParentGoal::new(habits.follow)));
    goals.add_goal(first + 3, Box::new(RandomStrollGoal::falling(1.0)));
    goals.add_goal(first + 4, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(first + 5, Box::new(RandomLookAroundGoal::default()));
}

pub fn cow_dimensions(adult: Dimensions, baby: bool) -> Dimensions {
    if baby { COW_BABY } else { adult }
}

pub fn voice(name: &str, voice: Voice) -> Option<u32> {
    let sound = match voice {
        Voice::Ambient => "ambient",
        Voice::Hurt => "hurt",
        Voice::Death => "death",
        Voice::Step => "step",
        Voice::Eat => return None,
    };
    Some(sound_id(&format!("aether:entity.{name}.{sound}")))
}

/// `WingedAnimal.tick` after the animal's own: it sinks no faster than a tenth of a block a tick.
pub fn tick_end(entity: &mut Entity) {
    sink(entity, FALL_SPEED);
}

/// Sinks no faster than the limit, unless its rider crouched.
pub fn sink(entity: &mut Entity, limit: f64) {
    let fall_speed = super::fall_speed(entity, FALL_OF_GRAVITY, limit);
    if entity.body.delta[1] < fall_speed && !mount::player_crouched(&entity.data) {
        entity.body.delta[1] = fall_speed;
        entity.body.needs_sync = true;
        mount::set_on_ground(&mut entity.data, false);
    }
}

/// `WingedAnimal.getFlyingSpeed`: a loose one keeps its pace in the air.
pub fn air_speed(entity: &Entity) -> f32 {
    if !no_ai(&entity.data) && !entity.body.on_ground && entity.passengers.is_empty() {
        let friction = f64::from(AIR_FRICTION).powi(3) as f32;
        return state(entity).map_or(0.0, |mob| mob.living.speed) * (LOOSE_AIR_SPEED / friction);
    }
    mount::air_speed(entity)
}
