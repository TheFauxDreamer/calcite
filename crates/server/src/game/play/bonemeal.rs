use crate::outbox::Outbox;
use calcite_items::ItemStack;
use calcite_physics::SupportType;
use calcite_protocol::play::BlockHit;
use calcite_worldgen::feature::LevelReader;


use super::PlayListener;
use super::block_item::Used;
use super::vibrations::ITEM_INTERACT_FINISH;
use crate::game::Shared;
use crate::world::Fed;

impl PlayListener {
    pub(super) fn use_bone_meal(&mut self, stack: &mut ItemStack, hit: BlockHit, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        if self.is_creative()
            && let Some(heard) = level.fertilize_in_creative(hit.pos)
        {
            if heard && stack.interact_vibrations() {
                self.vibrate(ITEM_INTERACT_FINISH);
            }
            self.show_growth(commands, shared);
            return Used::Success { to_self: true };
        }
        let fed = match level.fertilize(hit.pos) {
            Ok(fed) => fed,
            Err(_) => return Used::Fail,
        };
        let grew = fed != Fed::Refused;
        let watered = !grew && level.face_sturdy(level.block(hit.pos), hit.pos, hit.direction, SupportType::Full) && level.fertilize_water(hit.direction.relative(hit.pos), Some(hit.direction));
        if !grew && !watered {
            return Used::Pass;
        }
        if fed != Fed::Kept {
            stack.count -= 1;
        }
        if !stack.is_empty() && stack.interact_vibrations() {
            self.vibrate(ITEM_INTERACT_FINISH);
        }
        self.show_growth(commands, shared);
        Used::Success { to_self: grew }
    }

    fn show_growth(&mut self, commands: &Outbox, shared: &mut Shared) {
        let mut effects = Vec::new();
        shared.world.levels[self.level].drain_events(&mut effects);
        self.apply_effects(commands, effects);
    }
}
