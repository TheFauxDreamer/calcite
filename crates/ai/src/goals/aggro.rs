//! The Aether's `MostDamageTargetGoal`: a mob goes for whoever has dealt it the most damage of late.

use crate::combat::{CombatTargeting, CombatView};
use crate::flags::{Flag, Flags};
use crate::goals::target::Tracking;
use crate::selector::Goal;

const CALM_DOWN_CALLS: i32 = 10;

/// How much each of a mob's attackers has dealt it, less what it has forgiven, by entity id.
#[derive(Clone, Debug, Default)]
pub struct Aggro {
    attackers: Vec<(i32, f64)>,
}

impl Aggro {
    pub fn add(&mut self, attacker: i32, damage: f64) {
        match self.attackers.iter_mut().find(|(id, _)| *id == attacker) {
            Some((_, dealt)) => *dealt += damage,
            None => self.attackers.push((attacker, damage)),
        }
    }
}

pub trait AggroView: CombatView {
    /// The mob's aggro, which a goal takes to weigh and then keeps again.
    fn take_aggro(&mut self) -> Aggro;

    fn keep_aggro(&mut self, aggro: Aggro);
}

pub struct MostDamageTargetGoal {
    tracking: Tracking,
    calm_down: f64,
    calls: i32,
    /// When its last attacker struck it, from 0 as the mod has it: a blow in the tick it appears in goes unnoticed.
    last_hurt: i32,
    primary: Option<i32>,
}

impl MostDamageTargetGoal {
    pub fn new(calm_down: f64) -> MostDamageTargetGoal {
        MostDamageTargetGoal { tracking: Tracking::new(true), calm_down, calls: 0, last_hurt: 0, primary: None }
    }

    fn can_attack<C: AggroView>(&self, mob: &mut C, id: i32) -> bool {
        let conditions = CombatTargeting::new().ignore_line_of_sight().ignore_invisibility_testing();
        mob.combatant(id).is_some_and(|attacker| self.tracking.can_attack(mob, &attacker, conditions))
    }

    fn calm_down<C: AggroView>(&mut self, mob: &mut C) {
        self.calls += 1;
        if self.calls < CALM_DOWN_CALLS {
            return;
        }
        self.calls = 0;
        let mut aggro = mob.take_aggro();
        aggro.attackers.retain_mut(|(id, dealt)| {
            let Some(attacker) = mob.combatant(*id) else {
                return false;
            };
            *dealt -= self.calm_down;
            let spared = !attacker.seen_by_anyone || attacker.player && attacker.creative_or_spectator;
            !spared && (*dealt > 0.0 || self.can_attack(mob, *id))
        });
        mob.keep_aggro(aggro);
    }

    fn strongest<C: AggroView>(&self, mob: &mut C, aggro: &Aggro) -> Option<i32> {
        let mut strongest: Option<(i32, f64)> = None;
        for &(id, dealt) in &aggro.attackers {
            if self.can_attack(mob, id) && strongest.is_none_or(|(_, most)| dealt > most) {
                strongest = Some((id, dealt));
            }
        }
        strongest.map(|(id, _)| id)
    }
}

impl<C: AggroView> Goal<C> for MostDamageTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.calm_down(mob);
        let aggro = mob.take_aggro();
        let hurt = mob.last_hurt_by_mob().map(|(_, timestamp)| timestamp);
        if !aggro.attackers.is_empty() && hurt.is_some_and(|timestamp| timestamp != self.last_hurt) {
            self.primary = self.strongest(mob, &aggro);
        }
        let used = !aggro.attackers.is_empty() && self.primary.is_some();
        mob.keep_aggro(aggro);
        used
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.calm_down(mob);
        let hurt = mob.last_hurt_by_mob().map(|(_, timestamp)| timestamp);
        hurt.is_some_and(|timestamp| timestamp == self.last_hurt) && mob.target().is_some() && self.tracking.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_target(self.primary);
        self.last_hurt = mob.last_hurt_by_mob().map_or(0, |(_, timestamp)| timestamp);
        self.tracking.start();
    }

    fn stop(&mut self, mob: &mut C) {
        self.primary = None;
        self.tracking.stop(mob);
    }
}
