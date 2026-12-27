//! The mods' player damage hooks (`registrar.player_damage`), inside `Player.actuallyHurt`.

use calcite_data::{damage_tag_bit, tagged};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_mod_api::{Hand, HeldItem, PlayerDamage};

use super::host;
use crate::game::play::{Arena, DamageSource, PlayListener, item_name};

const ITEMS: &str = "minecraft:item";
const DAMAGE_TYPES: &str = "minecraft:damage_type";
const AIR: &str = "minecraft:air";
const VANILLA: &str = "minecraft:";

fn source_is(source: &DamageSource, tag: &str) -> bool {
    match tag.strip_prefix(VANILLA).and_then(damage_tag_bit) {
        Some(bit) => source.is(bit),
        None => tagged(DAMAGE_TYPES, tag, source.kind as u32),
    }
}

/// The damage left of `amount` after the mods' hooks. Wear they ask for is taken from the held items at once, as
/// `hurtAndBreak` does.
pub(in crate::game) fn player_damage(player: &mut PlayListener, source: &DamageSource, amount: f32, arena: &mut Arena) -> f32 {
    let hooks = host::content::player_damage_hooks();
    let mut amount = amount;
    for hook in hooks {
        let answer = {
            let main = player.held_stack(EquipmentSlot::MainHand);
            let off = player.held_stack(EquipmentSlot::OffHand);
            let in_tag = |stack: Option<&ItemStack>, tag: &str| stack.is_some_and(|stack| tagged(ITEMS, tag, stack.item));
            let main_tagged = |tag: &str| in_tag(main, tag);
            let off_tagged = |tag: &str| in_tag(off, tag);
            let held = |stack: Option<&ItemStack>| stack.map_or(AIR, |stack| item_name(stack.item));
            let blocks = |stack: Option<&ItemStack>| stack.is_some_and(ItemStack::blocks_attacks);
            let source_tagged = |tag: &str| source_is(source, tag);
            let hands = (HeldItem::new(held(main), blocks(main), &main_tagged), HeldItem::new(held(off), blocks(off), &off_tagged));
            let damage = PlayerDamage::new(player.uuid(), amount, player.is_blocking(), hands, &source_tagged);
            hook.call(|hook| hook(&damage))
        };
        let Some(answer) = answer else {
            continue;
        };
        if !answer.amount.is_nan() {
            amount = answer.amount;
        }
        if let Some((hand, wear)) = answer.wear {
            let slot = match hand {
                Hand::Main => EquipmentSlot::MainHand,
                Hand::Off => EquipmentSlot::OffHand,
            };
            player.hurt_held(slot, wear, arena);
        }
    }
    amount
}
