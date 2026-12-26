//! Simple Backpacks' `BackpackMenu` and `BackpackContainer`: a chest screen over the `container` component of the
//! backpack in the player's hand. The original writes to the held stack itself; here the contents are a copy, written
//! back after every click, and only while the hand still holds the stack as it was last written.

use calcite_data::ContainerKind;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::advancements::Broadcast;
use super::super::item_use::{UseOrigin, UseResult};
use super::layout::{Kind, OFFHAND_CONTAINER_SLOT};
use super::{Acting, matches};
use crate::game::item_display::hover_name;
use crate::game::sounds::{PLAYERS, PlacedSound, SoundEvent, sound_packet};
use crate::game::{Shared, send};
use crate::modded::backpacks;

const COLUMNS: usize = 9;
const LEATHER: SoundEvent = SoundEvent { name: "minecraft:item.armor.equip_leather", source: PLAYERS };
const VOLUME: f32 = 0.8;
const OPEN_PITCH: f32 = 1.0;
const CLOSE_PITCH: f32 = 0.85;

#[derive(Default)]
pub(super) struct OpenBackpack {
    pub items: Vec<Option<ItemStack>>,
    /// The backpack as last read or written.
    stack: Option<ItemStack>,
}

fn stored(stack: &ItemStack) -> Vec<ItemStack> {
    stack.container_items(ContainerKind::Container).unwrap_or_default()
}

fn store(stack: &mut ItemStack, items: &[Option<ItemStack>]) {
    let empty = stack.copy_with_count(0);
    let items = items.iter().map(|item| item.as_ref().unwrap_or(&empty).clone()).collect();
    stack.set_container_items(ContainerKind::Container, items).expect("a container takes any items");
}

impl OpenBackpack {
    pub fn read(stack: Option<&ItemStack>, size: usize) -> OpenBackpack {
        let mut items: Vec<Option<ItemStack>> = stack.map(stored).unwrap_or_default().into_iter().map(|item| super::present(Some(item))).collect();
        items.resize(size, None);
        OpenBackpack { items, stack: stack.cloned() }
    }
}

impl PlayListener {
    /// `BackpackItem.use`.
    pub(in super::super) fn open_backpack(&mut self, stack: &mut ItemStack, hand: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        let Some(rows) = backpacks::rows(stack.item).filter(|_| stack.count == 1) else {
            return UseResult::Fail;
        };
        let slot = match hand {
            EquipmentSlot::OffHand => OFFHAND_CONTAINER_SLOT,
            _ => self.inventory.selected_slot() as usize,
        };
        let mut acting = Acting::new(origin.commands, false, origin.shared, origin.scores, self.level);
        self.return_overflow(stack, slot, rows * COLUMNS, &mut acting);
        self.play_leather(OPEN_PITCH, &mut acting);
        self.open_menu(Kind::Backpack { rows, slot }, &hover_name(stack), &mut acting);
        acting.finish(origin.followups);
        UseResult::CONSUME
    }

    /// `BackpackContainer.returnOverflow`: items past the last slot, as commands can put there, go to the player.
    fn return_overflow(&mut self, stack: &mut ItemStack, slot: usize, size: usize, acting: &mut Acting) {
        let mut items = stored(stack);
        if items.len() <= size {
            return;
        }
        let overflow = items.split_off(size);
        let items: Vec<Option<ItemStack>> = items.into_iter().map(Some).collect();
        store(stack, &items);
        self.inventory.set(slot, Some(stack.clone()));
        for item in overflow.into_iter().filter(|item| !item.is_empty()) {
            self.place_back(item, acting);
        }
    }

    /// `BackpackContainer.stillValid`: the hand the backpack was opened from still holds it.
    pub(super) fn backpack_still_valid(&self, slot: usize) -> bool {
        let held = slot == OFFHAND_CONTAINER_SLOT || slot == self.inventory.selected_slot() as usize;
        held && self.holds_open_backpack(slot)
    }

    fn holds_open_backpack(&self, slot: usize) -> bool {
        let held = self.inventory.get(slot);
        held.is_some_and(|stack| stack.count == 1) && matches(held, self.menus.active().contents.backpack.stack.as_ref())
    }

    /// `BackpackContainer.setChanged`. A backpack that left its slot was last written before it did, so it needs nothing.
    pub(super) fn save_backpack(&mut self) {
        let Kind::Backpack { slot, .. } = self.menus.active().kind else {
            return;
        };
        if !self.holds_open_backpack(slot) {
            return;
        }
        let open = &mut self.menus.active_mut().contents.backpack;
        let Some(stack) = &mut open.stack else {
            return;
        };
        store(stack, &open.items);
        let written = stack.clone();
        self.inventory.set(slot, Some(written));
    }

    fn leather(&self, pitch: f32, shared: &Shared) -> PlacedSound {
        let position = self.position();
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let packet = sound_packet(&LEATHER, position, VOLUME, pitch, seed);
        PlacedSound { range: None, level: self.level, position, volume: VOLUME, packet }
    }

    fn play_leather(&self, pitch: f32, acting: &mut Acting) {
        let sound = self.leather(pitch, acting.shared);
        send(acting.commands, sound.packet.clone());
        acting.others.push(Broadcast::Sound(sound));
    }

    pub(super) fn backpack_closed(&mut self, acting: &mut Acting) {
        self.play_leather(CLOSE_PITCH, acting);
    }

    /// The sound the others hear when a player leaves with a backpack open.
    pub(in crate::game) fn leaving_backpack_sound(&self, shared: &Shared) -> Option<Broadcast> {
        let Some(Kind::Backpack { .. }) = self.menus.open_kind() else {
            return None;
        };
        Some(Broadcast::Sound(self.leather(CLOSE_PITCH, shared)))
    }
}
