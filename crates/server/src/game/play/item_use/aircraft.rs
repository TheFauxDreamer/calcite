//! Placing an aircraft, `VehicleItem.use`.

use calcite_data::GameEvent;
use calcite_items::ItemStack;

use super::super::PlayListener;
use super::{Held, Swing, UseOrigin, UseResult};
use crate::game::SystemChat;
use crate::game::entities::{aircraft, create_entity};
use crate::game::text::Text;
use crate::modded::aircraft::placed_by;
use crate::outbox::Outbox;
use crate::physics::no_collision_for;
use crate::world::clip::ClipFluid;
use crate::world::drops::center;
use crate::world::game_events::{Context, containing};

const ENTITY_PLACE: &str = "minecraft:entity_place";
const NO_TARGET: &str = "immersive_aircraft.tooltip.no_target";
const NO_SPACE: &str = "immersive_aircraft.tooltip.no_space";

impl PlayListener {
    fn refuse_aircraft(&self, key: &str, commands: &Outbox) {
        let message = Text::translatable(key, Vec::new()).color("red").into_tag();
        let _ = commands.send(SystemChat::new(&message, true).command(self.accepts_system_chat()));
    }

    pub(super) fn place_aircraft(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let hit = self.pov_hit(origin.shared, ClipFluid::Any);
        if hit.miss {
            self.refuse_aircraft(NO_TARGET, origin.commands);
            return UseResult::Pass;
        }
        let Some(mut placed) = placed_by(stack.item).and_then(|kind| create_entity(kind, origin.shared.next_entity_id())) else {
            return UseResult::Pass;
        };
        aircraft::apply_stack(&mut placed, stack);
        placed.body.position = hit.location;
        placed.body.rotation[0] = self.movement.body.rotation[0];
        let area = placed.bounding_box();
        if !no_collision_for(&origin.shared.world, self.level, area, &placed.collision_context()) || origin.blockers.iter().any(|blocker| blocker.intersects(&area)) {
            self.refuse_aircraft(NO_SPACE, origin.commands);
            return UseResult::Fail;
        }
        self.spawn_dropped(placed, origin.commands);
        let source = Some(self.vibration_source());
        origin.shared.world.levels[self.level].game_event(GameEvent::named(ENTITY_PLACE), center(containing(hit.location)), Context::of(source, None));
        let used = stack.item;
        if !self.has_infinite_materials() {
            stack.count -= 1;
        }
        self.award_item_used(used, origin.commands, origin.scores);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }
}
