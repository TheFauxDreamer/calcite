//! Friends & Foes' `ZombieHorseEntityMixin` and its `ZombieHorseTrapTriggerGoal`: a zombie horse left by a
//! thunderstorm, a trap that the first player within ten blocks springs into four zombie horsemen.

use calcite_ai::{Flags, Goal};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::equine::{Breed, HORSEMEN, TAME, Trap};
use super::super::view::MobCtx;
use super::super::{MobKind, MobState, mob_mut};
use super::FnfEffect;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;

const ZOMBIE_TRAP: &str = "ZombieTrap";
const ZOMBIE_TRAP_TIME: &str = "ZombieTrapTime";
const ZOMBIE: &str = "minecraft:zombie";
const TRAP_PRIORITY: i32 = 1;
/// The trap goes after 15 minutes unsprung.
const TRAP_MAX_LIFE: i32 = 18000;
const TRAP_RANGE: f64 = 10.0;
const PUSH_SPREAD: f64 = 1.1485;

/// What a sprung trap leaves the game to do: the player who sprang it, by uuid, and how the three more horses are
/// pushed apart, if zombies may be made.
pub struct ZombieTrapSpring {
    pub player: u128,
    pub pushes: Option<[[f64; 2]; HORSEMEN]>,
}

fn is_zombie_horse(mob: &MobState) -> bool {
    matches!(&mob.kind, MobKind::Equine(equine) if equine.breed == Breed::Zombie)
}

/// Every zombie horse keeps these where F&F is, trapped or not.
pub fn save(trap: &Trap, put: &mut impl FnMut(&str, Tag)) {
    if !crate::modded::friendsandfoes::present() {
        return;
    }
    put(ZOMBIE_TRAP, Tag::Byte(i8::from(trap.armed)));
    put(ZOMBIE_TRAP_TIME, Tag::Int(trap.time));
}

pub fn load(mob: &mut MobState, tag: &Compound) {
    if !crate::modded::friendsandfoes::present() || !is_zombie_horse(mob) {
        return;
    }
    set_trapped(mob, tag.boolean(ZOMBIE_TRAP).unwrap_or(false));
    if let MobKind::Equine(equine) = &mut mob.kind {
        equine.trap.time = tag.int(ZOMBIE_TRAP_TIME).unwrap_or(0);
    }
}

/// `friendsandfoes_setTrapped`: trapping adds the trigger goal; untrapping leaves it in, idle, unlike the skeleton
/// horse's.
pub fn set_trapped(mob: &mut MobState, trapped: bool) {
    if !is_zombie_horse(mob) {
        return;
    }
    let MobKind::Equine(equine) = &mut mob.kind else {
        return;
    };
    if equine.trap.armed == trapped {
        return;
    }
    equine.trap.armed = trapped;
    if trapped {
        mob.selectors.goals.add_goal(TRAP_PRIORITY, Box::new(ZombieTrapGoal::default()));
    }
}

/// The trap a thunderstorm leaves: trapped, and an adult.
pub fn arm(entity: &mut Entity) {
    set_trapped(mob_mut(&mut entity.behavior), true);
    let Entity { data, behavior, .. } = entity;
    if let Some(ageable) = mob_mut(behavior).kind.ageable_mut() {
        ageable.set_age(data, 0);
    }
}

/// A sprung trap's horse: an adult, its goal left in.
pub fn sprung(entity: &mut Entity) {
    let Entity { data, behavior, .. } = entity;
    if let Some(ageable) = mob_mut(behavior).kind.ageable_mut() {
        ageable.set_age(data, 0);
    }
}

/// The end of `AbstractHorse.aiStep`: a trap goes after 18000 ticks unsprung, persistent or not.
pub fn expired(entity: &mut Entity) -> bool {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return false;
    };
    if !crate::modded::friendsandfoes::present() || !is_zombie_horse(mob) {
        return false;
    }
    let MobKind::Equine(equine) = &mut mob.kind else {
        return false;
    };
    if !equine.trap.armed {
        return false;
    }
    let time = equine.trap.time;
    equine.trap.time += 1;
    time >= TRAP_MAX_LIFE
}

/// `ZombieHorseTrapTriggerGoal`: a trapped horse waits for the nearest player within ten blocks who is neither in
/// creative nor a spectator, then becomes tame, and the game brings the lightning and the horsemen.
#[derive(Default)]
pub struct ZombieTrapGoal {
    player: Option<u128>,
}

impl<'a> Goal<MobCtx<'a>> for ZombieTrapGoal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "ZombieHorseTrapTriggerGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if !mob.steed.as_ref().is_some_and(|horse| horse.trap.armed) {
            return false;
        }
        let position = mob.me.body.position;
        let mut nearest: Option<(f64, u128)> = None;
        for player in mob.players.iter().filter(|player| !player.spectator && !player.creative) {
            let distance = player.glimpse.distance_to_sqr(position);
            if distance < TRAP_RANGE * TRAP_RANGE && nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, player.uuid));
            }
        }
        self.player = nearest.map(|(_, uuid)| uuid);
        self.player.is_some()
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(player) = self.player else {
            return;
        };
        let zombie = calcite_data::entity_type_id(ZOMBIE).expect("vanilla has zombies");
        let pushes: Option<[[f64; 2]; HORSEMEN]> = crate::game::spawn_eggs::can_spawn(zombie, mob.me.world.difficulty).then(|| {
            std::array::from_fn(|_| [mob.random.triangle(0.0, PUSH_SPREAD), mob.random.triangle(0.0, PUSH_SPREAD)])
        });
        if let Some(horse) = mob.steed.as_mut() {
            horse.trap.armed = false;
            horse.trap.seating = pushes.is_some();
            horse.flags |= TAME;
        }
        mob.effects.push(Effect::Fnf(Box::new(FnfEffect::SpringZombieTrap(ZombieTrapSpring { player, pushes }))));
    }
}
