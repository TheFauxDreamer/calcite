use crate::outbox::Outbox;
use calcite_items::EquipmentSlot;


use super::{Arena, PlayListener};
use super::buckets::Filled;
use super::chatting::Followup;
use super::scores::Scores;
use super::swing::OFF_HAND;
use super::wear::Wear;
use crate::game::Shared;
use crate::game::entities::mob::Held;
use crate::world::interaction::FillRule;

pub struct MobUse<'a, 'b> {
    pub shared: &'a mut Shared,
    pub commands: &'a Outbox,
    pub followups: &'a mut Vec<Followup>,
    pub scores: &'a mut Scores<'b>,
}

impl PlayListener {
    pub fn bucketed_mob(&mut self, main_hand: bool, bucket: calcite_items::ItemStack, followups: &mut Vec<Followup>, arena: &mut Arena) {
        let slot = if main_hand { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand };
        let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
            return;
        };
        let seen = self.fill_held(stack, bucket, FillRule::Unlimited, slot, (arena.commands, followups));
        self.trigger(arena, |advancements, rewards| advancements.filled_bucket(&seen, rewards));
    }

    pub fn apply_mob_use(&mut self, hand: i32, held: Held, using: &mut MobUse) {
        let slot = if hand == OFF_HAND { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
        if let Held::Swapped(stack) = held {
            self.inventory.set_item_by_slot(slot, stack);
            return;
        }
        if let Held::Given(mut stack) = held {
            self.add_item(&mut stack);
            return;
        }
        if let Held::SwappedAndGiven(left, mut given) = held {
            self.inventory.set_item_by_slot(slot, left);
            self.add_item(&mut given);
            return;
        }
        let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
            return;
        };
        let infinite = self.has_infinite_materials();
        match held {
            Held::Kept | Held::Free | Held::Swapped(_) | Held::Given(_) | Held::SwappedAndGiven(..) => {}
            Held::Consumed => {
                if !infinite {
                    self.consume_held(hand);
                }
            }
            Held::ConsumedCount(count) => {
                if !infinite {
                    for _ in 0..count {
                        self.consume_held(hand);
                    }
                }
            }
            Held::Filled { result, limit_creative } => {
                self.fill_held(stack, result, if limit_creative { FillRule::Limited } else { FillRule::Unlimited }, slot, (using.commands, using.followups));
            }
            Held::Used => self.use_held(hand, slot, &stack, using.commands),
            Held::Worn => self.wear_held(stack, 1, slot, using),
            Held::WornBy(amount) => self.wear_held(stack, amount, slot, using),
            Held::SpentThenUsed { worn } => {
                if worn {
                    self.wear_held(stack, 1, slot, using);
                } else if !infinite {
                    self.consume_held(hand);
                }
                let left = self.inventory.item_by_slot(slot).cloned().unwrap_or_else(calcite_items::ItemStack::empty);
                self.award_item_used(left.type_item(), using.commands, using.scores);
            }
        }
    }

    fn use_held(&mut self, hand: i32, slot: EquipmentSlot, stack: &calcite_items::ItemStack, commands: &Outbox) {
        let infinite = self.has_infinite_materials();
        if !infinite {
            self.consume_held(hand);
        }
        let Some(remainder) = stack.use_remainder() else {
            return;
        };
        let used = stack.copy_with_count(if infinite { stack.count } else { stack.count - 1 });
        if let Some(remainder) = self.convert_into_remainder(&used, stack.count, remainder, commands) {
            self.inventory.set_item_by_slot(slot, Some(remainder));
        }
    }

    fn fill_held(
        &mut self,
        stack: calcite_items::ItemStack,
        result: calcite_items::ItemStack,
        rule: FillRule,
        slot: EquipmentSlot,
        (commands, followups): (&Outbox, &mut Vec<Followup>),
    ) -> calcite_items::ItemStack {
        let count = stack.count;
        let infinite = self.has_infinite_materials();
        let (filled, seen) = self.filled_result_with(stack, result, rule, commands, followups);
        let left = match filled {
            Filled::Kept(mut kept) => {
                if infinite {
                    kept.count = count;
                }
                kept
            }
            Filled::Transformed(filled) => filled,
            Filled::Pass | Filled::Fail => return seen,
        };
        self.inventory.set_item_by_slot(slot, Some(left));
        seen
    }

    fn wear_held(&mut self, mut stack: calcite_items::ItemStack, amount: i32, slot: EquipmentSlot, using: &mut MobUse) {
        self.hurt_and_break(&mut stack, amount, slot, &mut Wear { shared: using.shared, commands: using.commands, scores: using.scores });
        self.inventory.set_item_by_slot(slot, Some(stack).filter(|stack| !stack.is_empty()));
    }
}
