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
        let (body, controls) = self.parts();
        controls.movement.set_wanted_position(position, 0.0);
        controls.movement.tick(body, &mut controls.jump, navigating);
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
}
