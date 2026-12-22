//! Friends & Foes' copper buttons, used without an item (`OnUseOxidizable.onOxidizableUse`): honeycomb in either hand
//! waxes the button, an axe in either hand takes the wax off or scrapes off a stage of oxidation, and otherwise the
//! button is pressed as any button is. The held item's own use, which F&F tries next, has no transform for these
//! blocks, so it passes.

use calcite_data::BlockState;
use calcite_items::{EquipmentSlot, ItemStack, item_tag};
use calcite_protocol::play::BlockHit;

use super::PlayListener;
use super::block_item::Used;
use super::placing::interact_animation;
use super::scores::Scores;
use super::sight::Signal;
use super::swing::{MAIN_HAND, OFF_HAND};
use super::transforming::{WAX_ON_EVENT, wax_event};
use super::wear::Wear;
use crate::game::Shared;
use crate::outbox::Outbox;
use crate::world::blocks::{UPDATE_ALL_IMMEDIATE, item_named};
use crate::world::game_events::{BLOCK_CHANGE, Context};
use crate::world::modded::friendsandfoes::{scraped, unwaxed, waxed};

const HONEYCOMB: &str = "minecraft:honeycomb";
const AXES: &str = "minecraft:axes";
const WAX_ON: &str = "minecraft:husbandry/wax_on";
const WAX_OFF: &str = "minecraft:husbandry/wax_off";
const AXE_WAX_OFF: &str = "minecraft:item.axe.wax_off";
const AXE_SCRAPE: &str = "minecraft:item.axe.scrape";
const WAX_OFF_EVENT: i32 = 3004;
const SCRAPE_EVENT: i32 = 3005;

enum Tool {
    Honeycomb,
    Axe,
}

fn tool_of(stack: &ItemStack) -> Option<Tool> {
    if stack.item == item_named(HONEYCOMB) {
        Some(Tool::Honeycomb)
    } else if item_tag(AXES).is_some_and(|axes| axes.contains(&stack.item)) {
        Some(Tool::Axe)
    } else {
        None
    }
}

impl PlayListener {
    /// The main hand first, then the off hand: the first that changes the button swings, seen by the others.
    pub(super) fn use_copper_button(&mut self, state: BlockState, hit: BlockHit, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> Option<Used> {
        for (hand, slot) in [(MAIN_HAND, EquipmentSlot::MainHand), (OFF_HAND, EquipmentSlot::OffHand)] {
            let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
                continue;
            };
            let Some(tool) = tool_of(&stack) else {
                continue;
            };
            if self.change_copper_button(state, hit, (&stack, slot, tool), commands, shared, scores) {
                self.swing_to(commands, hand, interact_animation(Some(&stack)), false);
                return Some(Used::Success { to_self: false });
            }
        }
        None
    }

    /// `OnUseOxidizable.onOxidizableUseHand`, for a hand holding honeycomb or an axe.
    fn change_copper_button(
        &mut self,
        state: BlockState,
        hit: BlockHit,
        (stack, slot, tool): (&ItemStack, EquipmentSlot, Tool),
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> bool {
        let pos = hit.pos;
        let mut effects = Vec::new();
        let (changed, advancement) = match tool {
            Tool::Honeycomb => {
                let Some(changed) = waxed(state) else {
                    return false;
                };
                self.item_used_on_block(pos, stack, commands, shared, scores.board);
                self.grant_named_advancement(WAX_ON, commands, shared, scores);
                if !self.is_creative() {
                    let mut kept = stack.clone();
                    kept.count -= 1;
                    self.inventory.set_item_by_slot(slot, (kept.count > 0).then_some(kept));
                }
                (changed, None)
            }
            Tool::Axe => {
                let level = &shared.world.levels[self.level];
                let (changed, sound, event) = match (unwaxed(state), scraped(state)) {
                    (Some(changed), _) => (changed, AXE_WAX_OFF, WAX_OFF_EVENT),
                    (None, Some(changed)) => (changed, AXE_SCRAPE, SCRAPE_EVENT),
                    (None, None) => return false,
                };
                effects.push(level.sound_effect(crate::world::blocks::sound_event(sound), pos, 1.0, 1.0));
                effects.push(wax_event(event, pos));
                self.item_used_on_block(pos, stack, commands, shared, scores.board);
                (changed, Some(WAX_OFF))
            }
        };
        if let Some(advancement) = advancement {
            self.grant_named_advancement(advancement, commands, shared, scores);
        }
        let source = Some(self.vibration_source());
        let level = &mut shared.world.levels[self.level];
        level.set_block(pos, changed, UPDATE_ALL_IMMEDIATE);
        level.drain_events(&mut effects);
        level.block_game_event(BLOCK_CHANGE, pos, Context::of(source, Some(changed)));
        if advancement.is_none() {
            effects.push(wax_event(WAX_ON_EVENT, pos));
        } else if !self.has_infinite_materials() {
            self.hurt_equipped(slot, 1, &mut Wear { shared, commands, scores });
        }
        self.apply_effects(commands, effects);
        true
    }

    /// `AdvancementHelper.triggerWaxAdvancement`: every criterion the player still lacks.
    fn grant_named_advancement(&mut self, name: &str, commands: &Outbox, shared: &Shared, scores: &mut Scores) {
        let mut announcements = Vec::new();
        let (advancements, mut rewards) = self.rewards(commands, shared, scores.board, &mut announcements);
        if let Some(advancement) = advancements.id_of(name) {
            advancements.grant(advancement, &mut rewards);
        }
        for announcement in announcements {
            self.signal(Signal::Announce(announcement));
        }
    }
}
