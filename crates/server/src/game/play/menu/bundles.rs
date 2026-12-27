use calcite_data::item_interaction;
use calcite_items::{Bundle, ItemStack, can_be_in_bundle};
use calcite_protocol::play::{self, Sound};
use calcite_random::RandomSource;

use super::super::PlayListener;
use super::super::advancements::Broadcast;
use super::super::item_use::bundle::{INSERT, INSERT_FAIL, REMOVE_ONE};
use super::layout::Kind;
use super::stations::Station;
use super::{Acting, present};
use crate::game::sounds::{PLAYERS, PlacedSound, sound_id};

const NO_SELECTION: i32 = -1;
const BUNDLE_VOLUME: f32 = 0.8;
const PITCH_MIN: f32 = 0.8;
const PITCH_SPREAD: f32 = 0.4;

fn clicks_like_bundle(stack: &ItemStack) -> bool {
    let rules = item_interaction(stack.item);
    rules.enabled && rules.bundle_clicks
}

impl PlayListener {
    pub(super) fn bundle_click(&mut self, index: usize, primary: bool, acting: &mut Acting) -> Result<bool, &'static str> {
        if let Some(carried) = self.menus.carried().cloned().filter(clicks_like_bundle)
            && self.bundle_stacked_on_other(carried, index, primary, acting)?
        {
            return Ok(true);
        }
        match self.menu_item(acting, index).cloned().filter(clicks_like_bundle) {
            Some(clicked) => self.other_stacked_on_bundle(clicked, index, primary, acting),
            None => Ok(false),
        }
    }

    fn bundle_stacked_on_other(&mut self, mut carried: ItemStack, index: usize, primary: bool, acting: &mut Acting) -> Result<bool, &'static str> {
        let Some(mut bundle) = carried.bundle() else {
            return Ok(false);
        };
        let other = self.menu_item(acting, index).cloned();
        match other {
            Some(_) if primary => {
                let sound = if self.transfer_into_bundle(&mut bundle, index, acting)? > 0 { INSERT } else { INSERT_FAIL };
                self.play_bundle_sound(sound, acting);
            }
            None if !primary => {
                if let Some(removed) = bundle.remove_one()? {
                    match self.safe_insert(index, removed, i32::MAX, acting) {
                        Some(mut remainder) => {
                            bundle.try_insert(&mut remainder)?;
                        }
                        None => self.play_bundle_sound(REMOVE_ONE, acting),
                    }
                }
            }
            _ => return Ok(false),
        }
        carried.set_bundle(bundle)?;
        self.menus.set_carried(Some(carried));
        self.bundle_slots_changed(acting);
        Ok(true)
    }

    fn transfer_into_bundle(&mut self, bundle: &mut Bundle, index: usize, acting: &mut Acting) -> Result<i32, &'static str> {
        let Some(other) = self.menu_item(acting, index).cloned() else {
            return Ok(0);
        };
        let Some(weight) = Bundle::weight_of(&other) else {
            return Ok(0);
        };
        let max = bundle.max_amount_to_add(weight)?;
        if !can_be_in_bundle(&other) {
            return Ok(0);
        }
        match self.safe_take(index, other.count, max, acting) {
            Some(mut taken) => bundle.try_insert(&mut taken),
            None => Ok(0),
        }
    }

    fn other_stacked_on_bundle(&mut self, mut clicked: ItemStack, index: usize, primary: bool, acting: &mut Acting) -> Result<bool, &'static str> {
        let carried = self.menus.carried().cloned();
        if primary && carried.is_none() {
            self.toggle_bundle_in_slot(index, NO_SELECTION, acting)?;
            return Ok(false);
        }
        let Some(mut bundle) = clicked.bundle() else {
            return Ok(false);
        };
        match carried {
            Some(mut carried) if primary => {
                let inserted = if self.allow_modification(acting, index) { bundle.try_insert(&mut carried)? } else { 0 };
                self.play_bundle_sound(if inserted > 0 { INSERT } else { INSERT_FAIL }, acting);
                self.menus.set_carried(present(Some(carried)));
            }
            None if !primary => {
                if self.allow_modification(acting, index)
                    && let Some(removed) = bundle.remove_one()?
                {
                    self.play_bundle_sound(REMOVE_ONE, acting);
                    self.menus.set_carried(Some(removed));
                }
            }
            _ => {
                self.toggle_bundle_in_slot(index, NO_SELECTION, acting)?;
                return Ok(false);
            }
        }
        clicked.set_bundle(bundle)?;
        self.put_menu_item(index, Some(clicked), acting);
        self.bundle_slots_changed(acting);
        Ok(true)
    }

    pub(super) fn toggle_bundle_in_slot(&mut self, index: usize, selected: i32, acting: &mut Acting) -> Result<(), &'static str> {
        match self.menu_item_mut(acting, index) {
            Some(stack) => stack.toggle_bundle_selection(selected),
            None => Ok(()),
        }
    }

    fn play_bundle_sound(&mut self, sound: &str, acting: &mut Acting) {
        let volume = if sound == INSERT_FAIL { 1.0 } else { BUNDLE_VOLUME };
        let level = acting.world_level_mut();
        let pitch = if sound == INSERT_FAIL { 1.0 } else { PITCH_MIN + level.random.next_float() * PITCH_SPREAD };
        let placed = Sound { source: PLAYERS, position: self.position(), volume, pitch, seed: level.sound_seeds.borrow_mut().next_long() };
        let packet = play::sound(sound_id(sound) as i32, &placed);
        acting.others.push(Broadcast::Sound(PlacedSound { range: None, level: self.level_index(), position: placed.position, volume, packet }));
    }

    fn bundle_slots_changed(&mut self, acting: &mut Acting) {
        match self.menus.active().kind {
            Kind::Inventory => self.crafting_changed(acting.commands, acting.shared),
            Kind::Crafting(_) | Kind::Accessories => self.grid_changed(acting),
            Kind::Station { station: Station::Stonecutter | Station::Loom | Station::Cartography, .. } => self.station_changed(acting),
            Kind::Station { station: Station::Enchanting, .. } => {}
            Kind::Station { station: Station::Smithing, .. } => {
                self.broadcast_open_menu(acting);
                self.refresh_smithing_error();
            }
            _ => self.broadcast_open_menu(acting),
        }
    }
}
