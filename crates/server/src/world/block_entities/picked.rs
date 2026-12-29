use std::sync::LazyLock;

use calcite_data::{BlockState, CloneRule};
use calcite_items::{ItemStack, Patch, Value};
use calcite_nbt::{Compound, Tag};

use super::{BlockEntity, Data, Pos};
use crate::world::Level;
use crate::world::blocks::item_named;
use crate::world::interaction::value;

const BLOCK_ENTITY_DATA: &str = "minecraft:block_entity_data";
const ID: &str = "id";
const CONTAINER_KEYS: [&str; 5] = ["CustomName", "lock", "Items", "LootTable", "LootTableSeed"];
const TREASURE_KEYS: [&str; 7] = ["CustomName", "lock", "Items", "LootTable", "LootTableSeed", "Locked", "Kind"];
const BASE_CONTAINER_KEYS: [&str; 3] = ["CustomName", "lock", "Items"];
const COMMAND_BLOCK_KEYS: [&str; 3] = ["CustomName", "conditionMet", "powered"];
const BLOCK_STATE: &str = "minecraft:block_state";
const HONEY_LEVEL: &str = "honey_level";
const LIGHT_LEVEL: &str = "level";
const TEST_MODE: &str = "mode";
const STATUE_POSE: &str = "copper_golem_pose";
const PISTON_TYPE: &str = "type";
const STICKY: &str = "sticky";

static PISTON: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:piston"));
static STICKY_PISTON: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:sticky_piston"));
static DECORATED_POT: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:decorated_pot"));

pub fn set_block_state_property(stack: &mut ItemStack, state: BlockState, property: &str) {
    let name = value(state, property).expect("the block has this property");
    stack.set_component(BLOCK_STATE, Value::Map(vec![(Value::String(property.to_owned()), Value::String(name.to_owned()))]));
}

fn single(item: u32) -> ItemStack {
    ItemStack::new(item, 1, Patch::default())
}

impl Level {
    pub fn clone_item_stack(&self, pos: Pos, state: BlockState, include_data: bool) -> ItemStack {
        let block = state.block();
        let with_property = |property: &str| {
            let mut stack = single(block.item());
            set_block_state_property(&mut stack, state, property);
            stack
        };
        match block.clone_rule() {
            CloneRule::Item(item) => single(item),
            CloneRule::PistonHead => single(if value(state, PISTON_TYPE) == Some(STICKY) { *STICKY_PISTON } else { *PISTON }),
            CloneRule::Light => with_property(LIGHT_LEVEL),
            CloneRule::TestBlock => with_property(TEST_MODE),
            CloneRule::Beehive if include_data => with_property(HONEY_LEVEL),
            CloneRule::Beehive => single(block.item()),
            CloneRule::TreasureChest => match self.block_entity(pos) {
                Some(entity) => entity.with_components(single(block.item())),
                None => single(block.item()),
            },
            CloneRule::Banner => match self.block_entity(pos) {
                Some(entity) if matches!(entity.data, Data::Banner(_)) => entity.with_components(single(block.item())),
                _ => single(block.item()),
            },
            CloneRule::CopperGolemStatue => match self.block_entity(pos) {
                Some(entity) if matches!(entity.data, Data::Statue) => {
                    let mut stack = entity.with_components(single(block.item()));
                    set_block_state_property(&mut stack, state, STATUE_POSE);
                    stack
                }
                _ => single(block.item()),
            },
            CloneRule::DecoratedPot => match self.block_entity(pos).map(|entity| &entity.data) {
                Some(Data::Pot(pot)) => {
                    let mut stack = single(*DECORATED_POT);
                    stack.apply_components(&Patch(pot.decorations().into_iter().map(|(id, value)| (id, Some(value))).collect()));
                    stack
                }
                _ => single(block.item()),
            },
        }
    }
}

impl BlockEntity {
    pub fn with_components(&self, mut stack: ItemStack) -> ItemStack {
        self.apply_collected(&mut stack);
        stack
    }

    fn apply_collected(&self, stack: &mut ItemStack) {
        let collected = self.collect_components();
        stack.apply_components(&Patch(collected.into_iter().map(|(id, value)| (id, Some(value))).collect()));
    }

    fn component_keys(&self) -> &'static [&'static str] {
        match &self.data {
            Data::Container(container) if container.treasure.is_some() => &TREASURE_KEYS,
            Data::Container(_) | Data::Hopper(_) | Data::Crafter(_) => &CONTAINER_KEYS,
            Data::Furnace(_) | Data::Brewing(_) | Data::Incubator(_) | Data::Smelter(_) => &BASE_CONTAINER_KEYS,
            Data::Beacon(_) => &["CustomName", "lock"],
            Data::Beehive(_) => &["bees"],
            Data::Campfire(_) | Data::Bookshelf(_) | Data::Shelf(_) => &["Items"],
            Data::Named(_) => &["CustomName"],
            Data::Pot(_) => &["sherds", "item"],
            Data::Banner(_) => &["patterns", "CustomName"],
            Data::Skull(_) => &["profile", "note_block_sound", "custom_name"],
            Data::Sign(_) => &["front_text", "back_text", "is_waxed"],
            Data::CommandBlock(_) => &COMMAND_BLOCK_KEYS,
            _ => &[],
        }
    }

    pub fn copy_onto_picked(&self, stack: &mut ItemStack) {
        let mut tag: Compound = self.save_custom_only();
        for key in self.component_keys().iter().chain(&[ID]) {
            tag.remove(key);
        }
        if tag.is_empty() {
            stack.apply_components(&Patch(vec![(calcite_items::component_id(BLOCK_ENTITY_DATA).expect("vanilla has block entity data"), None)]));
        } else {
            stack.set_component(BLOCK_ENTITY_DATA, Value::Record(vec![Value::Reference(u32::from(self.kind)), Value::Nbt(Tag::Compound(tag.into_java_order()))]));
        }
        self.apply_collected(stack);
    }
}
