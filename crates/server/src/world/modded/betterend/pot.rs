//! The flower pot (`FlowerPotBlockEntity`), which holds a soil and a plant on it.

use calcite_data::{BetterEndBlock, Block, UseItemRule};
use calcite_nbt::{Compound, Tag};

use super::super::super::Level;
use super::super::super::block_entities::Data;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::with;

const PLANT: &str = "plant";
const SOIL: &str = "soil";
const POT_LIGHT: &str = "pot_light";
const LIGHT_STEP: u8 = 5;

/// Blocks by their id, which need not exist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowerPot {
    pub plant: Option<String>,
    pub soil: Option<String>,
}

impl FlowerPot {
    pub fn load(tag: &Compound) -> FlowerPot {
        let key = |name: &str| tag.string(name).and_then(calcite_data::identifier::parse);
        FlowerPot { plant: key(PLANT), soil: key(SOIL) }
    }

    pub fn save(&self, tag: &mut Compound) {
        for (name, key) in [(PLANT, &self.plant), (SOIL, &self.soil)] {
            if let Some(key) = key {
                tag.insert(name.to_owned(), Tag::String(key.clone()));
            }
        }
    }

    pub fn plant_block(&self) -> Option<Block> {
        self.plant.as_deref().and_then(Block::from_name)
    }

    pub fn soil_block(&self) -> Option<Block> {
        self.soil.as_deref().and_then(Block::from_name)
    }
}

impl Level {
    pub fn end_flower_pot(&self, pos: Pos) -> Option<&FlowerPot> {
        match self.block_entity(pos).map(|entity| &entity.data) {
            Some(Data::EndFlowerPot(pot)) => Some(pot),
            _ => None,
        }
    }

    pub fn change_end_flower_pot(&mut self, pos: Pos, change: impl FnOnce(&mut FlowerPot)) {
        if let Some(Data::EndFlowerPot(pot)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            change(pot);
            self.end_flower_pot_set_changed(pos);
        }
    }

    /// `FlowerPotBlockEntity.setChanged`.
    pub(in crate::world) fn end_flower_pot_set_changed(&mut self, pos: Pos) {
        let state = self.block(pos);
        if state.block().use_item_rule() == UseItemRule::BetterEnd(BetterEndBlock::FlowerPotBlock) {
            let light = self.end_flower_pot(pos).and_then(FlowerPot::plant_block).map_or(0, |plant| plant.default_state().light().emission() / LIGHT_STEP);
            self.set_block(pos, with(state, POT_LIGHT, &light.to_string()), UPDATE_ALL);
            self.send_block_updated(pos);
        }
        self.mark_block_entity_changed(pos);
    }
}
