//! The pedestals (`PedestalBlock`, `PedestalBlockEntity` and the infusion and eternal ones built on them).

use calcite_data::{BetterEndBlock, BlockState, Direction, UseItemRule};
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};
use calcite_worldgen::feature::betterend::pedestal_holds_items;

use super::super::super::Level;
use super::super::super::block_entities::{Container, Data};
use super::super::super::blocks::{Pos, UPDATE_ALL, item_named};
use super::super::super::interaction::{value, with_bool};
use super::above;

const ACTIVE_ITEM: &str = "active_item";
const RITUAL: &str = "ritual";
const HAS_ITEM: &str = "has_item";
const HAS_LIGHT: &str = "has_light";
const STATE: &str = "state";
const PILLAR: &str = "pillar";
const ETERNAL_CRYSTAL: &str = "betterend:eternal_crystal";
const SIDES: [Direction; 4] = [Direction::North, Direction::South, Direction::West, Direction::East];

/// `PedestalBlockEntity`: the one item on it, and what the ritual around an infusion or eternal pedestal keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Pedestal {
    pub items: Container,
    pub ritual: Option<Compound>,
}

impl Pedestal {
    /// An infusion pedestal links its ritual as soon as it is in a level.
    pub fn new(infusion: bool) -> Pedestal {
        Pedestal { items: Container::new(1, false), ritual: infusion.then(Compound::new) }
    }

    pub fn load(&self, tag: &Compound) -> Pedestal {
        let mut pedestal = Pedestal { items: Container::new(1, false), ritual: self.ritual.clone() };
        pedestal.items.items[0] = tag.get(ACTIVE_ITEM).and_then(ItemStack::decode).filter(|stack| !stack.is_empty());
        if let Some(Tag::Compound(ritual)) = tag.get(RITUAL) {
            pedestal.ritual = Some(ritual.clone());
        }
        pedestal
    }

    pub fn save(&self, tag: &mut Compound) {
        if let Some(ritual) = &self.ritual {
            tag.insert(RITUAL.to_owned(), Tag::Compound(ritual.clone()));
        }
        if let Some(item) = self.item() {
            tag.insert(ACTIVE_ITEM.to_owned(), item.encode());
        }
    }

    pub fn item(&self) -> Option<&ItemStack> {
        self.items.items[0].as_ref().filter(|stack| !stack.is_empty())
    }
}

/// `instanceof PedestalBlock`.
pub(super) fn is_pedestal(state: BlockState) -> bool {
    matches!(state.block().use_item_rule(), UseItemRule::BetterEnd(BetterEndBlock::PedestalBlock | BetterEndBlock::InfusionPedestal))
}

/// `InfusionRitual.PEDESTALS_MAP`.
const RING: [[i32; 2]; 8] = [[0, 3], [2, 2], [3, 0], [2, -2], [0, -3], [-2, -2], [-3, 0], [-2, 2]];

/// `InfusionRitual.allSocketsPresent`.
pub fn ritual_ring_complete(level: &Level, [x, y, z]: Pos) -> bool {
    RING.iter().all(|[dx, dz]| is_pedestal(level.block([x + dx, y, z - dz])))
}

impl Level {
    pub fn pedestal(&self, pos: Pos) -> Option<&Pedestal> {
        match self.block_entity(pos).map(|entity| &entity.data) {
            Some(Data::Pedestal(pedestal)) => Some(pedestal),
            _ => None,
        }
    }

    /// `PedestalBlockEntity.setItem`, which takes one of the stack.
    pub fn set_pedestal_item(&mut self, pos: Pos, stack: Option<ItemStack>) {
        if let Some(Data::Pedestal(pedestal)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            pedestal.items.items[0] = stack.filter(|stack| !stack.is_empty()).map(|stack| stack.copy_with_count(1));
        }
        self.pedestal_set_changed(pos);
    }

    /// `PedestalBlockEntity.removeItemNoUpdate`.
    pub fn take_pedestal_item(&mut self, pos: Pos) -> Option<ItemStack> {
        let stored = match self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            Some(Data::Pedestal(pedestal)) => pedestal.items.items[0].take(),
            _ => return None,
        };
        self.pedestal_set_changed(pos);
        stored.filter(|stack| !stack.is_empty())
    }

    /// `PedestalBlockEntity.setChanged`.
    pub(in crate::world) fn pedestal_set_changed(&mut self, pos: Pos) {
        let Some(item) = self.pedestal(pos).map(|pedestal| pedestal.item().map(|stack| stack.item)) else {
            return;
        };
        let state = self.block(pos);
        if is_pedestal(state) {
            let state = with_bool(state, HAS_ITEM, item.is_some());
            let state = with_bool(state, HAS_LIGHT, item == Some(item_named(ETERNAL_CRYSTAL)));
            self.set_block(pos, state, UPDATE_ALL);
        }
        self.mark_block_entity_changed(pos);
    }

    /// `PedestalBlock.moveStoredStack`: what lay on a pedestal that something now stands on goes to the top of the
    /// stack. The mod means the pedestal up there, but asks the old one, which has just been emptied and takes it back.
    pub(in crate::world) fn move_stored_stack(&mut self, pos: Pos, state: BlockState) {
        let Some(stack) = self.take_pedestal_item(pos) else {
            return;
        };
        let mut top = above(pos);
        loop {
            let there = self.block(top);
            if there.block() != state.block() {
                break;
            }
            if value(there, STATE) == Some(PILLAR) {
                top = above(top);
                continue;
            }
            if !pedestal_holds_items(there) {
                break;
            }
            self.set_pedestal_item(pos, Some(stack));
            return;
        }
        let spot = self.stored_stack_drop_pos(top);
        self.pop_resource(spot, stack);
    }

    fn stored_stack_drop_pos(&self, mut pos: Pos) -> Pos {
        loop {
            if self.block(pos).is_air() {
                return pos;
            }
            if self.block(above(pos)).is_air() {
                return above(pos);
            }
            if let Some(side) = SIDES.into_iter().map(|side| side.relative(pos)).find(|side| self.block(*side).is_air()) {
                return side;
            }
            pos = above(pos);
        }
    }
}
