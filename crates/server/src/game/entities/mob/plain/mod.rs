mod bystander;
mod glance;
mod repose;
mod still;

use calcite_ai::PlayerGlimpse;
use calcite_data::damage_type_ids::OUT_OF_WORLD;
use calcite_data::entity_data_ids::{LIVING_ENTITY_DATA_ARROW_COUNT_ID, LIVING_ENTITY_DATA_STINGER_COUNT_ID};
use calcite_random::LegacyRandom;

use super::ageable::Spot;
use super::fauna::Keeper;
use super::gliding::FALL_FLYING_FLAG;
use super::hostile::Hostile;
use super::hurt::{Place as HurtPlace, hurt};
use super::living::{health, no_ai};
use super::monster::{burn_in_daylight, update_no_action_time};
use super::physique::{motion_effects, plain_physique};
use super::thinking::{Thinking, think};
use super::tick::{self, BELOW_WORLD_DAMAGE, Paused, Thought, alive};
use super::wearing::pick_up_loot;
use super::zombie::Breed;
use super::{MobKind, MobState, mob_mut, state, swimming};
use crate::game::entities::data::{FLAGS, ON_FIRE_FLAG, SHIFT_KEY_FLAG, SPRINTING_FLAG, STANDING, SWIMMING_FLAG, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::pushing::Crowd;
use crate::game::entities::resize::{refit, refit_if_changed};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::Place;
use crate::physics::Dimensions;

use bystander::{Lull, lull, may_survey, pass};
use glance::{glance, turn};
use repose::{Half, Rest, Stage};
pub(in crate::game) use bystander::Scene;
pub(in crate::game) use still::{may_stand_still, stand_still, stays_calm};

const EVENTFUL_FLAGS: u8 = 1 << ON_FIRE_FLAG | 1 << SHIFT_KEY_FLAG | 1 << SPRINTING_FLAG | 1 << SWIMMING_FLAG | 1 << FALL_FLYING_FLAG;

#[derive(Default)]
pub(super) struct Habits {
    rest: Rest,
    vetted: Option<u32>,
}

fn is_plain(kind: &MobKind) -> bool {
    match kind {
        MobKind::Pig(_) | MobKind::Cow(_) | MobKind::Mooshroom(_) | MobKind::Sheep(_) | MobKind::Chicken(_) => true,
        MobKind::Zombie(zombie) => matches!(zombie.breed, Breed::Zombie | Breed::Husk | Breed::Villager | Breed::Frostbite),
        MobKind::Hostile(Hostile::Cube(cube)) => cube.sulfur().is_none(),
        MobKind::Hostile(Hostile::Creeper(_) | Hostile::Skeleton(_) | Hostile::Spider(_)) => true,
        _ => false,
    }
}

fn is_curing(mob: &MobState) -> bool {
    matches!(&mob.kind, MobKind::Zombie(zombie) if zombie.villager.as_deref().is_some_and(|villager| villager.conversion.is_some()))
}

fn shows_nothing(data: &SynchedData) -> bool {
    data.byte(FLAGS) & EVENTFUL_FLAGS == 0
        && data.pose() == STANDING
        && health(data) > 0.0
        && !no_ai(data)
        && data.int(LIVING_ENTITY_DATA_ARROW_COUNT_ID) <= 0
        && data.int(LIVING_ENTITY_DATA_STINGER_COUNT_ID) <= 0
}

fn suits(entity: &Entity, mob: &MobState) -> bool {
    let living = &mob.living;
    !entity.removed
        && !entity.first_tick
        && !entity.no_physics
        && !entity.in_powder_snow
        && !entity.has_visual_fire
        && entity.fire_ticks <= 0
        && entity.vehicle.is_none()
        && entity.passengers.is_empty()
        && entity.leash.is_none()
        && !entity.awaits_portal()
        && entity.wetness.controller_motion.is_none()
        && entity.wetness.vehicle_cover.is_none()
        && living.effects.is_empty()
        && !living.discard_friction
        && living.fall_fly_ticks == 0
        && living.using.is_none()
        && !living.swinging.is_swinging()
        && mob.combat.hurt_by_mob.is_none()
        && mob.equipment.is_settled()
        && !super::aether::worn::acts_on(mob)
        && !is_curing(mob)
        && mob.thinker.is_none()
        && mob.reins.is_none()
        && !mob.selectors.halted
        && (mob.habits.vetted == Some(entity.data.version()) || shows_nothing(&entity.data))
}

fn remember_pose(entity: &mut Entity) -> bool {
    let Entity { body, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    mob.living.old_position = body.position;
    [mob.living.y_rot_o, mob.living.x_rot_o] = body.rotation;
    mob.baby()
}

pub(super) fn tick(entity: &mut Entity, crowd: &Crowd, seers: (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom) -> Option<(Vec<Effect>, Option<Paused>)> {
    let mob = state(entity).filter(|mob| is_plain(&mob.kind))?;
    if !suits(entity, mob) {
        mob_mut(&mut entity.behavior).habits = Habits::default();
        return None;
    }
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let ground = &world.levels[level];
    let harm = HurtPlace { world, level, store: Some(store) };
    let mut effects = Vec::new();
    mob_mut(&mut entity.behavior).habits.vetted = Some(entity.data.version());
    if super::hostile::tick_start(entity, &mut effects) {
        return Some((effects, None));
    }
    let mut stage = Stage::of(entity, ground);
    let size = stage.size(entity);
    let was_baby = remember_pose(entity);
    entity.start_base_tick();
    entity.body.lively |= !stage.remembers();
    let air = entity.data.air();
    stage.run(Half::Ground, entity, ground, &mut effects, |entity, effects| {
        let burning = entity.touch_surroundings(ground, effects);
        entity.update_swimming(ground);
        entity.end_base_tick_with(ground, burning, |entity| {
            hurt(entity, &DamageSource::of(OUT_OF_WORLD.get()), BELOW_WORLD_DAMAGE, &harm, effects);
        });
        !tick::track_place(entity, (&harm, &mut *level_random), effects)
    });
    if !effects.is_empty() || !alive(entity) {
        return Some(tick::settled(entity, crowd, seers, level_random, (was_baby, air, effects)));
    }
    tick::living_base_tick(entity, (store, seers.0), &harm, &mut effects);
    tick::ambient_sound(entity, (world, level), (&mut *level_random, seers.0), &mut effects);
    if state(entity).is_some_and(|mob| mob.kind.monster()) {
        update_no_action_time(entity, (world, level), size.eye_height);
    }
    tick::take_input(entity);
    let reshaped = mob_mut(&mut entity.behavior).living.attributes.has_updates();
    let quiet = lulled(entity, Scene { store, world, level, players: seers.0 }, size);
    let glances = quiet.is_some();
    let (bred, halted) = if let Some(quiet) = quiet {
        pass(entity, quiet, ground.game_time());
        glance(entity, (world, level), size);
        if reshaped {
            refit_if_changed(entity, ground, size);
        }
        (None, false)
    } else {
        match think(entity, store, (world, level), seers, level_random, &mut effects) {
            Thinking::Finished(bred) => (bred, false),
            Thinking::Halted => (None, true),
        }
    };
    if halted || tick::strikes(&effects) {
        return Some(tick::after_thought(entity, crowd, seers, level_random, (was_baby, Thought::unridden(bred, halted)), effects));
    }
    let living = &mut mob_mut(&mut entity.behavior).living;
    let still = [living.xxa, living.yya, living.zza] == [0.0; 3] && !living.jumping;
    if still {
        living.no_jump_delay = 0;
    }
    let size = if glances && !reshaped { size } else { entity.size() };
    stage = stage.go_on(entity, ground, still);
    entity.body.lively |= !stage.remembers();
    stage.run(Half::Motion, entity, ground, &mut effects, |entity, effects| travel(entity, crowd, size, effects));
    stage.settle(entity);
    super::crowding::push_entities(entity, crowd, seers.0, &mut effects);
    burn_in_daylight(entity, (world, level), level_random, &mut effects);
    pick_up_loot(entity, store, (world, level), &mut effects);
    grow(entity, crowd, size, &mut effects);
    effects.extend(bred.map(|partner| Effect::Bred(Box::new(partner))));
    turn(entity, (world, level), size);
    if let Some(old) = tick::refresh_attributes(entity) {
        refit(entity, ground, old);
    }
    effects.extend(super::grew_up(entity, was_baby));
    finish(entity);
    effects.extend(motion_effects(entity));
    tick::track_drowning(entity, &mut effects);
    super::hostile::tick_end(entity);
    super::hostile::cube_land(entity, &mut effects);
    Some((effects, None))
}

fn lulled(entity: &mut Entity, scene: Scene, size: Dimensions) -> Option<Lull> {
    let (id, tick_count) = (entity.id, entity.tick_count);
    let mob = mob_mut(&mut entity.behavior);
    let idle = mob.living.no_action_time.wrapping_add(1);
    may_survey(id, tick_count, mob).then(|| lull(entity, tick_count, scene, (size, idle), entity.random.clone())).flatten()
}

fn travel(entity: &mut Entity, crowd: &Crowd, size: Dimensions, effects: &mut Vec<Effect>) -> bool {
    let (world, level) = (crowd.world, crowd.level);
    let place = Place { world, level, size };
    let mob = state(entity).expect("only mobs take the plain lane");
    let physique = plain_physique(entity, mob, size);
    let living = &mob.living;
    let (input, speed, old_position) = ([living.xxa, living.yya, living.zza], living.speed, living.old_position);
    effects.extend(swimming::jump(entity, &place, &physique));
    entity.body.reset_fall_while_floating(&physique);
    swimming::travel(entity, &place, &physique, input, speed);
    effects.extend(motion_effects(entity));
    let harmless = entity.apply_block_effects_among(world, level, Some(crowd.store), old_position, effects);
    super::frost::tick_freezing(entity, &HurtPlace { world, level, store: Some(crowd.store) }, effects);
    harmless
}

fn grow(entity: &mut Entity, crowd: &Crowd, size: Dimensions, effects: &mut Vec<Effect>) {
    let alive = alive(entity);
    let spot = Spot { position: entity.body.position, width: size.width, height: size.height };
    let Entity { data, random, behavior, .. } = &mut *entity;
    let mob = mob_mut(behavior);
    let was_baby = mob.baby();
    if let Some(animal) = mob.kind.animal_mut() {
        effects.extend(animal.ai_step(data, random, alive, &spot).into_iter().map(|(particle, at)| Effect::Particle(particle, at)));
    }
    if mob.baby() != was_baby || mob.living.attributes.has_updates() {
        refit_if_changed(entity, &crowd.world.levels[crowd.level], size);
    }
    let Entity { body, behavior, .. } = entity;
    if let MobKind::Chicken(chicken) = &mut mob_mut(behavior).kind {
        chicken.flap_speed = super::chicken::flap_speed(chicken.flap_speed, !body.on_ground);
        super::chicken::slow_fall(body.on_ground, &mut body.delta);
        if chicken.ready_to_lay(alive) {
            effects.push(Effect::Lay);
        }
    }
}

fn finish(entity: &mut Entity) {
    let tick_count = entity.tick_count;
    let mob = mob_mut(&mut entity.behavior);
    mob.living.impulse_grace_time = (mob.living.impulse_grace_time - 1).max(0);
    mob.selectors.update_control_flags(tick_count, (true, true), false);
    mob.living.look_overridden = false;
}
