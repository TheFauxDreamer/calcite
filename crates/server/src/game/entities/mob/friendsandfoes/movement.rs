//! Friends & Foes' `MovementUtil` and the little a mob of the mod's needs beyond the brain's own view.

use calcite_ai::brain::{BrainView, MemoryKind};
use calcite_ai::MobView;

use super::super::view::MobCtx;

impl MobCtx<'_> {
    /// `MovementUtil.stopMovement`: the mob stands still, forgets where it was going, and its move and look controls
    /// tick at once, the look turned to the world's origin. `look_rests` is a crab on a wall, whose look control waits.
    pub(super) fn fnf_stop_movement(&mut self, look_rests: bool) {
        self.me.living.jumping = false;
        self.me.living.xxa = 0.0;
        self.me.living.yya = 0.0;
        self.me.living.speed = 0.0;
        for kind in [MemoryKind::Path, MemoryKind::AvoidTarget, MemoryKind::WalkTarget, MemoryKind::LookTarget] {
            self.memories_mut().erase(kind);
        }
        let position = self.me.body.position;
        let navigating = self.fnf_navigating();
        let move_rests = self.fnf.glare.is_some() && self.pet.as_ref().is_some_and(|pet| pet.pet.ordered_to_sit);
        let (body, controls) = self.parts();
        controls.movement.set_wanted_position(position, 0.0);
        // `GlareMoveControl` rests while the glare sits.
        if !move_rests {
            controls.movement.tick(body, &mut controls.jump, navigating);
        }
        controls.look.set_look_at(body, [0.0; 3]);
        self.tick_fnf_look(look_rests);
        self.navigation.path.set_speed_modifier(0.0);
        self.stop_navigation();
    }

    /// The look control's own tick, unless it rests.
    pub(super) fn tick_fnf_look(&mut self, rests: bool) {
        if rests {
            return;
        }
        let navigating = self.fnf_navigating();
        let (body, controls) = self.parts();
        controls.look.tick(body, navigating);
    }

    /// `getNavigation().isInProgress()`.
    pub(super) fn fnf_navigating(&self) -> bool {
        !self.navigation_done()
    }

    /// `Animal.setInLoveTime`.
    pub(super) fn set_fnf_in_love_time(&mut self, ticks: i32) {
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.in_love = ticks;
        }
    }

    /// `getNavigation().createPath(pos, accuracy)`.
    pub(super) fn create_path_to_block(&mut self, target: [i32; 3], accuracy: i32) -> Option<calcite_pathfinding::Path> {
        self.navigate(|path, view, cache, walker| path.create_path_to(view, Some(cache), walker, target, accuracy))
    }

    /// `getNavigation().moveTo(path, speed)`.
    pub(super) fn move_along(&mut self, path: Option<calcite_pathfinding::Path>, speed: f64) -> bool {
        self.navigate(|navigation, view, _, walker| navigation.move_to(view, walker, path, speed))
    }

    /// `level().noCollision(mob, getBoundingBox().move(shift))`.
    pub(in super::super) fn no_collision_moved(&self, shift: [f64; 3]) -> bool {
        let [x, y, z] = self.me.body.position;
        let size = self.me.size;
        let area = crate::physics::Aabb::of_body([x + shift[0], y + shift[1], z + shift[2]], size.width, size.height);
        crate::physics::no_collision(self.me.world, self.me.level, area, crate::physics::Fluids::Pass)
            && crate::game::entity_collisions::no_hard_collision(self.store, &area, None)
    }

    /// Whether the mob's navigation rests this tick: a dancing crab's (`CrabWallClimbNavigation`), or a glare's that sits
    /// or sulks (`GlareFlyingPathNavigation`).
    pub(in super::super) fn fnf_navigation_rests(&self) -> bool {
        (self.fnf.crab.is_some() && super::crab::dancing(self.data)) || (self.fnf.glare.is_some() && self.glare_resting())
    }

    /// The `mobGriefing` game rule.
    pub(super) fn mob_griefing(&self) -> bool {
        self.me.world.rules.boolean(calcite_data::game_rule_ids::MOB_GRIEFING)
    }
}
