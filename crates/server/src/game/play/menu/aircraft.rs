//! Immersive Aircraft's own menu, `VehicleScreenHandler`.

use calcite_items::ItemStack;

use super::super::PlayListener;
use super::super::chatting::Followup;
use super::super::scores::Scores;
use super::layout::Kind;
use super::{Acting, Menu};
use crate::game::{Shared, send};
use crate::modded::aircraft::messages::open_gui;
use crate::modded::aircraft::slots;
use crate::outbox::Outbox;

const REACH: f32 = 8.0;

pub struct AircraftScreen {
    pub id: i32,
    pub vehicle: usize,
    pub size: usize,
}

impl PlayListener {
    /// `openInventory`. The mod leaves whatever menu was open as it was; here its items go back to the player first.
    pub fn open_aircraft(&mut self, screen: &AircraftScreen, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, followups: &mut Vec<Followup>) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        if self.menus.open.is_some() {
            self.do_close_container(&mut acting);
        }
        let id = self.menus.next_counter();
        send(acting.commands, open_gui(screen.id, id));
        self.menus.open = Some(Menu::new(id, Kind::Aircraft { id: screen.id, vehicle: screen.vehicle, size: screen.size }));
        let mut announcements = Vec::new();
        let board = &*acting.scores.board;
        self.broadcast_full_menu(acting.commands, acting.shared, board, &mut announcements);
        acting.others.extend(announcements);
        acting.finish(followups);
    }

    pub(super) fn aircraft_still_valid(&self, shared: &Shared, id: i32, size: usize) -> bool {
        let [x, y, z] = self.position();
        shared.world.levels[self.level].entity_chest(id).is_some_and(|chest| {
            let away = [chest.position[0] - x, chest.position[1] - y, chest.position[2] - z].map(|axis| axis as f32);
            let distance = (away[0] * away[0] + away[1] * away[1] + away[2] * away[2]).sqrt();
            chest.items.len() == size && !chest.removed && distance < REACH
        })
    }

    pub(super) fn aircraft_may_place(&self, (vehicle, slot): (usize, usize), stack: &ItemStack, acting: &Acting) -> bool {
        let items = match self.menus.active().kind {
            Kind::Aircraft { id, .. } => acting.world_level().entity_chest(id).map(|chest| chest.items.as_slice()),
            _ => None,
        };
        !stack.is_empty() && slots::may_place(vehicle, slot, stack, items.unwrap_or_default())
    }

    /// `quickMoveStack`, which never fills the player's slots from the end as vanilla does.
    pub(super) fn quick_move_aircraft(&mut self, index: usize, acting: &mut Acting) -> Option<ItemStack> {
        let clicked = self.menu_item(acting, index)?.clone();
        let mut stack = clicked.clone();
        let kind = self.menus.active().kind;
        let size = kind.container_size();
        let range = if index < size { size..kind.slot_count() } else { 0..size };
        if !self.move_into(&mut stack, range, acting) {
            return None;
        }
        if stack.is_empty() {
            self.set_by_player_from(index, None, Some(&clicked), acting);
        } else if let Some(source) = self.menu_item_mut(acting, index) {
            source.count = stack.count;
        }
        Some(clicked)
    }

    /// The mod's own `moveItemStackTo`. It asks an empty slot how many of nothing it holds, which is one, so a stack that
    /// finds no other to join moves one item into the first slot that takes it.
    fn move_into(&mut self, stack: &mut ItemStack, range: std::ops::Range<usize>, acting: &mut Acting) -> bool {
        let mut moved = false;
        if stack.is_stackable() {
            for slot in range.clone() {
                if stack.is_empty() {
                    break;
                }
                let max = self.slot_max_stack_size(slot, stack);
                let Some(target) = self.menu_item(acting, slot).filter(|target| target.same_item_same_components(stack)) else {
                    continue;
                };
                let held = target.count;
                let joined = if held + stack.count <= max { stack.count } else { max - held };
                if joined <= 0 {
                    continue;
                }
                stack.count -= joined;
                if let Some(target) = self.menu_item_mut(acting, slot) {
                    target.count = held + joined;
                }
                moved = true;
            }
        }
        if stack.is_empty() {
            return moved;
        }
        let free = range.into_iter().find(|&slot| self.menu_item(acting, slot).is_none() && self.may_place(slot, stack, acting));
        if let Some(slot) = free {
            let one = stack.split(1);
            self.set_by_player(slot, Some(one), acting);
            return true;
        }
        moved
    }
}
