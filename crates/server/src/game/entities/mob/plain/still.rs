use calcite_data::burns_in_daylight;
use calcite_data::env_ids::MONSTERS_BURN;
use calcite_random::LegacyRandom;

use super::super::ageable::Animal;
use super::super::hostile::Hostile;
use super::super::monster::{IDLE_IN_LIGHT, idles_in_light, is_lit};
use super::super::tick::{count_down, keep_rotation, take_input, track_drowning, would_sound};
use super::super::{MobKind, MobState, hostile, mob_mut, state};
use super::bystander::{Lull, Scene, lull, may_survey, pass};
use super::glance::{glance, is_idle, turn};
use super::repose::{Half, Rest};
use super::{finish, remember_pose, suits};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::begin_tick;
use crate::physics::{Aabb, Dimensions};
use crate::world::World;

fn is_placid(entity: &Entity, mob: &MobState) -> bool {
    let living = &mob.living;
    let unchanging = match &mob.kind {
        MobKind::Chicken(chicken) => !chicken.lays_next_tick(),
        MobKind::Hostile(Hostile::Cube(cube)) => cube.was_on_ground,
        MobKind::Hostile(Hostile::Creeper(creeper)) => creeper.is_calm(&entity.data),
        _ => true,
    };
    unchanging
        && is_idle(mob)
        && !mob.can_pick_up_loot
        && [living.xxa, living.yya, living.zza] == [0.0; 3]
        && !mob.controls.jump.wants_jump()
        && !living.transmit_changed
        && !living.attributes.has_updates()
        && mob.kind.animal().is_none_or(Animal::ages_quietly)
}

pub(in crate::game) struct Pause {
    pub area: Aabb,
    size: Dimensions,
    random: LegacyRandom,
    lit: bool,
}

pub(in crate::game) struct Calm {
    lull: Lull,
    lit: bool,
}

pub(in crate::game) fn may_stand_still(entity: &mut Entity, (world, level): (&World, usize)) -> Option<Pause> {
    let mob = state(entity)?;
    let Rest::Held(repose) = &mob.habits.rest else {
        return None;
    };
    let size = repose.size;
    let mut random = entity.random.clone();
    if !suits(entity, mob) || !is_placid(entity, mob) || would_sound(&mut random, mob.ambient_sound_time) {
        return None;
    }
    let burns = burns_in_daylight(entity.kind);
    let lit = match mob.kind.monster() {
        true => idles_in_light(entity, &mob.kind, (world, level), size.eye_height),
        false => burns && is_lit(entity, (world, level), size.eye_height),
    };
    if burns && lit || !may_survey(entity.id, entity.tick_count.wrapping_add(1), mob_mut(&mut entity.behavior)) {
        return None;
    }
    let Rest::Held(mut repose) = std::mem::take(&mut mob_mut(&mut entity.behavior).habits.rest) else {
        return None;
    };
    let holds = repose.holds(entity, &world.levels[level]);
    mob_mut(&mut entity.behavior).habits.rest = Rest::Held(repose);
    holds.then(|| Pause { area: entity.body.area(size), size, random, lit })
}

pub(in crate::game) fn stays_calm(entity: &Entity, scene: Scene, Pause { size, random, lit, .. }: Pause) -> Option<Calm> {
    let living = &state(entity)?.living;
    let idle = idle_after_light(living.no_action_time, lit).wrapping_add(1);
    let lull = lull(entity, entity.tick_count.wrapping_add(1), scene, (size, idle), random)?;
    Some(Calm { lull, lit })
}

fn idle_after_light(idle: i32, lit: bool) -> i32 {
    if lit { idle + IDLE_IN_LIGHT } else { idle }
}

pub(in crate::game) fn stand_still(entity: &mut Entity, (world, level): (&World, usize), Calm { lull, lit }: Calm) {
    let Rest::Held(repose) = std::mem::take(&mut mob_mut(&mut entity.behavior).habits.rest) else {
        unreachable!("only a mob at rest stands still");
    };
    let ground = &world.levels[level];
    begin_tick(entity);
    hostile::tick_start(entity, &mut Vec::new());
    remember_pose(entity);
    entity.start_base_tick();
    repose.replay(Half::Ground, ground);
    let tick_count = entity.tick_count;
    let mob = mob_mut(&mut entity.behavior);
    count_down(mob);
    mob.combat.tick_memories(tick_count, |_| None);
    keep_rotation(entity);
    let mob = mob_mut(&mut entity.behavior);
    mob.ambient_sound_time += 1;
    mob.living.no_action_time = idle_after_light(mob.living.no_action_time, lit);
    take_input(entity);
    pass(entity, lull, ground.game_time());
    glance(entity, (world, level), repose.size);
    let mob = mob_mut(&mut entity.behavior);
    mob.living.no_jump_delay = 0;
    repose.replay(Half::Motion, ground);
    let size = repose.size;
    mob.habits.rest = Rest::Held(repose);
    if burns_in_daylight(entity.kind) {
        ground.attribute_flag(MONSTERS_BURN, entity.body.position);
    }
    let mob = mob_mut(&mut entity.behavior);
    if let Some(animal) = mob.kind.animal_mut() {
        animal.age_quietly(&mut entity.data);
    }
    if let MobKind::Chicken(chicken) = &mut mob.kind {
        chicken.flap_speed = super::super::chicken::flap_speed(chicken.flap_speed, false);
        chicken.ready_to_lay(true);
    }
    turn(entity, (world, level), size);
    finish(entity);
    track_drowning(entity, &mut Vec::new());
    hostile::tick_end(entity);
}
