//! The Aether's two menus of the player's own: `AetherAccessoriesMenu`, the inventory with the accessory slots, and
//! `LoreBookMenu`.

use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, Sound};

use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::advancements::Broadcast;
use super::super::chat::{compound, text};
use super::super::chatting::Followup;
use super::super::scores::Scores;
use super::super::slots::equipment_slot_for;
use super::layout::{ACCESSORY_ARMOR_START, ACCESSORY_HOTBAR_START, ACCESSORY_MAIN_START, ACCESSORY_OFFHAND, ACCESSORY_START, Kind, RESULT_SLOT};
use super::moving::armor_index;
use super::Acting;
use crate::game::Shared;
use crate::game::sounds::{PLAYERS, PlacedSound};
use crate::modded::aether::player::{SLOTS, equip_sound};
use crate::outbox::Outbox;

const LAST_ARMOR_SLOT: usize = 16;
const ACCESSORIES_TITLE: &str = "container.crafting";
const LORE_TITLE: &str = "menu.aether.book_of_lore";

impl PlayListener {
    pub(in crate::game) fn open_aether_menu(&mut self, kind: Kind, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let title = compound(vec![("translate", text(if kind == Kind::LoreBook { LORE_TITLE } else { ACCESSORIES_TITLE }))]);
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.open_menu(kind, &title, &mut acting);
        acting.finish(followups);
    }

    /// `ServerPlayer.doCloseContainer`.
    pub(in crate::game) fn close_own_menu(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.do_close_container(&mut acting);
        acting.finish(followups);
    }

    pub(in crate::game) fn take_menu_carried(&mut self) -> Option<ItemStack> {
        self.menus.active_mut().contents.carried.take()
    }

    pub(in crate::game) fn set_menu_carried(&mut self, carried: Option<ItemStack>) {
        self.menus.set_carried(carried);
    }

    /// `LoreExistsPacket.execute`.
    pub(in crate::game) fn set_lore_entry_exists(&mut self, exists: bool) {
        if self.menus.active().kind == Kind::LoreBook {
            self.menus.active_mut().contents.lore_entry_exists = exists;
        }
    }

    /// `LoreInventory.setItem`.
    pub(super) fn lore_placed(&mut self, stack: Option<&ItemStack>, acting: &mut Acting) {
        let Some(stack) = stack.filter(|_| self.menus.active().contents.lore_entry_exists) else {
            return;
        };
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        let (advancements, mut rewards) = self.rewards(acting.commands, acting.shared, board, &mut announcements);
        advancements.lore_entry(stack, &mut rewards);
        acting.others.extend(announcements);
    }

    /// `AccessoryInventory.playEquipSound`, which the player's own client plays for itself.
    pub(super) fn accessory_put_on(&mut self, stack: &ItemStack, acting: &mut Acting) {
        let Some(event) = equip_sound(stack) else {
            return;
        };
        let seed = acting.world_level().sound_seeds.borrow_mut().next_long();
        let sound = Sound { source: PLAYERS, position: self.position(), volume: 1.0, pitch: 1.0, seed };
        let packet = play::sound(event as i32, &sound);
        acting.others.push(Broadcast::Sound(PlacedSound { range: None, level: self.level_index(), position: sound.position, volume: 1.0, packet }));
    }

    /// The accessory slots a shift-clicked stack goes to, each in turn, if it isn't armor for an empty armor slot.
    pub(super) fn empty_accessory_slots(&self, index: usize, clicked: &ItemStack, acting: &Acting) -> Vec<usize> {
        if !(ACCESSORY_MAIN_START..ACCESSORY_OFFHAND).contains(&index) || self.empty_armor_slot(clicked, acting).is_some() {
            return Vec::new();
        }
        (0..SLOTS)
            .filter(|&slot| self.may_wear(slot, clicked) && self.menu_item(acting, ACCESSORY_START + slot).is_none())
            .map(|slot| ACCESSORY_START + slot)
            .collect()
    }

    fn empty_armor_slot(&self, stack: &ItemStack, acting: &Acting) -> Option<usize> {
        let slot = LAST_ARMOR_SLOT - armor_index(equipment_slot_for(stack))?;
        self.menu_item(acting, slot).is_none().then_some(slot)
    }

    pub(super) fn accessories_move(&self, index: usize, clicked: &ItemStack, acting: &Acting) -> (usize, usize, bool) {
        match index {
            RESULT_SLOT => (ACCESSORY_MAIN_START, ACCESSORY_OFFHAND, true),
            _ if index < ACCESSORY_MAIN_START => (ACCESSORY_MAIN_START, ACCESSORY_OFFHAND, false),
            _ if let Some(armor) = self.empty_armor_slot(clicked, acting) => (armor, armor + 1, false),
            _ if equipment_slot_for(clicked) == EquipmentSlot::OffHand && self.menu_item(acting, ACCESSORY_OFFHAND).is_none() => (ACCESSORY_OFFHAND, ACCESSORY_OFFHAND + 1, false),
            _ if index < ACCESSORY_HOTBAR_START => (ACCESSORY_HOTBAR_START, ACCESSORY_OFFHAND, false),
            _ if index < ACCESSORY_OFFHAND => (ACCESSORY_MAIN_START, ACCESSORY_HOTBAR_START, false),
            _ => (ACCESSORY_MAIN_START, ACCESSORY_OFFHAND, false),
        }
    }
}

const _: () = assert!(ACCESSORY_START + SLOTS == ACCESSORY_ARMOR_START);
