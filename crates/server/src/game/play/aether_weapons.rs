//! The Aether's weapons that shoot or throw: the Lightning Knife, Kingbdogz's hammer, the Cloud Staff and the dart
//! shooters.

use calcite_data::{ItemUseRule, entry_id, item_interaction};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::PlayListener;
use super::item_use::{Held, Swing, UseContext, UseOrigin, UseResult, ammo, cooldown_group, sounds::registered};
use super::sight::Signal;
use super::swing::{MAIN_HAND, OFF_HAND, SwingAnimation};
use super::wear::Wear;
use crate::game::cloud_minions::MinionOrder;
use crate::game::entities::arrow::ArrowKind;
use crate::game::entities::NO_GRAVITY;
use crate::game::entities::projectile::{aim, shoot, with_source_movement};
use crate::game::entities::{Behavior, Entity, create_entity};
use crate::game::item_display::hover_name;
use crate::game::sounds::PLAYERS;
use crate::game::send;
use crate::modded::aether::config::config;

const LIGHTNING_KNIFE: &str = "aether:lightning_knife";
const HAMMER: &str = "aether:hammer_projectile";
const JEB: &str = "hammer of jeb";
const IS_JEB: u8 = 8;
const HAND_DROP: f32 = 0.1;
const KNIFE_POWER: f32 = 0.8;
const HAMMER_POWER: f32 = 3.0;
const PITCH_SPREAD: f32 = 0.4;
const PITCH_BASE: f32 = 0.8;
const SHOOTER_SHOOT: &str = "aether:item.dart_shooter.shoot";
const DART_POWER: f32 = 3.1;
const DART_UNCERTAINTY: f32 = 1.2;

/// The text of a name that is plain text, as a mod compares it.
fn plain(name: &Tag, text: &mut String) {
    match name {
        Tag::String(own) => text.push_str(own),
        Tag::Compound(fields) => {
            if let Some(own) = fields.get("text") {
                plain(own, text);
            }
            if let Some(Tag::List(extra)) = fields.get("extra") {
                extra.iter().for_each(|part| plain(part, text));
            }
        }
        _ => {}
    }
}

/// A new hammer in flight, which looks like Jeb's if the item is named so.
pub(in crate::game) fn hammer(stack: &ItemStack, id: i32) -> Option<Entity> {
    let mut entity = create_entity(calcite_data::entity_type_id(HAMMER)?, id)?;
    let mut name = String::new();
    plain(&hover_name(stack), &mut name);
    if name.eq_ignore_ascii_case(JEB) {
        entity.data.set(IS_JEB, EntityValue::Bool(true));
    }
    Some(entity)
}

pub(in crate::game) fn knife(id: i32) -> Option<Entity> {
    create_entity(calcite_data::entity_type_id(LIGHTNING_KNIFE)?, id)
}

/// The dart a shooter shoots, its own item's name without the shooter.
fn dart_of(shooter: &ItemStack) -> Option<u32> {
    let name = calcite_data::registry("minecraft:item")?.name_of(shooter.item as usize)?;
    entry_id("minecraft:item", name.strip_suffix("_shooter")?)
}

impl PlayListener {
    fn throw_from_eye(&mut self, mut entity: Entity, (power, moving): (f32, bool), origin: &mut UseOrigin) {
        let [x, y, z] = self.movement.body.position;
        entity.body.position = [x, y + self.eye_height(origin.shared) - f64::from(HAND_DROP), z];
        if let Behavior::Projectile(projectile) = &mut entity.behavior {
            projectile.owner = Some(self.uuid());
            projectile.owner_id = Some(self.entity_id);
        }
        let [y_rot, x_rot] = self.movement.body.rotation;
        shoot(&mut entity, aim(x_rot, y_rot, 0.0), power, 1.0);
        if moving {
            entity.body.delta = with_source_movement(entity.body.delta, self.movement.known_movement(), self.movement.body.on_ground);
        }
        let seen = self.pair_own_spawn(&entity, origin.commands);
        self.signal(Signal::Spawned(Box::new(entity), seen));
    }

    pub(super) fn throw_lightning_knife(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let item = stack.item;
        if !self.has_infinite_materials() && !ammo::infinite(stack) {
            stack.count -= 1;
        }
        if let Some(mut knife) = knife(origin.shared.next_entity_id()) {
            if let Behavior::Projectile(projectile) = &mut knife.behavior {
                projectile.set_item(&mut knife.data, &ItemStack::new(item, 1, calcite_items::Patch::default()));
            }
            self.throw_from_eye(knife, (KNIFE_POWER, true), origin);
        }
        // The sound's pitch, which only the thrower's client plays.
        origin.shared.world.levels[self.level].random.next_float();
        self.award_item_used(item, origin.commands, origin.scores);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }

    pub(super) fn throw_hammer(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        let item = stack.item;
        let hammer = hammer(stack, origin.shared.next_entity_id());
        if !self.has_infinite_materials() {
            let packet = self.add_cooldown(cooldown_group(stack), config().hammer_of_kingbdogz_cooldown);
            send(origin.commands, packet);
            self.hurt_and_break(stack, 1, slot, &mut Wear { shared: origin.shared, commands: origin.commands, scores: origin.scores });
        }
        if let Some(hammer) = hammer {
            self.throw_from_eye(hammer, (HAMMER_POWER, false), origin);
        }
        self.random.next_float();
        self.award_item_used(item, origin.commands, origin.scores);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }

    /// `CloudStaffItem.use`: calls two minions, or sends them away if the player sneaks.
    pub(super) fn wave_cloud_staff(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        let Some(called) = self.aether().map(|aether| !aether.minions.is_empty()) else {
            return UseResult::Pass;
        };
        let hand = if slot == EquipmentSlot::OffHand { OFF_HAND } else { MAIN_HAND };
        if called && !self.entity_data.shift_key_down() {
            return UseResult::Pass;
        }
        self.swing_to(origin.commands, hand, SwingAnimation::DEFAULT, false);
        if !called && !self.has_infinite_materials() {
            self.hurt_and_break(stack, 1, slot, &mut Wear { shared: origin.shared, commands: origin.commands, scores: origin.scores });
        }
        self.signal(Signal::Minions(if called { MinionOrder::Go } else { MinionOrder::Come }));
        UseResult::Pass
    }

    /// `CloudStaffItem.onEntitySwing`: the minions shoot when a player who strikes swings the staff.
    pub(super) fn cloud_staff_swung(&mut self, hand: i32) {
        if !self.aether().is_some_and(|aether| aether.hitting && !aether.minions.is_empty()) {
            return;
        }
        let slot = if hand == OFF_HAND { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
        let staff = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty() && item_interaction(stack.item).use_rule == ItemUseRule::AetherCloudStaff);
        let Some(group) = staff.filter(|stack| !self.is_item_on_cooldown(stack)).map(cooldown_group) else {
            return;
        };
        self.signal(Signal::Minions(MinionOrder::Shoot));
        if !self.has_infinite_materials() {
            let packet = self.add_cooldown(group, config().cloud_staff_cooldown);
            self.signal(Signal::Own(packet));
        }
    }

    pub(super) fn draw_dart_shooter(&mut self, stack: &ItemStack, slot: EquipmentSlot) -> UseResult {
        let dart = dart_of(stack);
        if dart.and_then(|dart| self.find_ammo(ammo::Held::Only(dart))).is_none() {
            return UseResult::Fail;
        }
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    /// `DartShooterItem.finishUsingItem`.
    pub(super) fn shoot_dart(&mut self, shooter: &mut ItemStack, context: &mut UseContext) {
        let item = shooter.item;
        let Some(dart) = dart_of(shooter) else {
            return;
        };
        let Some((slot, ammo)) = self.find_ammo(ammo::Held::Only(dart)) else {
            return;
        };
        let hand = self.used_item_hand();
        for drawn in self.draw(shooter, slot, ammo, context.shared) {
            let kind = ArrowKind::of_item(dart).expect("darts are ported");
            if let Some(mut entity) = self.create_arrow_of(kind, shooter, &drawn, context.shared) {
                entity.data.set(NO_GRAVITY, EntityValue::Bool(true));
                let [y_rot, x_rot] = self.movement.body.rotation;
                shoot(&mut entity, aim(x_rot, y_rot, 0.0), DART_POWER, DART_UNCERTAINTY);
                entity.body.delta = with_source_movement(entity.body.delta, self.movement.known_movement(), self.movement.body.on_ground);
                self.spawn_launched(entity, &drawn, context.commands);
            }
            self.hurt_and_break(shooter, 1, hand, &mut Wear { shared: context.shared, commands: context.commands, scores: context.scores });
            if shooter.is_empty() {
                break;
            }
        }
        let roll = context.shared.world.levels[self.level].random.next_float();
        self.sound_for_all(registered(SHOOTER_SHOOT), PLAYERS, 1.0, 1.0 / (roll * PITCH_SPREAD + PITCH_BASE), context);
        self.award_item_used(item, context.commands, context.scores);
    }
}
