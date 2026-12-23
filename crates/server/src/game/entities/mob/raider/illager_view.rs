use calcite_ai::{Combatant, CrossbowView, Hand, IllagerView, ItemHands, MobView};
use calcite_data::entity_is;
use calcite_data::entity_data_ids::{PIGLIN_DATA_IS_CHARGING_CROSSBOW, PILLAGER_IS_CHARGING_CROSSBOW};
use calcite_items::EquipmentSlot;
use calcite_protocol::play::EntityValue;

use super::super::hostility::Alert;
use super::super::living::aggressive;
use super::super::view::MobCtx;
use super::super::voice::{Voice, Voicing, sound_effect};
use super::super::{monster, state};
use super::{Raider, RaiderClass, raider};
use crate::game::entities::entity::Entity;
use crate::game::entities::mob_crossbow::{crossbow_slot, is_crossbow};
use crate::game::entities::tick::Effect;
use crate::game::play::item_use::{charge_duration, use_duration, uses_on_release};

const SHOUT_RANGE: f64 = 8.0;
const VILLAGERS: &str = "AbstractVillager";
const ADULT_PITCH: f32 = 1.0;
const VOLUME: f32 = 1.0;

impl MobCtx<'_> {
    fn raider_ref(&self) -> Option<&Raider> {
        self.raider.as_deref()
    }

    fn shouted_raiders(&self) -> Vec<i32> {
        let area = self.nearby_box([SHOUT_RANGE; 3]);
        let [x, y, z] = self.me.body.position;
        self.store
            .search(&area)
            .into_iter()
            .filter(|&id| id != self.id)
            .filter_map(|id| self.store.get(id))
            .filter(|other| !other.removed && state(other).and_then(raider).is_some() && super::super::living::health(&other.data) > 0.0)
            .filter(|other| {
                let [ox, oy, oz] = other.body.position;
                let (dx, dy, dz) = (ox - x, oy - y, oz - z);
                dx * dx + dy * dy + dz * dz <= SHOUT_RANGE * SHOUT_RANGE
            })
            .map(|other| other.id)
            .collect()
    }

    fn illager(&self) -> bool {
        self.raider_ref().is_some_and(is_illager)
    }

    pub(in crate::game::entities::mob) fn illager_spares(&self, target: &Combatant) -> bool {
        self.illager() && target.baby && self.store.get(target.glimpse.id).is_some_and(|other| entity_is(other.kind, VILLAGERS))
    }

    pub(in crate::game::entities::mob) fn vindicator_ai_step(&mut self) {
        if self.raider_ref().is_some_and(|raider| matches!(raider.class, RaiderClass::Vindicator(_))) && self.ground_navigation() {
            let raided = self.me.world.levels[self.me.level].raids.raid_at(self.me.body.block_position()).is_some();
            self.navigation.path.set_can_open_doors(raided);
        }
    }

    pub(in crate::game::entities::mob) fn shoot_crossbow(&mut self) {
        self.effects.push(Effect::ShootCrossbow);
        self.set_no_action_time(0);
    }
}

impl IllagerView for MobCtx<'_> {
    fn in_raid(&self) -> bool {
        self.raider_ref().is_some_and(|raider| raider.raid.is_some())
    }

    fn aggressive(&self) -> bool {
        self.aggression.last().copied().unwrap_or_else(|| aggressive(self.data))
    }

    fn shout_to_raiders(&mut self, target: i32, rally: bool) {
        let mobs = self.shouted_raiders();
        let alert = Box::new(Alert { mobs, target, alert_others: false });
        self.effects.push(if rally { Effect::Rally(alert) } else { Effect::Alert(alert) });
    }

    fn play_ambient_sound(&mut self) {
        let Some(sound) = self.raider_ref().and_then(|raider| raider.voice(Voice::Ambient)) else {
            return;
        };
        let voicing = Voicing { volume: VOLUME, baby: false, pitch: ADULT_PITCH, source: monster::HOSTILE, pitch_scale: 1.0 };
        let position = self.me.body.position;
        self.effects.extend(sound_effect(self.data, self.random, position, sound, &voicing));
    }

    fn johnny(&self) -> bool {
        self.raider_ref().is_some_and(Raider::johnny)
    }
}

impl CrossbowView for MobCtx<'_> {
    fn holding_crossbow(&self) -> bool {
        is_crossbow(self.equipment.get(EquipmentSlot::MainHand)) || is_crossbow(self.equipment.get(EquipmentSlot::OffHand))
    }

    fn crossbow_hand(&self) -> Hand {
        match crossbow_slot(self.equipment) {
            EquipmentSlot::MainHand => Hand::Main,
            _ => Hand::Off,
        }
    }

    fn charge_duration(&mut self) -> i32 {
        let used = self.me.living.using.as_ref().map(|use_of| use_of.item.clone());
        charge_duration(&used.unwrap_or_else(|| calcite_items::ItemStack::new(0, 0, calcite_items::Patch::default())), self.random)
    }

    fn release_using_item(&mut self) {
        let slot = super::super::using::used_hand(self.living_flags());
        let held = self.equipment.get(slot).cloned();
        let using = self.me.living.using.as_ref().map(|use_of| (use_of.item.item, use_of.remaining));
        if let (Some(held), Some((item, remaining))) = (held, using)
            && !held.is_empty()
            && held.item == item
            && uses_on_release(&held)
            && is_crossbow(Some(&held))
        {
            let percent = (use_duration(&held) - remaining) as f32 / charge_duration(&held, self.random) as f32;
            self.effects.push(Effect::ChargeCrossbow(slot, percent, self.me.body.position));
        }
        self.stop_using_item();
    }

    fn set_charging_crossbow(&mut self, charging: bool) {
        let slot = if matches!(self.nether, Some(super::super::nether::NetherCtx::Piglin(_))) { PIGLIN_DATA_IS_CHARGING_CROSSBOW } else { PILLAGER_IS_CHARGING_CROSSBOW };
        self.synched.push((slot, EntityValue::Bool(charging)));
    }
}

pub fn illager_friend(kind: usize) -> bool {
    calcite_data::illager_friend(kind)
}

pub fn illager_entity(entity: &Entity) -> bool {
    state(entity).and_then(raider).is_some_and(is_illager)
}

pub fn is_evoker(raider: &Raider) -> bool {
    matches!(raider.class, RaiderClass::Evoker(_))
}

pub fn is_illager(raider: &Raider) -> bool {
    matches!(raider.class, RaiderClass::Pillager(_) | RaiderClass::Vindicator(_) | RaiderClass::Evoker(_) | RaiderClass::Illusioner(_) | RaiderClass::Iceologer(_) | RaiderClass::FnfIllusioner(..))
}

pub fn crossbow_use_tick(entity: &mut Entity, slot: EquipmentSlot, remaining: i32) -> Option<Effect> {
    let held = state(entity)?.equipment.get(slot)?.clone();
    if !is_crossbow(Some(&held)) {
        return None;
    }
    Some(Effect::ChargeCrossbow(slot, (use_duration(&held) - remaining) as f32 / charge_duration(&held, &mut entity.random) as f32, entity.body.position))
}
