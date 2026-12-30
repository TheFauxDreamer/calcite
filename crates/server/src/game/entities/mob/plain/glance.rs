use calcite_ai::{LookStyle, MoveStyle, Operation, gaze_at, hold_cube};

use super::super::controlled::MobBody;
use super::super::navigation::{IDLE_FALL_DISTANCE, LevelView, Navigation, Soaking, Walker, water_hooks};
use super::super::view::MobCtx;
use super::super::{MobState, mob_mut};
use crate::game::entities::entity::Entity;
use crate::physics::Dimensions;
use crate::world::World;

pub(super) fn is_idle(mob: &MobState) -> bool {
    mob.controls.movement.operation() == Operation::Wait && mob.navigation.path.is_idle()
}

fn walks_simply(mob: &MobState) -> bool {
    let movement = &mob.controls.movement;
    mob.target.is_none() && movement.style == MoveStyle::Walking && movement.operation() != Operation::Strafe
}

pub(super) fn may_glance(mob: &MobState) -> bool {
    let controls = &mob.controls;
    !controls.frozen && controls.look.style == LookStyle::Default && (is_idle(mob) || walks_simply(mob))
}

pub(super) fn glance(entity: &mut Entity, (world, level): (&World, usize), size: Dimensions) {
    let walks_on_powder_snow = entity.walks_on_powder_snow();
    let on_fire = entity.on_fire();
    let Entity { body, behavior, wetness, random, .. } = entity;
    let mob = mob_mut(behavior);
    let turning = (mob.max_head_y_rot(), mob.head_rot_speed());
    let gaze = mob.selectors.goals.gaze::<MobCtx>();
    let MobState { living, controls, sensing, navigation, kind: mob_kind, .. } = mob;
    living.no_action_time = living.no_action_time.wrapping_add(1);
    sensing.tick();
    if navigation.path.is_idle() {
        navigation.path.tick_idle();
    } else {
        let soaking = Soaking::of(wetness);
        let Navigation { path, malus, stands_on_lava, restored_water_malus, .. } = navigation;
        let mut walker = Walker {
            body: &*body,
            living: &*living,
            size,
            movement: &mut controls.movement,
            random,
            malus,
            passenger: false,
            soaking,
            walks_on_powder_snow,
            stands_on_lava: *stands_on_lava,
            max_fall_distance: IDLE_FALL_DISTANCE,
            water_hooks: water_hooks(*restored_water_malus, on_fire, &soaking),
            creaking_home: None,
        };
        let mut cache = world.levels[level].path_types.borrow_mut();
        path.tick(&LevelView { world, level }, Some(&mut cache), &mut walker);
    }
    let navigating = !navigation.path.is_done();
    if let Some(animal) = mob_kind.animal_mut() {
        animal.custom_server_ai_step();
    }
    let mut me = MobBody::unridden((body, living), (world, level), (size, wetness), walks_on_powder_snow, turning);
    if let Some(relative) = gaze {
        gaze_at(&me, controls, relative);
    }
    hold_cube(&mut me, controls);
    controls.tick(&mut me, navigating);
}

pub(super) fn turn(entity: &mut Entity, (world, level): (&World, usize), size: Dimensions) {
    let walks_on_powder_snow = entity.walks_on_powder_snow();
    let Entity { body, behavior, wetness, .. } = entity;
    let mob = mob_mut(behavior);
    if mob.controls.frozen {
        return;
    }
    let turning = (mob.max_head_y_rot(), mob.head_rot_speed());
    let MobState { living, controls, .. } = mob;
    let mut me = MobBody::unridden((body, living), (world, level), (size, wetness), walks_on_powder_snow, turning);
    controls.body.tick(&mut me);
}
