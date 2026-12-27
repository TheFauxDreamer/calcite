//! What The Aether's items do to blocks: conversions with ambrosium and swet balls, gravitite tools and the portal frame
//! item.

use calcite_data::block_recipes::ConversionKind;
use calcite_data::recipes;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE};
use super::super::super::falling::is_free;
use super::super::super::interaction::{PlaceContext, can_be_replaced, with};
use super::{AetherEvent, block};

const ABILITY_BLACKLIST: &str = "aether:gravitite_ability_blacklist";
const HALF: &str = "half";
const DOUBLE_HALVES: [&str; 2] = ["upper", "lower"];
const FRAME_WIDTH: std::ops::Range<i32> = -1..3;
const FRAME_HEIGHT: i32 = 5;
const X: usize = 0;

impl Level {
    /// `ItemUseConversion`'s conversion of a block. Whether a recipe took it.
    pub fn convert_with_item(&mut self, kind: ConversionKind, pos: Pos) -> bool {
        let state = self.block(pos);
        let data = recipes();
        let Some(recipe) = data.mods.conversions.iter().find(|recipe| recipe.kind == kind && recipe.matches(state, || self.biome_id(pos))) else {
            return false;
        };
        self.set_block(pos, recipe.result.result(state), UPDATE_ALL);
        self.run_recipe_function(pos, recipe.function.clone());
        true
    }

    /// The block's half of `GravititeTool.floatBlock`. Whether it floats off.
    pub fn float_off(&mut self, pos: Pos) -> bool {
        let state = self.block(pos);
        let two_halves = DOUBLE_HALVES.contains(&state.block().property(HALF).and_then(|_| super::super::super::interaction::value(state, HALF)).unwrap_or_default());
        let stays = !is_free(self.block([pos[0], pos[1] + 1, pos[2]]))
            || self.block_entity(pos).is_some()
            || state.block().destroy_time() < 0.0
            || two_halves
            || state.is_in_tag(ABILITY_BLACKLIST);
        if stays {
            return false;
        }
        self.queue_aether_event(AetherEvent::Float { pos, state, natural: false, by_tool: true });
        self.set_block(pos, block("minecraft:air").default_state(), UPDATE_ALL);
        true
    }

    /// `AetherPortalItem.createPortalFrame`.
    pub fn build_aether_portal(&mut self, context: &PlaceContext) -> bool {
        let [x, y, z] = context.pos();
        let faces_x = context.horizontal_direction().axis() == X;
        let at = |along: i32, up: i32| if faces_x { [x, y + up, z + along] } else { [x + along, y + up, z] };
        let frame = || FRAME_WIDTH.flat_map(|along| (0..FRAME_HEIGHT).map(move |up| at(along, up)));
        if !frame().all(|pos| can_be_replaced(self, self.block(pos), context).unwrap_or(false)) {
            return false;
        }
        for pos in frame() {
            self.set_block(pos, block("minecraft:glowstone").default_state(), UPDATE_ALL);
        }
        let portal = with(block("aether:aether_portal").default_state(), "axis", if faces_x { "z" } else { "x" });
        for along in 0..2 {
            for up in 1..FRAME_HEIGHT - 1 {
                self.set_block(at(along, up), portal, UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE);
            }
        }
        true
    }
}
