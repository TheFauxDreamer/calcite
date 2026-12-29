//! The Aether's aerbunnies on players' heads: getting on and off, what one does for the player who carries it, and
//! how it goes with them when they leave or change dimension (`Aerbunny` and `AetherPlayerAttachment`).

use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::entities::mob::aether::aerbunny::{self, is_aerbunny};
use super::entities::mob::aether::{Aether, AetherEffect, aether_mut};
use super::entities::mob::{Interacted, Interactor};
use super::entities::{Entity, Heard, Member, can_ride, load_tree_reporting, mob, turned};
use super::play::PlayListener;
use super::play::body::{Footstep, view_vector};
use super::sounds::{NEUTRAL, sound_id};
use super::{Game, Shared};
use crate::game::problems::Problems;
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;
use crate::modded::aether::present;
use crate::physics::Aabb;

const LIFT: &str = "aether:entity.aerbunny.lift";
const LIFT_SPREAD: f32 = 0.2;
const THROW: f64 = 5.0;
const THROW_UP: (f64, f64) = (0.5, 0.5);
const LOWER: f64 = 0.05_f32 as f64;
const LOWER_CROUCHED: f64 = 0.35_f32 as f64;
const BUBBLE_COLUMN: &str = "minecraft:bubble_column";
const PORTALS: &str = "minecraft:portals";

/// Where a player stands who carries something.
#[derive(Clone, Copy)]
struct Bearer {
    position: [f64; 3],
    area: Aabb,
    /// Whether the player is still in the level.
    here: bool,
}

impl Bearer {
    fn of(player: &PlayListener, shared: &Shared) -> Bearer {
        Bearer { position: player.position(), area: player.bounding_box(shared), here: !player.is_removed() }
    }
}

impl Game {
    pub(super) fn aether_effect(&mut self, level: usize, id: i32, effect: AetherEffect) {
        match effect {
            AetherEffect::RidePlayer(player) => self.aerbunny_rides(level, id, player),
            AetherEffect::MoaFed { player, main_hand } => self.moa_fed(player, main_hand),
            AetherEffect::Attacked { player, weighed } => self.aether_attacked(player, weighed),
            AetherEffect::PicksBlueBerries(block) => self.fox_picks_blue_berries(level, id, block),
            AetherEffect::PhoenixBurns(position, flames) => self.phoenix_burns(level, id, position, flames),
            AetherEffect::Repelled(wearer) => {
                // Worn in whichever slot holds it, as `EquipmentUtil.getAccessory` finds it.
                match wearer {
                    Member::Player(player) => {
                        let worn = self.player(player).and_then(|player| player.aether()).and_then(|aether| aether.accessories.slot_with("aether:shield_of_repulsion"));
                        if let Some(slot) = worn {
                            self.wear_accessory(level, player, slot, 1);
                        }
                    }
                    Member::Entity(id) => {
                        let worn = self.entities[level].get(id).and_then(crate::game::entities::mob::aether::worn::repulsion_slot);
                        if let Some(slot) = worn {
                            self.wear_mob_accessory(level, id, slot, 1);
                        }
                    }
                }
            }
            AetherEffect::WornFreezes { slot, block } => self.mob_accessory_freezes(level, id, slot, block),
            AetherEffect::SlipLeash => self.slip_leash(level, id),
            AetherEffect::HailQueen => self.hail_queen(level),
            AetherEffect::ShotHit(hit) => self.shot_hits(level, id, &hit),
            AetherEffect::ShotShatters(at) => self.shot_shatters(level, id, at),
            AetherEffect::ShotCallsLightning { at, owner } => self.call_lightning(level, at, owner),
            AetherEffect::HammerLands(target) => self.hammer_lands(level, id, target),
            AetherEffect::MinionShoots(shot) => self.minion_shoots(level, &shot),
            AetherEffect::ShootsNeedle(needle) => self.shoot_needle(level, id, &needle),
            AetherEffect::MimicBit(target) => self.mimic_bit(level, id, target),
            AetherEffect::SentryTouched(sentry) => self.sentry_explodes_at(level, sentry, Member::Entity(id)),
            AetherEffect::SwetOffered(player) => self.swet_offered(level, id, player),
            AetherEffect::SwetSwallows(player) => self.swet_swallows(level, id, player),
            AetherEffect::SwetBursts => self.swet_bursts(level, id),
            AetherEffect::WhirlwindDrops => self.whirlwind_drops(level, id),
            AetherEffect::WhirlwindDraws(drawn) => self.whirlwind_draws(level, id, &drawn),
            AetherEffect::ValkyrieSpeaks(speech) => self.valkyrie_speaks(level, id, speech),
            AetherEffect::SliderCollides => self.slider_collides(level, id),
            AetherEffect::SliderCrushes(blocks) => self.slider_crushes(level, id, &blocks),
            AetherEffect::TurnsBack(shot) => self.shot_turns_back(level, shot),
            AetherEffect::RoomChanges(change) => self.change_room(level, id, change),
            AetherEffect::DungeonWon(triumph) => self.dungeon_won(level, id, *triumph),
            AetherEffect::Tells(player, message) => {
                if let Some(connection) = self.player_by_uuid(player) {
                    self.tell_player(connection, &message);
                }
            }
            AetherEffect::Evaporates(blocks) => self.boss_evaporates(level, &blocks),
            AetherEffect::Announces(messages, voice) => self.boss_announces(level, id, &messages, voice),
            AetherEffect::ShootsCrystal(crystal, target) => self.shoot_crystal(level, id, crystal, target),
            AetherEffect::QueenMet(player) => self.queen_met(level, id, player),
            AetherEffect::QueenStruck(target) => self.queen_struck(level, id, target),
            AetherEffect::SunSpeaks(player) => self.sun_speaks(level, id, player),
            AetherEffect::SunScorches(blocks) => self.sun_scorches(level, id, &blocks),
            AetherEffect::SunBurns => self.sun_burns(level, id),
            AetherEffect::IceTouches(crystals) => self.ice_touches(level, id, &crystals),
            AetherEffect::CallsMinion { at, target } => self.calls_minion(level, at, target),
            AetherEffect::DayEnds => self.eternal_day_ends(level),
        }
    }

    /// `Aerbunny.mobInteract` around the animal's own.
    pub(super) fn offer_aerbunny(&self, level: usize, id: i32, player: &Interactor, by: ConnectionId, done: Interacted) -> Interacted {
        let store = &self.entities[level];
        let Some(entity) = store.get(id).filter(|entity| is_aerbunny(entity)) else {
            return done;
        };
        let another = entity.vehicle.and_then(|vehicle| store.player_connection(vehicle)).is_some_and(|carrier| carrier != by);
        if another || mob::stuck_in_wall(entity, &self.shared.world, level) {
            return done;
        }
        aerbunny::offer(entity, player, by, done)
    }

    /// `Aerbunny.ridePlayer`.
    fn aerbunny_rides(&mut self, level: usize, id: i32, connection: ConnectionId) {
        let Some(player) = self.player(connection) else {
            return;
        };
        let (motion, uuid) = (player.motion(), player.uuid());
        if self.entities[level].get(id).is_some_and(|entity| entity.vehicle.is_some()) {
            self.stop_entity_riding(level, id);
            if let Some(entity) = self.entities[level].get_mut(id) {
                aerbunny::set_fast_falling(entity);
                entity.body.delta = [motion[0] * THROW, motion[1] * THROW_UP.0 + THROW_UP.1, motion[2] * THROW];
            }
        } else if self.put_on_head(level, id, connection) {
            let Some(entity) = self.entities[level].get_mut(id) else {
                return;
            };
            let pitch = (entity.random.next_float() - entity.random.next_float()) * LIFT_SPREAD + 1.0;
            let sound = Footstep { sound: sound_id(LIFT).into(), volume: 1.0, pitch, position: entity.body.position };
            self.play_heard(level, id, &Heard { sound, source: NEUTRAL, entity: true, except: Some(uuid) });
        }
    }

    /// `startRiding` a player, and `setMountedAerbunny`. Whether it got on.
    fn put_on_head(&mut self, level: usize, id: i32, connection: ConnectionId) -> bool {
        let Some((player, position)) = self.player(connection).map(|player| (player.entity_id(), player.position())) else {
            return false;
        };
        let store = &mut self.entities[level];
        if !store.borne_by(player).is_empty() || !store.get(id).is_some_and(can_ride) {
            return false;
        }
        store.bear(id, player);
        self.started_riding(level, id, player, position);
        self.set_mounted_aerbunny(connection, Some(id));
        true
    }

    fn set_mounted_aerbunny(&mut self, connection: ConnectionId, id: Option<i32>) {
        if let Some(aether) = self.player_mut(connection).and_then(PlayListener::aether_mut) {
            aether.aerbunny = id;
        }
    }

    /// `stopRiding` of what rides a player. Whether its vehicle was one.
    pub(super) fn dismount_from_player(&mut self, level: usize, rider: i32, vehicle: i32) -> bool {
        if !self.entities[level].borne_by(vehicle).contains(&rider) {
            return false;
        }
        let connection = self.entities[level].player_connection(vehicle);
        let bearer = connection.and_then(|connection| self.player(connection)).map(|player| Bearer::of(player, &self.shared));
        if let Some(connection) = connection {
            self.set_mounted_aerbunny(connection, None);
        }
        self.get_off_player(level, rider, vehicle, bearer);
        true
    }

    fn get_off_player(&mut self, level: usize, rider: i32, vehicle: i32, bearer: Option<Bearer>) {
        self.entities[level].stop_riding(rider);
        let Some(bearer) = bearer else {
            return;
        };
        if let Some(uuid) = self.entities[level].get(rider).map(|entity| entity.uuid) {
            self.post_riding_event_at(level, uuid, false, vehicle, bearer.position);
        }
        let Some(entity) = self.entities[level].get(rider).filter(|entity| !entity.removed) else {
            return;
        };
        let feet = bearer.position.map(|axis| axis.floor() as i32);
        let position = if bearer.here && !self.shared.world.block_state(level, feet).is_in_tag(PORTALS) {
            [bearer.position[0], bearer.area.max[1], bearer.position[2]]
        } else {
            mob_spot(entity, &self.shared, level, bearer.position[1])
        };
        if let Some(entity) = self.entities[level].get_mut(rider) {
            entity.body.set_position(position);
            if let Some(mob) = mob::state_mut(entity) {
                mob.living.old_position = position;
            }
        }
        self.entities[level].relocate(rider);
    }

    /// What a player carries gets off as the player is removed.
    pub(super) fn set_down_riders(&mut self, connection: ConnectionId) {
        let Some((level, player)) = self.player(connection).map(|player| (player.level_index(), player.entity_id())) else {
            return;
        };
        for rider in self.entities[level].borne_by(player).to_vec() {
            self.dismount_from_player(level, rider, player);
        }
    }

    /// `Aerbunny.baseTick`'s own part, as its turn starts: it gets off a player whose head is under water.
    pub(super) fn begin_borne_tick(&mut self, level: usize, id: i32, player: i32) {
        let Some(player) = self.entities[level].player_connection(player).and_then(|connection| self.player(connection)) else {
            return;
        };
        if !player.eyes_in_water() {
            return;
        }
        let eye = player.eye_position(&self.shared, true).map(|axis| axis.floor() as i32);
        let alive = self.entities[level].get(id).is_some_and(mob::alive);
        if alive && self.shared.world.block_state(level, eye).block().name() != BUBBLE_COLUMN {
            self.stop_entity_riding(level, id);
        }
    }

    /// `Aerbunny.handlePlayerInput`: it looks where the player looks, and lets them fall slowly.
    pub(super) fn end_borne_tick(&mut self, level: usize, id: i32, player: i32) {
        let Some(connection) = self.entities[level].player_connection(player) else {
            return;
        };
        if !self.entities[level].get(id).is_some_and(|entity| is_aerbunny(entity) && entity.vehicle == Some(player)) {
            return;
        }
        let Some(player) = self.player_mut(connection) else {
            return;
        };
        let (rotation, spectator, gliding) = (player.rotation(), player.is_spectator(), player.lifted_by_aerbunny());
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.body.rotation = rotation;
            entity.body.head = rotation[0];
            if let Some(mob) = mob::state_mut(entity) {
                mob.living.y_body_rot = rotation[0];
            }
        }
        if spectator || gliding {
            self.stop_entity_riding(level, id);
        }
    }

    /// `positionRider` of a player. Whether the vehicle was one.
    pub(super) fn seat_on_player(&mut self, level: usize, id: i32, player: i32) -> bool {
        if !self.entities[level].borne_by(player).contains(&id) {
            return false;
        }
        let Some(player) = self.entities[level].player_connection(player).and_then(|connection| self.player(connection)) else {
            return true;
        };
        let lower = match (player.is_crouched(), player.vehicle()) {
            (true, Some(_)) => LOWER_CROUCHED,
            (true, None) => 0.0,
            (false, _) => LOWER,
        };
        let [x, y, z] = player.position();
        let top = y + f64::from(player.dimensions(&self.shared).height);
        let reach = player.bounding_box(&self.shared).expand_towards(view_vector(player.rotation()[1], player.rotation()[0]));
        let Some(entity) = self.entities[level].get(id) else {
            return true;
        };
        let hold = turned(entity.definition().vehicle[0], entity.body.rotation[0]);
        let position = [x - hold[0], top - (hold[1] - lower), z - hold[2]];
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.body.set_position(position);
            let out_of_reach = !reach.contains(raised_center(entity));
            if let Some(Aether::Aerbunny(aerbunny)) = aether_mut(entity) {
                aerbunny.out_of_reach = out_of_reach;
            }
        }
        self.entities[level].relocate(id);
        true
    }

    /// `AerbunnyPuffPacket`.
    pub(super) fn puff_aerbunny(&mut self, id: ConnectionId, data: &[u8]) {
        let (Ok(aerbunny), Some(level)) = (calcite_protocol::Reader::new(data).i32(), self.player(id).map(PlayListener::level_index)) else {
            return;
        };
        if let Some(entity) = self.entities[level].get_mut(aerbunny).filter(|entity| is_aerbunny(entity)) {
            aerbunny::puff(entity);
        }
    }

    /// `checkToRemoveAerbunny`: a player forgets an aerbunny once either of them is dead.
    pub(super) fn check_mounted_aerbunny(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let Some(aerbunny) = player.aether().and_then(|aether| aether.aerbunny) else {
            return;
        };
        if !player.is_alive() || !self.entities[player.level_index()].get(aerbunny).is_some_and(mob::alive) {
            self.set_mounted_aerbunny(id, None);
        }
    }

    /// `removeAerbunny`: the aerbunny a player carries leaves the level, and is given as it is kept with the player.
    fn stow_aerbunny(&mut self, level: usize, id: i32, (vehicle, bearer): (i32, Bearer)) -> Option<Compound> {
        let mut tag = self.entities[level].save_without_id(id)?;
        tag.insert("id".to_owned(), Tag::String(aerbunny::AERBUNNY.to_owned()));
        seat_saved(&mut tag, bearer.position);
        if self.entities[level].borne_by(vehicle).contains(&id) {
            self.get_off_player(level, id, vehicle, Some(bearer));
        } else {
            self.stop_entity_riding(level, id);
        }
        self.unload_tree(level, id);
        Some(tag)
    }

    /// What is saved of an entity: one that rides a player is where the player is, but for its height.
    pub(super) fn saved_on_bearer(&self, level: usize, id: i32, mut tag: Compound) -> Compound {
        let store = &self.entities[level];
        let bearer = store.get(id).and_then(|entity| entity.vehicle).and_then(|vehicle| store.player_connection(vehicle));
        if let Some(player) = bearer.and_then(|bearer| self.player(bearer)) {
            seat_saved(&mut tag, player.position());
        }
        tag
    }

    /// `removeAerbunny` for a player who leaves the game.
    pub(super) fn stow_aerbunny_of(&mut self, player: &mut PlayListener) {
        let (level, carrier) = (player.level_index(), (player.entity_id(), Bearer::of(player, &self.shared)));
        if let Some(id) = player.aether_mut().and_then(|aether| aether.aerbunny.take())
            && let Some(tag) = self.stow_aerbunny(level, id, carrier)
            && let Some(aether) = player.aether_mut()
        {
            aether.mounted_aerbunny = Some(tag);
        }
    }

    /// `removeAerbunny` for a player about to change dimension.
    pub(super) fn aerbunny_before_travel(&mut self, connection: ConnectionId, to: usize) {
        let Some(player) = self.player(connection).filter(|player| player.level_index() != to) else {
            return;
        };
        let (level, carrier) = (player.level_index(), (player.entity_id(), Bearer::of(player, &self.shared)));
        let Some(id) = player.aether().and_then(|aether| aether.aerbunny) else {
            return;
        };
        let tag = self.stow_aerbunny(level, id, carrier);
        if let Some(aether) = self.player_mut(connection).and_then(PlayListener::aether_mut) {
            aether.aerbunny = None;
            aether.mounted_aerbunny = tag;
        }
    }

    /// `remountAerbunny`.
    pub(super) fn remount_aerbunny(&mut self, id: ConnectionId) {
        if !present() {
            return;
        }
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        let Some(tag) = self.player_mut(id).and_then(PlayListener::aether_mut).and_then(|aether| aether.mounted_aerbunny.take()) else {
            return;
        };
        let Some(kind) = calcite_data::entity_type_id(aerbunny::AERBUNNY) else {
            return;
        };
        let tree = load_tree_reporting(kind, &tag, (None, &mut self.shared), &mut Problems::new(""), None);
        let Some(entity) = tree.and_then(|mut tree| (!tree.is_empty()).then(|| tree.swap_remove(0))) else {
            return;
        };
        let aerbunny = entity.id;
        if !self.add_with_uuid(level, entity) || !self.put_on_head(level, aerbunny, id) {
            return;
        }
        if let Some(player) = self.player(id).map(PlayListener::entity_id) {
            let ids = [player.to_be_bytes(), aerbunny.to_be_bytes()].concat();
            self.send_aether(id, payload("aether:remount_aerbunny", &ids));
        }
    }
}

fn seat_saved(tag: &mut Compound, [x, _, z]: [f64; 3]) {
    if let Some(Tag::List(axes)) = tag.get_mut("Pos") {
        for (axis, at) in [(0, x), (2, z)] {
            if let Some(saved) = axes.get_mut(axis) {
                *saved = Tag::Double(at);
            }
        }
    }
}

/// `dismountVehicle` from a vehicle that is gone or in a portal: the nearest room to where the rider is.
fn mob_spot(entity: &Entity, shared: &Shared, level: usize, vehicle_y: f64) -> [f64; 3] {
    let [x, y, z] = entity.body.position;
    let size = entity.size();
    let alighting = super::entities::Alighting {
        position: [x, y.max(vehicle_y), z],
        yaw: entity.body.rotation[0],
        size,
        poses: &[((), size)],
        right_handed: true,
        player: false,
        context: entity.collision_context(),
    };
    super::entities::dismount_location(&shared.world, level, None, &alighting).position
}

/// The middle of an entity's box, raised by half the box's average length.
fn raised_center(entity: &Entity) -> [f64; 3] {
    let Aabb { min, max } = entity.bounding_box();
    let size = (0..3).map(|axis| max[axis] - min[axis]).sum::<f64>() / 3.0;
    let middle = [0, 1, 2].map(|axis| min[axis] + (max[axis] - min[axis]) * 0.5);
    [middle[0], middle[1] + size / 2.0, middle[2]]
}
