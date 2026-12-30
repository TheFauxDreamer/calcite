use calcite_random::RandomSource;

use crate::combat::{CombatTargeting, CombatView, Combatant, Prey, can_attack};
use crate::goals::tamable::TamableView;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::goals::random_pos::within_home;
use crate::opening::{Bystander, Fact, Opening};
use crate::selector::{Goal, reduced_tick_delay};
use crate::targeting::eye_origin;

const UNSEEN_MEMORY_TICKS: i32 = 60;
const HURT_BY_UNSEEN_MEMORY_TICKS: i32 = 300;
const DEFAULT_RANDOM_INTERVAL: i32 = 10;
const ALERT_RANGE_Y: f64 = 10.0;

pub(crate) struct Tracking {
    must_see: bool,
    unseen_ticks: i32,
    unseen_memory_ticks: i32,
    target_mob: Option<i32>,
    follow_scale: f64,
}

impl Tracking {
    pub(crate) fn new(must_see: bool) -> Tracking {
        Tracking {
            must_see,
            unseen_ticks: 0,
            unseen_memory_ticks: UNSEEN_MEMORY_TICKS,
            target_mob: None,
            follow_scale: 1.0,
        }
    }

    pub(crate) fn can_continue_to_use<C: CombatView>(&mut self, mob: &mut C) -> bool {
        let Some(id) = mob.target().or(self.target_mob) else {
            return false;
        };
        let Some(target) = mob.combatant(id) else {
            return false;
        };
        if !can_attack(mob, &target) || mob.same_team(id) {
            return false;
        }
        let within = self.follow_distance(mob);
        if mob.distance_to_sqr(target.glimpse.position) > within * within {
            return false;
        }
        if self.must_see {
            if mob.has_line_of_sight(&target.glimpse) {
                self.unseen_ticks = 0;
            } else {
                self.unseen_ticks += 1;
                if self.unseen_ticks > reduced_tick_delay(self.unseen_memory_ticks) {
                    return false;
                }
            }
        }
        mob.set_target(Some(id));
        true
    }

    pub(crate) fn follow_distance<C: CombatView>(&self, mob: &C) -> f64 {
        mob.follow_range() * self.follow_scale
    }

    pub(crate) fn start(&mut self) {
        self.unseen_ticks = 0;
    }

    pub(crate) fn stop<C: CombatView>(&mut self, mob: &mut C) {
        mob.set_target(None);
        self.target_mob = None;
    }

    pub(crate) fn can_attack<C: CombatView>(&self, mob: &mut C, target: &Combatant, conditions: CombatTargeting) -> bool {
        conditions.test(mob, target, |_| true) && within_home(mob, target.block())
    }
}

pub type Selector = fn(&Combatant) -> bool;

pub struct NearestAttackableTargetGoal {
    pub(crate) tracking: Tracking,
    prey: Prey,
    random_interval: i32,
    selector: Option<Selector>,
    angry_only: bool,
    in_water_by_day: bool,
    beyond_sqr: Option<f64>,
    spared: Option<&'static str>,
    height_reach: Option<f64>,
    through_walls: bool,
    range: f64,
    pub(crate) target: Option<i32>,
}

impl NearestAttackableTargetGoal {
    pub fn new(prey: Prey, must_see: bool) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal::with(prey, DEFAULT_RANDOM_INTERVAL, must_see, None)
    }

    pub fn with(prey: Prey, random_interval: i32, must_see: bool, selector: Option<Selector>) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal {
            tracking: Tracking::new(must_see),
            prey,
            random_interval: reduced_tick_delay(random_interval),
            selector,
            angry_only: false,
            in_water_by_day: false,
            beyond_sqr: None,
            spared: None,
            height_reach: None,
            through_walls: false,
            range: 0.0,
            target: None,
        }
    }

    pub fn farther_than(self, distance_sqr: f64) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal { beyond_sqr: Some(distance_sqr), ..self }
    }

    pub fn follow_scaled(mut self, scale: f64) -> NearestAttackableTargetGoal {
        self.tracking.follow_scale = scale;
        self
    }

    pub fn in_water_by_day(self) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal { in_water_by_day: true, ..self }
    }

    pub fn sparing(self, class: &'static str) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal { spared: Some(class), ..self }
    }

    pub fn remembering_unseen(mut self, ticks: i32) -> NearestAttackableTargetGoal {
        self.tracking.unseen_memory_ticks = ticks;
        self
    }

    pub fn within_height(self, reach: f64) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal { height_reach: Some(reach), ..self }
    }

    /// Whether it finds those it can't see, though it may forget them again.
    pub fn through_walls(self) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal { through_walls: true, ..self }
    }

    pub fn angry(prey: Prey, random_interval: i32, must_see: bool) -> NearestAttackableTargetGoal {
        NearestAttackableTargetGoal {
            angry_only: true,
            ..NearestAttackableTargetGoal::with(prey, random_interval, must_see, None)
        }
    }

    pub(crate) fn find_target<C: CombatView>(&mut self, mob: &mut C) {
        let range = self.tracking.follow_distance(mob);
        self.range = range;
        let conditions = CombatTargeting { check_line_of_sight: !self.through_walls, ..CombatTargeting::new().range(range) };
        let candidates = match self.prey {
            Prey::Players => mob.players().iter().map(Combatant::of_player).collect(),
            Prey::Kinds(kinds) => mob.combatants_of(kinds, range),
            Prey::Class(class) => mob.combatants_of_class(class, range),
            Prey::LivingExcept(tag) => mob.attackable_living_except(tag, range),
            Prey::Mod(prey) => mob.mod_combatants(prey, range),
        };
        let candidates = match self.angry_only {
            true => candidates.into_iter().filter(|target| mob.angry_at(target)).collect(),
            false => candidates,
        };
        let candidates = match self.in_water_by_day && mob.bright_outside() {
            true => candidates.into_iter().filter(|target| target.in_water).collect(),
            false => candidates,
        };
        let candidates = match self.beyond_sqr {
            Some(limit) => candidates.into_iter().filter(|target| mob.distance_to_sqr(target.glimpse.position) > limit).collect(),
            None => candidates,
        };
        let candidates = match self.spared {
            Some(class) => candidates.into_iter().filter(|target| !mob.entity_is(target.glimpse.id, class)).collect(),
            None => candidates,
        };
        let candidates = match self.height_reach {
            Some(reach) => {
                let y = mob.body().position()[1];
                candidates.into_iter().filter(|target| (target.glimpse.position[1] - y).abs() <= reach).collect()
            }
            None => candidates,
        };
        let selector = self.selector;
        let origin = eye_origin(mob);
        self.target = conditions
            .nearest(mob, candidates, origin, |target| selector.is_none_or(|selector| selector(target)))
            .map(|target| target.glimpse.id);
    }
}

impl<C: CombatView> Goal<C> for NearestAttackableTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if self.random_interval > 0 && mob.random().next_int_bounded(self.random_interval) != 0 {
            return false;
        }
        self.find_target(mob);
        self.target.is_some()
    }

    fn opening(&self) -> Opening {
        Opening::roll(self.random_interval)
    }

    fn misses(&self, around: &dyn Bystander) -> bool {
        let range = around.follow_range() * self.tracking.follow_scale;
        range > 0.0 && !around.prey_within(self.prey, range)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.tracking.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_target(self.target);
        self.tracking.start();
    }

    fn stop(&mut self, mob: &mut C) {
        self.tracking.stop(mob);
    }
}

pub struct NonTameRandomTargetGoal {
    nearest: NearestAttackableTargetGoal,
}

impl NonTameRandomTargetGoal {
    pub fn new(prey: Prey, must_see: bool, selector: Option<Selector>, follow_range: f64) -> NonTameRandomTargetGoal {
        let nearest = NearestAttackableTargetGoal::with(prey, DEFAULT_RANDOM_INTERVAL, must_see, selector);
        NonTameRandomTargetGoal { nearest: NearestAttackableTargetGoal { range: follow_range, ..nearest } }
    }
}

impl<C: TamableView> Goal<C> for NonTameRandomTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.tame() && self.nearest.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        let Some(target) = self.nearest.target.and_then(|id| mob.combatant(id)) else {
            return false;
        };
        let selector = self.nearest.selector;
        CombatTargeting::new().range(self.nearest.range).test(mob, &target, |target| selector.is_none_or(|selector| selector(target)))
    }

    fn start(&mut self, mob: &mut C) {
        Goal::<C>::start(&mut self.nearest, mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.nearest, mob);
    }
}

pub struct HurtByTargetGoal {
    tracking: Tracking,
    timestamp: i32,
    alert: Option<&'static [&'static str]>,
    ignored_damage: &'static [&'static str],
}

impl HurtByTargetGoal {
    pub fn new() -> HurtByTargetGoal {
        HurtByTargetGoal {
            tracking: Tracking::new(true),
            timestamp: 0,
            alert: None,
            ignored_damage: &[],
        }
    }

    pub fn ignoring_damage_from(self, classes: &'static [&'static str]) -> HurtByTargetGoal {
        HurtByTargetGoal { ignored_damage: classes, ..self }
    }

    pub fn alerting_others(ignored: &'static [&'static str]) -> HurtByTargetGoal {
        HurtByTargetGoal {
            alert: Some(ignored),
            ..HurtByTargetGoal::new()
        }
    }
}

impl HurtByTargetGoal {
    pub(crate) fn alert_others<C: CombatView>(mob: &mut C, ignored: &'static [&'static str]) {
        let Some((id, _)) = mob.last_hurt_by_mob() else {
            return;
        };
        let within = mob.follow_range();
        let [x, y, z] = mob.body().position();
        let area = [x - within, y - ALERT_RANGE_Y, z - within, x + 1.0 + within, y + 1.0 + ALERT_RANGE_Y, z + 1.0 + within];
        mob.alert_others(id, area, ignored);
    }
}

impl Default for HurtByTargetGoal {
    fn default() -> HurtByTargetGoal {
        HurtByTargetGoal::new()
    }
}

impl<C: CombatView> Goal<C> for HurtByTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let Some((id, timestamp)) = mob.last_hurt_by_mob() else {
            return false;
        };
        if timestamp == self.timestamp {
            return false;
        }
        let Some(attacker) = mob.combatant(id) else {
            return false;
        };
        if attacker.player && mob.universal_anger() {
            return false;
        }
        if self.ignored_damage.iter().any(|class| mob.entity_is(id, class)) {
            return false;
        }
        let conditions = CombatTargeting::new().ignore_line_of_sight().ignore_invisibility_testing();
        self.tracking.can_attack(mob, &attacker, conditions)
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Hurt)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.tracking.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        let hurt_by = mob.last_hurt_by_mob();
        mob.set_target(hurt_by.map(|(id, _)| id));
        self.tracking.target_mob = mob.target();
        self.timestamp = hurt_by.map_or(0, |(_, timestamp)| timestamp);
        self.tracking.unseen_memory_ticks = HURT_BY_UNSEEN_MEMORY_TICKS;
        if let Some(ignored) = self.alert {
            HurtByTargetGoal::alert_others(mob, ignored);
        }
        self.tracking.start();
    }

    fn stop(&mut self, mob: &mut C) {
        self.tracking.stop(mob);
    }
}
