//! What The Aether does when the neighbours of a block are told about it (`BlockEvents.NEIGHBOR_UPDATE`): blocks that
//! may not exist in a biome go out, others turn into their frozen form, and icestone near by hears of what it can
//! freeze.

use calcite_data::BlockState;
use calcite_data::block_recipes::ConversionKind;
use calcite_data::recipes;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::game_events::Context;
use super::super::super::interaction::block_center;
use super::super::super::portal::{AETHER_PORTAL, X, create_portal_blocks, find_empty_portal_shape};
use crate::modded::aether::config::config;
use super::icestone::{FREEZABLE_UPDATE, is_freezable};
use super::{AetherEvent, block};
use calcite_data::GameEvent;

enum Fate {
    Banned,
    Converted(BlockState),
}

impl Level {
    /// `DimensionListener.onWaterExistsInsidePortalFrame` and `RecipeListener.onNeighborNotified`. Whether the update
    /// was called off, which only some callers heed.
    pub(in crate::world) fn aether_neighbors_notified(&mut self, pos: Pos) -> bool {
        if !crate::modded::aether::present() {
            return false;
        }
        let lit = self.water_lights_portal(pos);
        self.check_existence_banned(pos);
        let state = self.block(pos);
        if is_freezable(state) {
            self.game_event(GameEvent::named(FREEZABLE_UPDATE), block_center(pos), Context::of(None, Some(state)));
        }
        lit
    }

    /// `DimensionHooks.detectWaterInFrame`.
    fn water_lights_portal(&mut self, pos: Pos) -> bool {
        let state = self.block(pos);
        let water = state.block() == block("minecraft:water") && state.fluid_state().is_source();
        water && !config().disable_aether_portal && self.light_aether_portal(pos)
    }

    /// Fills the empty Aether portal frame around a block, in the dimensions the portal joins.
    pub(crate) fn light_aether_portal(&mut self, pos: Pos) -> bool {
        let config = config();
        let Some(family) = AETHER_PORTAL.as_ref().filter(|_| self.name == config.portal_return_dimension || self.name == config.portal_destination_dimension) else {
            return false;
        };
        let Some(shape) = find_empty_portal_shape(family, self, pos, X) else {
            return false;
        };
        create_portal_blocks(family, &shape, self);
        true
    }

    fn check_existence_banned(&mut self, pos: Pos) {
        let state = self.block(pos);
        if state.is_air() {
            return;
        }
        let below = [pos[0], pos[1] - 1, pos[2]];
        let data = recipes();
        let banned = data.mods.bans.iter().any(|ban| ban.bans_block(state, self.block(below), self.biome_id(below)));
        let fate = if banned {
            Fate::Banned
        } else {
            let converts = |recipe: &&calcite_data::block_recipes::BlockConversion| recipe.kind == ConversionKind::Placement && recipe.matches(state, || self.biome_id(pos));
            match data.mods.conversions.iter().find(converts) {
                Some(recipe) => Fate::Converted(recipe.result.result(state)),
                None => return,
            }
        };
        self.queue_aether_event(AetherEvent::Smothered { pos });
        match fate {
            Fate::Banned => {
                self.set_block(pos, block("minecraft:air").default_state(), UPDATE_ALL);
                if state.block().item() != super::NO_ITEM {
                    self.drop_resources(state, pos);
                }
            }
            Fate::Converted(result) => {
                self.set_block(pos, result, UPDATE_ALL);
            }
        }
    }
}
