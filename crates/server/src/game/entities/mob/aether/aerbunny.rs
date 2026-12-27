//! `Aerbunny`: it hops off the ground and off the air, runs from players who hit it, and rides on their heads. Riding
//! a player is in `game/aerbunnies.rs`.

use calcite_ai::{BreedGoal, FloatGoal, Flag, Flags, Goal, LookAtPlayerGoal, MobView, MoveStyle, RandomStrollGoal, TemptGoal};
use calcite_java::mth::atan2;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue, SimpleParticles};
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::controlled::MobBody;
use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::view::MobCtx;
use super::super::{MobState, mob_mut, state};
use super::{Aether, AetherEffect};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::{Effect, particle_id};
use crate::game::play::DamageSource;

pub const AERBUNNY: &str = "aether:aerbunny";
const FOOD: &str = "aether:aerbunny_temptation_items";
const PUFFINESS: u8 = 18;
const AFRAID_TIME: u8 = 19;
const FAST_FALLING: u8 = 20;
const MOST_PUFFED: i32 = 11;
const PUFF_EVENT: u8 = 70;
const HOP: f64 = 0.25;
const FALL_OF_GRAVITY: f64 = -1.25;
const FALL_SPEED: f64 = -0.1;
const AIR_SHARE: f32 = 0.216;
const LOOK_DISTANCE: f32 = 6.0;
const STROLL_INTERVAL: i32 = 80;
const AFRAID: (i32, i32) = (100, 50);
const FLEE_FROM: f64 = 12.0;
const FLEE_SPEED: f64 = 1.3;
const FLEE_DISTANCE: f64 = 8.0;
const FLEE_SPREAD: f64 = 0.75;
const FLEE_ENDS: i32 = 20;
const LOOK_TURN: f32 = 30.0;
const CRY_CHANCE: i32 = 4;
const TEARS: i32 = 2;
const TEAR: &str = "minecraft:splash";
const AFRAID_TIME_TAG: &str = "AfraidTime";

#[derive(Default)]
pub struct Aerbunny {
    pub animal: Animal,
    puff_subtract: i32,
    /// Whether nobody can point at it, for its place on a player's head.
    pub out_of_reach: bool,
}

pub fn is_aerbunny(entity: &Entity) -> bool {
    matches!(super::aether(entity), Some(Aether::Aerbunny(_)))
}

pub fn eats(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn constructed(mob: &mut MobState) {
    mob.controls.movement.style = MoveStyle::Bounding;
    let mut stroll = RandomStrollGoal::falling(1.0);
    stroll.set_interval(STROLL_INTERVAL);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(RunWhenAfraid));
    goals.add_goal(2, Box::new(BreedGoal::new(1.0)));
    goals.add_goal(3, Box::new(TemptGoal::new(1.2, Box::new(eats), false)));
    goals.add_goal(4, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(5, Box::new(stroll));
}

fn set_puffiness(data: &mut SynchedData, puffiness: i32) {
    data.set(PUFFINESS, EntityValue::Int(puffiness));
}

/// `puff`.
pub fn puff(entity: &mut Entity) {
    set_puffiness(&mut entity.data, MOST_PUFFED);
}

pub fn set_fast_falling(entity: &mut Entity) {
    entity.data.set(FAST_FALLING, EntityValue::Bool(true));
}

/// `AerbunnyMoveControl`'s hop off the air: with ground right below, room above and nothing in the way.
pub fn bound(mob: &mut MobBody) {
    let [x, y, z] = mob.body.position.map(|axis| axis.floor() as i32);
    let room = !mob.block([x, y - 1, z]).is_air() && mob.block([x, y + 2, z]).is_air() && mob.block([x, y + 1, z]).is_air();
    if !room || mob.body.horizontal_collision() {
        return;
    }
    mob.living.puffed |= mob.body.delta[1] < 0.0;
    mob.body.delta[1] = HOP;
}

/// `Aerbunny.tick` after the animal's own, up to what it does for a player who carries it.
pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if std::mem::take(&mut mob_mut(&mut entity.behavior).living.puffed) {
        puff(entity);
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, PUFF_EVENT)));
    }
    let afraid = entity.data.int(AFRAID_TIME);
    if afraid > 0 {
        entity.data.set(AFRAID_TIME, EntityValue::Int(afraid - 1));
    }
    if !entity.data.boolean(FAST_FALLING) {
        let fall_speed = super::fall_speed(entity, FALL_OF_GRAVITY, FALL_SPEED);
        if entity.body.delta[1] < fall_speed {
            entity.body.delta[1] = fall_speed;
        }
    } else if entity.body.on_ground {
        entity.data.set(FAST_FALLING, EntityValue::Bool(false));
    }
    let Some(Aether::Aerbunny(aerbunny)) = super::aether_mut(entity) else {
        return;
    };
    let before = std::mem::take(&mut aerbunny.puff_subtract);
    let puffiness = entity.data.int(PUFFINESS) - before;
    if puffiness > 0
        && let Some(Aether::Aerbunny(aerbunny)) = super::aether_mut(entity)
    {
        aerbunny.puff_subtract = 1;
    }
    set_puffiness(&mut entity.data, puffiness.max(0));
}

/// `hurtServer`, once it was hurt: a player who hits it scares it.
pub fn hurt(entity: &mut Entity, source: &DamageSource) {
    if source.player_cause().is_some() {
        let afraid = AFRAID.0 + entity.random.next_int_bounded(AFRAID.1);
        entity.data.set(AFRAID_TIME, EntityValue::Int(afraid));
    }
}

pub fn air_speed(entity: &Entity) -> f32 {
    state(entity).map_or(0.0, |mob| mob.living.speed) * AIR_SHARE
}

/// `mobInteract` around the animal's own: what nothing else came of, or came while sneaking, puts it on the player's
/// head or takes it off. The caller knows that no other player carries it and that it is in no wall.
pub fn offer(entity: &Entity, player: &Interactor, by: crate::messages::ConnectionId, mut done: Interacted) -> Interacted {
    if done.swing.is_some() && !player.secondary {
        return done;
    }
    if state(entity).is_some_and(MobState::baby) {
        // The food a sneaking player gives it is eaten, though the use passes.
        done.swing = done.swing.filter(|_| !matches!(done.held, Held::Kept)).map(|_| Swing::Silent);
        return done;
    }
    done.effects.push(Effect::Aether(Box::new(AetherEffect::RidePlayer(by))));
    done.swing = Some(Swing::Predicted);
    done
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(AFRAID_TIME_TAG, Tag::Int(data.int(AFRAID_TIME)));
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    if tag.get(AFRAID_TIME_TAG).is_some() {
        data.set(AFRAID_TIME, EntityValue::Int(tag.int(AFRAID_TIME_TAG).unwrap_or(0)));
    }
}

/// `RunWhenAfraid`: away from the nearest player, in tears.
struct RunWhenAfraid;

impl<'a> Goal<MobCtx<'a>> for RunWhenAfraid {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "RunWhenAfraid"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.data.int(AFRAID_TIME) > 0
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.navigation_done() && mob.random.next_int_bounded(FLEE_ENDS) != 0
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let position @ [x, y, z] = mob.me.body.position;
        let near = mob.players.iter().filter(|player| !player.spectator).map(|player| (player.glimpse.distance_to_sqr(position), player.glimpse));
        let nearest = near.filter(|(distance, _)| *distance < FLEE_FROM * FLEE_FROM).min_by(|(one, _), (other, _)| one.total_cmp(other));
        let Some((_, from)) = nearest else {
            return;
        };
        let spread = f64::from(mob.random.next_float() * 2.0 - 1.0) * FLEE_SPREAD;
        let angle = atan2(x - from.position[0], z - from.position[2]) + spread;
        let target = [x + calcite_math::sin(angle) * FLEE_DISTANCE, y, z + calcite_math::cos(angle) * FLEE_DISTANCE];
        if !mob.move_to(target, FLEE_SPEED) {
            mob.controls.look.set_look_at_with([from.position[0], from.eye_y, from.position[2]], LOOK_TURN, LOOK_TURN);
        }
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if mob.random.next_int_bounded(CRY_CHANCE) != 0 {
            return;
        }
        let size = mob.me.size;
        let [x, y, z] = mob.me.body.position;
        let half = f64::from(size.width) * 0.5;
        let x = x + half * (2.0 * mob.random.next_double() - 1.0);
        let y = y + f64::from(size.height) * mob.random.next_double();
        let z = z + half * (2.0 * mob.random.next_double() - 1.0);
        let tears = SimpleParticles { particle: particle_id(TEAR), position: [x, y, z], spread: [0.0; 3], speed: [0.0; 3], count: TEARS };
        mob.effects.push(Effect::Particles(Box::new(tears)));
    }
}
