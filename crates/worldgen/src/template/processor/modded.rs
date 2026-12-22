//! Structure processors that mods add: Friends & Foes' (`com.faboslav.friendsandfoes.common.world.processor`) and its
//! Beekeeper Hut's. Block processors work on a block of the template; entity processors work on the template's
//! entities, which Friends & Foes places itself when a piece has any (`template::entities::place_processed`).

use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::{Context, Processed, TagRef, positional};
use crate::feature::LevelReader;

const BREWING_STAND: &str = "minecraft:brewing_stand";
const ITEM_FRAME: &str = "minecraft:item_frame";
const ARMOR_STAND: &str = "minecraft:armor_stand";
const POTION: &str = "minecraft:potion";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const BREWING_INPUT_SLOT: i8 = 3;
const ARMOR_CHANCE: f32 = 0.33;
const ITEM_ROTATIONS: i32 = 8;
const MORE_POTIONS_CHANCE: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityProcessor {
    /// `IllusionerShackItemFrameProcessor`: frames hold a water bottle, turned at random.
    ShackItemFrame,
    /// `IceologerCabinArmorStandProcessor` and Beekeeper Hut's `BeekeeperHutArmorStandProcessor`: a leather cap, and
    /// each other piece of leather armour a third of the time.
    ArmorStand,
    /// Beekeeper Hut's `BeekeeperHutItemFrameProcessor`: frames turned at random.
    HutItemFrame,
}

/// `CitadelBottomProcessor.processBlock`. While generating, a block outside the region's center chunk stays as the
/// template has it; otherwise it becomes the output, and the output fills the air and fluid below it down to solid
/// ground, written straight into the chunk.
pub fn citadel_bottom<L: LevelReader, R: RandomSource>(context: &mut Context<L, R>, target: Block, output: BlockState, info: Processed) -> Processed {
    if info.state.block() != target {
        return info;
    }
    let [x, mut y, z] = info.pos;
    if context.level.generating_center().is_some_and(|center| center != [x >> 4, z >> 4]) {
        return info;
    }
    let (bottom, top) = (context.level.min_y(), context.level.max_y());
    y -= 1;
    let mut below = context.level.block([x, y, z]);
    while y > bottom && y < top && (below.is_air() || !context.level.fluid([x, y, z]).is_empty()) {
        context.level.set_chunk_block([x, y, z], output);
        y -= 1;
        below = context.level.block([x, y, z]);
    }
    Processed { state: output, ..info }
}

/// `IllusionerShackBrewingStandProcessor.processBlock`: a brewing stand's items get an ingredient and one to three
/// potions of night vision or invisibility. Only a stand whose template has an item list keeps them, as F&F's
/// `getListOrEmpty` hands any other an unattached list; the draws happen either way.
pub fn shack_brewing_stand<L: LevelReader, R: RandomSource>(context: &mut Context<L, R>, info: Processed) -> Processed {
    if info.state.block().name() != BREWING_STAND {
        return info;
    }
    let Some(mut tag) = info.tag.clone().into_owned(context.template) else {
        return info;
    };
    // `StructurePlaceSettings.getRandom`: the placement's own random, or one seeded from the position.
    let added = match context.random.as_deref_mut() {
        Some(random) => brewing_items(random),
        None => brewing_items(&mut positional(info.pos)),
    };
    if let Some(Tag::List(items)) = tag.get_mut("Items") {
        items.extend(added);
    }
    Processed { tag: TagRef::Owned(Box::new(tag)), ..info }
}

fn brewing_items(random: &mut impl RandomSource) -> Vec<Tag> {
    let (input, potion) = if random.next_int_bounded(2) == 0 {
        ("minecraft:golden_carrot", "minecraft:night_vision")
    } else {
        ("minecraft:fermented_spider_eye", "minecraft:invisibility")
    };
    let count = random.next_int_bounded(1) + 2;
    let mut items = vec![stack(BREWING_INPUT_SLOT, input, count, None), stack(1, POTION, 1, Some(potion))];
    if random.next_float() < MORE_POTIONS_CHANCE {
        items.push(stack(0, POTION, 1, Some(potion)));
    }
    if random.next_float() < MORE_POTIONS_CHANCE {
        items.push(stack(2, POTION, 1, Some(potion)));
    }
    items
}

fn stack(slot: i8, id: &str, count: i32, potion: Option<&str>) -> Tag {
    let mut item = Compound::new();
    item.insert("Slot".to_owned(), Tag::Byte(slot));
    item.insert("id".to_owned(), Tag::String(id.to_owned()));
    item.insert("count".to_owned(), Tag::Int(count));
    if let Some(potion) = potion {
        item.insert("components".to_owned(), Tag::Compound(potion_components(potion)));
    }
    Tag::Compound(item)
}

fn potion_components(potion: &str) -> Compound {
    let mut contents = Compound::new();
    contents.insert("potion".to_owned(), Tag::String(potion.to_owned()));
    let mut components = Compound::new();
    components.insert(POTION_CONTENTS.to_owned(), Tag::Compound(contents));
    components
}

fn leather(id: &str) -> Tag {
    let mut item = Compound::new();
    item.insert("id".to_owned(), Tag::String(id.to_owned()));
    item.insert("count".to_owned(), Tag::Int(1));
    Tag::Compound(item)
}

impl EntityProcessor {
    /// `processEntity`, for an entity at `block_pos` in the world, with the tag the earlier processors left. Without the
    /// placement's own random, each draws from one seeded from that position.
    pub fn process<R: RandomSource>(self, tag: &Compound, block_pos: [i32; 3], random: Option<&mut R>) -> Compound {
        match random {
            Some(random) => self.apply(tag, random),
            None => self.apply(tag, &mut positional(block_pos)),
        }
    }

    fn apply(self, tag: &Compound, random: &mut impl RandomSource) -> Compound {
        let id = tag.string("id").unwrap_or("");
        let mut tag = tag.clone();
        match self {
            EntityProcessor::ShackItemFrame if id == ITEM_FRAME => {
                if let Some(Tag::Compound(item)) = tag.get_mut("Item") {
                    item.insert("id".to_owned(), Tag::String(POTION.to_owned()));
                    item.insert("components".to_owned(), Tag::Compound(potion_components("minecraft:water")));
                }
                tag.insert("ItemRotation".to_owned(), Tag::Byte(random.next_int_bounded(ITEM_ROTATIONS) as i8));
            }
            EntityProcessor::HutItemFrame if id == ITEM_FRAME => {
                tag.insert("ItemRotation".to_owned(), Tag::Byte(random.next_int_bounded(ITEM_ROTATIONS) as i8));
            }
            EntityProcessor::ArmorStand if id == ARMOR_STAND => {
                let mut equipment = match tag.get("equipment") {
                    Some(Tag::Compound(equipment)) => equipment.clone(),
                    _ => Compound::new(),
                };
                for (slot, piece) in [("feet", "minecraft:leather_boots"), ("legs", "minecraft:leather_leggings"), ("chest", "minecraft:leather_chestplate")] {
                    if random.next_float() < ARMOR_CHANCE {
                        equipment.insert(slot.to_owned(), leather(piece));
                    }
                }
                equipment.insert("head".to_owned(), leather("minecraft:leather_helmet"));
                tag.insert("equipment".to_owned(), Tag::Compound(equipment));
            }
            _ => {}
        }
        tag
    }
}
