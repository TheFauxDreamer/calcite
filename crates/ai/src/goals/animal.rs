use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::AnimalView;
use crate::opening::{Fact, Opening};
use crate::selector::{Goal, adjusted_tick_delay};
use crate::targeting::Targeting;

const PARENT_SCAN: [f64; 3] = [8.0, 4.0, 8.0];
const TOO_CLOSE_SQR: f64 = 9.0;
const TOO_FAR_SQR: f64 = 256.0;
const RECALCULATE_TICKS: i32 = 10;
const PARTNER_RANGE: f64 = 8.0;
const LOVE_TICKS: i32 = 60;
const PARTNER_LOOK_SPEED: f32 = 10.0;

pub struct FollowParentGoal {
    parent: Option<i32>,
    speed_modifier: f64,
    time_to_recalc_path: i32,
}

impl FollowParentGoal {
    pub fn new(speed_modifier: f64) -> FollowParentGoal {
        FollowParentGoal {
            parent: None,
            speed_modifier,
            time_to_recalc_path: 0,
        }
    }
}

impl<C: AnimalView> Goal<C> for FollowParentGoal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.age() >= 0 {
            return false;
        }
        let mut closest = None;
        let mut closest_distance = f64::MAX;
        for id in mob.same_kind_nearby(PARENT_SCAN) {
            let Some(parent) = mob.animal(id) else {
                continue;
            };
            if parent.age >= 0 {
                let distance = mob.distance_to_sqr(parent.glimpse.position);
                if distance <= closest_distance || distance.is_nan() {
                    closest_distance = distance;
                    closest = Some(id);
                }
            }
        }
        if closest.is_none() || closest_distance < TOO_CLOSE_SQR {
            return false;
        }
        self.parent = closest;
        true
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Young)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        if mob.age() >= 0 {
            return false;
        }
        let Some(parent) = self.parent.and_then(|id| mob.glimpse(id)).filter(|parent| parent.alive) else {
            return false;
        };
        let distance = mob.distance_to_sqr(parent.position);
        (TOO_CLOSE_SQR..=TOO_FAR_SQR).contains(&distance) || distance.is_nan()
    }

    fn start(&mut self, _mob: &mut C) {
        self.time_to_recalc_path = 0;
    }

    fn stop(&mut self, _mob: &mut C) {
        self.parent = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.time_to_recalc_path -= 1;
        if self.time_to_recalc_path <= 0 {
            self.time_to_recalc_path = adjusted_tick_delay(false, RECALCULATE_TICKS);
            if let Some(parent) = self.parent {
                mob.move_to_entity(parent, self.speed_modifier);
            }
        }
    }
}

pub struct BreedGoal {
    partner: Option<i32>,
    love_time: i32,
    speed_modifier: f64,
}

impl BreedGoal {
    pub fn new(speed_modifier: f64) -> BreedGoal {
        BreedGoal {
            partner: None,
            love_time: 0,
            speed_modifier,
        }
    }

    pub fn partner(&self) -> Option<i32> {
        self.partner
    }

    fn free_partner<C: AnimalView>(mob: &mut C) -> Option<i32> {
        let targeting = Targeting::non_combat().range(PARTNER_RANGE).ignore_line_of_sight();
        let inflate = [PARTNER_RANGE; 3];
        let mut nearest = f64::MAX;
        let mut partner = None;
        for id in mob.same_kind_nearby(inflate) {
            let Some(candidate) = mob.animal(id) else {
                continue;
            };
            if !targeting.test(mob, &candidate.glimpse, candidate.seen_by_anyone, candidate.visibility) {
                continue;
            }
            let distance = mob.distance_to_sqr(candidate.glimpse.position);
            if mob.can_mate(id) && !candidate.panicking && distance < nearest {
                partner = Some(id);
                nearest = distance;
            }
        }
        partner
    }
}

impl<C: AnimalView> Goal<C> for BreedGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.in_love() {
            return false;
        }
        self.partner = BreedGoal::free_partner(mob);
        self.partner.is_some()
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::InLove)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.partner
            .and_then(|id| mob.animal(id))
            .is_some_and(|partner| partner.glimpse.alive && partner.in_love && self.love_time < LOVE_TICKS && !partner.panicking)
    }

    fn stop(&mut self, _mob: &mut C) {
        self.partner = None;
        self.love_time = 0;
    }

    fn tick(&mut self, mob: &mut C) {
        let Some(partner) = self.partner.and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let (body, controls) = mob.parts();
        let angle = body.max_head_x_rot() as f32;
        let wanted = [partner.position[0], partner.eye_y, partner.position[2]];
        controls.look.set_look_at_with(wanted, PARTNER_LOOK_SPEED, angle);
        mob.move_to_entity(partner.id, self.speed_modifier);
        self.love_time += 1;
        if self.love_time >= adjusted_tick_delay(false, LOVE_TICKS) && mob.distance_to_sqr(partner.position) < TOO_CLOSE_SQR {
            mob.breed(partner.id);
        }
    }
}
