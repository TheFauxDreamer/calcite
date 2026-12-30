use calcite_random::RandomSource;

use super::random_pos::pos_away;
use crate::combat::{CombatTargeting, CombatView, Combatant};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::{Glimpse, Threats};
use crate::goals::tamable::TamableView;
use crate::opening::Opening;
use crate::selector::Goal;

const HORIZONTAL: i32 = 16;
const VERTICAL: i32 = 7;
const SEARCH_HEIGHT: f64 = 3.0;
const SPRINT_DISTANCE_SQR: f64 = 49.0;
const PATH_ACCURACY: i32 = 0;
const LLAMA_STRENGTH_ROLL: i32 = 5;

pub trait AvoiderView: CombatView {
    fn avoidable(&self, threats: Threats, inflate: [f64; 3]) -> Vec<Combatant>;

    fn create_path_to_point(&mut self, target: [f64; 3], accuracy: i32) -> bool;

    fn set_navigation_speed(&mut self, speed: f64);
}

pub trait LlamaWaryView: AvoiderView + TamableView {
    fn llama_strength(&self, llama: i32) -> i32;
}

pub struct AvoidEntityGoal {
    threats: Threats,
    max_dist: f32,
    walk_speed_modifier: f64,
    sprint_speed_modifier: f64,
    targeting: CombatTargeting,
    to_avoid: Option<Glimpse>,
}

impl AvoidEntityGoal {
    pub fn new(threats: Threats, max_dist: f32, walk_speed_modifier: f64, sprint_speed_modifier: f64) -> AvoidEntityGoal {
        AvoidEntityGoal {
            threats,
            max_dist,
            walk_speed_modifier,
            sprint_speed_modifier,
            targeting: CombatTargeting::new().range(f64::from(max_dist)),
            to_avoid: None,
        }
    }
}

fn distance_sqr(from: [f64; 3], to: [f64; 3]) -> f64 {
    let (x, y, z) = (from[0] - to[0], from[1] - to[1], from[2] - to[2]);
    x * x + y * y + z * z
}

fn not_creative_or_spectator(target: &Combatant) -> bool {
    !(target.player && target.creative_or_spectator)
}

impl<C: AvoiderView> Goal<C> for AvoidEntityGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let candidates = self.candidates(mob);
        self.can_use_among(mob, candidates)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn opening(&self) -> Opening {
        Opening::Shun { threats: self.threats, reach: [self.max_dist, SEARCH_HEIGHT as f32] }
    }

    fn start(&mut self, mob: &mut C) {
        mob.follow_created_path(self.walk_speed_modifier);
    }

    fn stop(&mut self, _mob: &mut C) {
        self.to_avoid = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.tick_away(mob);
    }
}

impl AvoidEntityGoal {
    pub(crate) fn candidates<C: AvoiderView>(&self, mob: &C) -> Vec<Combatant> {
        let reach = f64::from(self.max_dist);
        mob.avoidable(self.threats, [reach, SEARCH_HEIGHT, reach])
    }

    pub(crate) fn can_use_among<C: AvoiderView>(&mut self, mob: &mut C, candidates: Vec<Combatant>) -> bool {
        let origin = mob.body().position();
        let nearest = self.targeting.nearest(mob, candidates, origin, not_creative_or_spectator);
        self.to_avoid = nearest.map(|target| target.glimpse);
        let Some(to_avoid) = self.to_avoid else {
            return false;
        };
        let Some(away) = pos_away(mob, HORIZONTAL, VERTICAL, to_avoid.position) else {
            return false;
        };
        if distance_sqr(to_avoid.position, away) < distance_sqr(to_avoid.position, mob.body().position()) {
            return false;
        }
        mob.create_path_to_point(away, PATH_ACCURACY)
    }

    pub(crate) fn tick_away<C: AvoiderView>(&mut self, mob: &mut C) {
        let Some(to_avoid) = self.to_avoid else {
            return;
        };
        let position = mob.glimpse(to_avoid.id).map_or(to_avoid.position, |glimpse| glimpse.position);
        let speed = if mob.distance_to_sqr(position) < SPRINT_DISTANCE_SQR {
            self.sprint_speed_modifier
        } else {
            self.walk_speed_modifier
        };
        mob.set_navigation_speed(speed);
    }
}

pub struct WolfAvoidEntityGoal {
    avoid: AvoidEntityGoal,
}

impl WolfAvoidEntityGoal {
    pub fn new(max_dist: f32, walk_speed_modifier: f64, sprint_speed_modifier: f64) -> WolfAvoidEntityGoal {
        WolfAvoidEntityGoal { avoid: AvoidEntityGoal::new(Threats::Llamas, max_dist, walk_speed_modifier, sprint_speed_modifier) }
    }
}

impl<C: LlamaWaryView> Goal<C> for WolfAvoidEntityGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.avoid)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !self.avoid.can_use(mob) {
            return false;
        }
        let Some(llama) = self.avoid.to_avoid else {
            return false;
        };
        !mob.tame() && mob.llama_strength(llama.id) >= mob.random().next_int_bounded(LLAMA_STRENGTH_ROLL)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.avoid.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_target(None);
        self.avoid.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.avoid, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        mob.set_target(None);
        self.avoid.tick(mob);
    }
}
