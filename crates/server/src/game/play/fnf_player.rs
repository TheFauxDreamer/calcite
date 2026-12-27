//! Friends & Foes' `PlayerEntityMixin`: the wildfire crown's fire resistance, and the totems of freezing and illusion,
//! which save a hard-pressed player from the hands.

use calcite_data::damage_type_ids::{FALL, FALLING_BLOCK, IN_FIRE, ON_FIRE};
use calcite_data::effect_ids::{FIRE_RESISTANCE, INVISIBILITY, SPEED};
use calcite_random::RandomSource;
use calcite_data::entry_id;
use calcite_items::{EquipmentSlot, ItemStack, item_tag};
use calcite_protocol::PacketWriter;

use super::PlayListener;
use super::combat::{Arena, DamageSource};
use super::effects::EffectInstance;
use super::sight::Signal;
use crate::game::send;

const ITEMS: &str = "minecraft:item";
const WILDFIRE_CROWN: &str = "friendsandfoes:wildfire_crown";
const TOTEM_OF_FREEZING: &str = "friendsandfoes:totem_of_freezing";
const TOTEM_OF_ILLUSION: &str = "friendsandfoes:totem_of_illusion";
const TOTEMS: &str = "friendsandfoes:totems";
const TOTEM_CHANNEL: &str = "friendsandfoes:networking/v1/totem_effect_packet";
const CROWN_FIRE_RESISTANCE: i32 = 160;
/// `freezeEntities` gives the player speed II for ten seconds.
const FREEZING_SPEED: (i32, i32) = (200, 1);
const HANDS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::OffHand];

/// What a used totem does beyond the player, which the game does once the player's turn is over: the packet for those
/// who see them, and the freezing.
pub struct FnfTotem {
    pub illusion: bool,
    pub item: u32,
    pub position: [f64; 3],
    pub area: crate::physics::Aabb,
}

/// A mob that was after the player when a totem of illusion saved them: blinded, and set on two of the copies.
pub struct FnfPursued {
    pub pursuer: i32,
    /// The copy it was hurt by, by uuid and id, and the one it hurt.
    pub on_illusions: Option<((u128, i32), i32)>,
}

/// How far a totem of illusion may send its copies and its player: nine blocks out, and 16 heights.
pub const ILLUSION_TELEPORT_DIAMETER: f32 = 24.0;
const MANNEQUIN: &str = "minecraft:mannequin";
const CLOUD: &str = "minecraft:cloud";
const ILLUSIONS: i32 = 9;
const ILLUSION_RADIUS: i32 = 9;
const USER_INVISIBILITY: i32 = 200;

impl PlayListener {
    /// `TotemUtil.tryToTeleport` for the player: from eight blocks below the block, sixteen heights up, the first where
    /// `randomTeleport` finds ground; then a puff of cloud about them.
    fn fnf_hide_at(&mut self, [x, y, z]: [i32; 3], arena: &mut Arena) {
        use crate::game::random_teleport::{Destination, Hard, find_landing};
        let shared = arena.shared;
        let level = &shared.world.levels[self.level];
        let mut y = y - 8;
        let bottom = f64::from(y.max(level.min_y()));
        let top = (bottom + 16.0).min(f64::from(level.dimension_type.logical_height - 1));
        if bottom > top {
            return;
        }
        let size = self.dimensions(shared);
        let destination = Destination { world: &shared.world, level: self.level, size, hard: Hard::Boxes(&self.store_facts.hard_colliders) };
        let mut landing = None;
        for _ in 0..16 {
            y = f64::from(y + 1).clamp(bottom, top) as i32;
            if let Some(found) = find_landing(&destination, [f64::from(x), f64::from(y), f64::from(z)], |_| false) {
                landing = Some(found);
                break;
            }
        }
        let Some(landing) = landing else {
            return;
        };
        // `ServerPlayer.teleportTo`: rotation and all motion kept.
        let rotation = super::relative::Relatives::ROTATION.union(super::relative::Relatives::DELTA);
        self.teleport(shared, arena.commands, landing, [0.0, 0.0], rotation);
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        for _ in 0..16 {
            let [px, py, pz] = self.movement.body.position;
            let random = &mut self.random;
            let position = [px + width * (2.0 * random.next_double() - 1.0) * 0.5, py + height * random.next_double() + 0.5, pz + width * (2.0 * random.next_double() - 1.0) * 0.5];
            let particle = calcite_data::particle_id(CLOUD);
            let particles = calcite_protocol::play::SimpleParticles { particle, position, spread: [0.0; 3], speed: [0.0; 3], count: 1 };
            self.send_particles_about(position, calcite_protocol::play::simple_particles(&particles), arena.commands);
        }
    }

    /// `sendParticles` from the player's turn: to them now, if near, and to the others once the turn is over.
    pub(super) fn send_particles_about(&mut self, position: [f64; 3], packet: Vec<u8>, commands: &crate::outbox::Outbox) {
        if self.movement.body.block_center_within(position, super::falling::PARTICLE_RANGE) {
            send(commands, packet.clone());
        }
        self.signal(Signal::Particles { position, packet });
    }

    /// `TotemUtil.createIllusions`: nine copies of the player in a ring; those after the player blinded and set on the
    /// copies; the player hidden at one of them, which goes; and the player invisible for ten seconds.
    fn create_fnf_illusions(&mut self, arena: &mut Arena) {
        use crate::game::entities::mob::friendsandfoes::{illusioner, player_illusion};
        use crate::game::entities::Effect;
        let shared = arena.shared;
        let position = self.position();
        let pitch_of_view = self.rotation()[1];
        let max_health = self.max_health();
        let gear: Vec<(EquipmentSlot, ItemStack)> =
            EquipmentSlot::VALUES.into_iter().filter_map(|slot| self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).map(|stack| (slot, stack.clone()))).collect();
        let kind = calcite_data::entity_type_id(MANNEQUIN);
        let slice = std::f32::consts::TAU / ILLUSIONS as f32;
        let mut illusions = Vec::new();
        for point in 0..ILLUSIONS {
            let angle = slice * point as f32;
            let x = (position[0] + f64::from(ILLUSION_RADIUS as f32 * calcite_java::mth::cos(f64::from(angle)))) as i32;
            let y = position[1] as i32;
            let z = (position[2] + f64::from(ILLUSION_RADIUS as f32 * calcite_java::mth::sin(f64::from(angle)))) as i32;
            let Some(mut illusion) = kind.and_then(|kind| crate::game::entities::create_entity(kind, shared.next_entity_id())) else {
                continue;
            };
            let yaw = 360.0 * self.random.next_float();
            player_illusion::dress(&mut illusion, (self.entity_id, max_health, &gear, &self.profile), (position, [yaw, pitch_of_view]));
            let hard = crate::game::random_teleport::Hard::Boxes(&self.store_facts.hard_colliders);
            let placed = illusioner::try_to_teleport_among(&mut illusion, [x, y, z], (&shared.world, self.level, hard), &mut Vec::new());
            let clouds = if placed { player_illusion::cloud_particles(&mut illusion) } else { Vec::new() };
            illusions.push((illusion, placed, clouds));
        }
        let count = illusions.len() as i32;
        let pursuers = self.store_facts.fnf_pursuers.clone();
        let pursued: Vec<FnfPursued> = pursuers
            .into_iter()
            .map(|pursuer| {
                let on_illusions = (count > 0).then(|| {
                    let by = &illusions[self.random.next_int_bounded(count) as usize].0;
                    let at = &illusions[self.random.next_int_bounded(count) as usize].0;
                    ((by.uuid, by.id), at.id)
                });
                FnfPursued { pursuer, on_illusions }
            })
            .collect();
        let chosen = (count > 0).then(|| self.random.next_int_bounded(count) as usize);
        let hide_at = chosen.map(|chosen| illusions[chosen].0.body.block_position());
        let sound = crate::game::sounds::sound_id(player_illusion::MIRROR_MOVE).into();
        // `player.getVoicePitch()`, which a player keeps at 1.
        self.signal(Signal::Stepped(super::body::Footstep { sound, volume: 1.0, pitch: 1.0, position }));
        let mut replaced = None;
        for (index, (illusion, placed, clouds)) in illusions.into_iter().enumerate() {
            if !placed {
                continue;
            }
            let sees = self.pair_own_spawn(&illusion, arena.commands);
            for cloud in clouds {
                if let Effect::Particles(particles) = cloud {
                    self.send_particles_about(particles.position, calcite_protocol::play::simple_particles(&particles), arena.commands);
                }
            }
            if Some(index) == chosen {
                replaced = Some((illusion.id, sees));
            } else {
                self.signal(Signal::Spawned(Box::new(illusion), sees));
            }
        }
        self.signal(Signal::FnfPursued(pursued));
        if let Some(block) = hide_at {
            self.fnf_hide_at(block, arena);
        }
        if let Some((illusion, true)) = replaced {
            send(arena.commands, calcite_protocol::play::remove_entities(&[illusion]));
        }
        self.add_effect(EffectInstance::new(INVISIBILITY, USER_INVISIBILITY, 0, false, true), arena);
    }

    /// The F&F totem a hand holds, main hand first, as `getTotemFromHands` finds it.
    fn fnf_totem_in_hand(&self) -> Option<(EquipmentSlot, ItemStack)> {
        let totems = item_tag(TOTEMS)?;
        HANDS.into_iter().find_map(|slot| {
            let stack = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty())?;
            totems.contains(&stack.item).then(|| (slot, stack.clone()))
        })
    }

    /// Whether a blow could have a totem of illusion save the player, so the game gathers what it needs beforehand.
    pub fn holds_fnf_illusion_totem(&self) -> bool {
        crate::modded::friendsandfoes::present() && self.fnf_totem_in_hand().is_some_and(|(_, totem)| entry_id(ITEMS, TOTEM_OF_ILLUSION) == Some(totem.item))
    }

    /// `setTicksFrozen`, as F&F's totem of freezing does it, whether or not they can freeze.
    pub(in crate::game) fn set_ticks_frozen(&mut self, ticks: i32) {
        self.entity_data.set_ticks_frozen(ticks);
    }

    /// `updateWildfireCrown`, at the end of the player's tick: wearing the crown, out of lava and not burning, fire
    /// can't hurt them.
    pub(super) fn tick_fnf_crown(&mut self, arena: &mut Arena) {
        let Some(crown) = entry_id(ITEMS, WILDFIRE_CROWN) else {
            return;
        };
        let worn = self.inventory.item_by_slot(EquipmentSlot::Head).is_some_and(|stack| !stack.is_empty() && stack.item == crown);
        let in_lava = self.movement.wetness.contact.eyes_in(calcite_data::FluidType::is_lava);
        if !worn || in_lava || self.remaining_fire_ticks() > 0 {
            return;
        }
        let mut resistance = EffectInstance::new(FIRE_RESISTANCE, CROWN_FIRE_RESISTANCE, 0, false, false);
        resistance.show_icon = true;
        self.add_effect(resistance, arena);
    }

    /// `friendsandfoes_tryUseTotems`, as the player's hurt begins: at half health or less, hurt by someone, not by
    /// fire or a fall, a totem of F&F's in a hand is used up. The hurt goes on.
    pub(super) fn try_fnf_totems(&mut self, source: &DamageSource, arena: &mut Arena) {
        if !crate::modded::friendsandfoes::present() || !self.is_alive() || self.dead_or_dying() {
            return;
        }
        let spared = [IN_FIRE.get(), ON_FIRE.get(), FALL.get(), FALLING_BLOCK.get()];
        if spared.contains(&source.kind) || source.causing.is_none() || self.entity_data.health() > self.max_health() / 2.0 {
            return;
        }
        let Some((slot, totem)) = self.fnf_totem_in_hand() else {
            return;
        };
        let freezing = entry_id(ITEMS, TOTEM_OF_FREEZING) == Some(totem.item);
        let illusion = entry_id(ITEMS, TOTEM_OF_ILLUSION) == Some(totem.item);
        if freezing || illusion {
            let queued = arena.scores.to_others.len();
            self.award_item_used(totem.item, arena.commands, arena.scores);
            self.signal_scores(queued, arena.scores);
        }
        self.trigger(arena, |advancements, rewards| advancements.used_totem(&totem, rewards));
        self.remove_all_effects(arena);
        let packet = totem_packet(totem.item, self.entity_id);
        send(arena.commands, packet.clone());
        send(arena.commands, packet);
        let mut left = totem.clone();
        left.count -= 1;
        self.inventory.set_item_by_slot(slot, Some(left).filter(|left: &ItemStack| left.count > 0));
        if freezing || illusion {
            let area = self.bounding_box(arena.shared);
            self.signal(Signal::FnfTotem(Box::new(FnfTotem { illusion, item: totem.item, position: self.position(), area })));
        }
        if freezing {
            let (ticks, amplifier) = FREEZING_SPEED;
            self.add_effect(EffectInstance::new(SPEED, ticks, amplifier, false, true), arena);
        } else if illusion {
            self.create_fnf_illusions(arena);
        }
    }
}

/// `TotemEffectPacket` on F&F's channel: the totem by name, and whose it was.
pub fn totem_packet(item: u32, entity_id: i32) -> Vec<u8> {
    let name = calcite_data::registry(ITEMS).and_then(|items| items.name_of(item as usize)).unwrap_or("minecraft:air");
    let mut packet = PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
    packet.utf(TOTEM_CHANNEL, 32767).expect("the channel is short");
    let mut body = Vec::new();
    body.extend(varint(name.len() as i32));
    body.extend(name.as_bytes());
    body.extend(entity_id.to_be_bytes());
    packet.bytes(&body).finish()
}

fn varint(value: i32) -> Vec<u8> {
    let mut value = value as u32;
    let mut out = Vec::new();
    loop {
        if value & !0x7f == 0 {
            out.push(value as u8);
            return out;
        }
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
}
