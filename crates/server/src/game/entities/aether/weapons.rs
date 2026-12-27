//! What The Aether's swords do besides their damage (`hurtEnemy` of each, and `FlamingSwordItem.onLivingDamage`). Every
//! one of them asks for a full-strength hit.

use calcite_data::attribute_ids::FOLLOW_RANGE;
use calcite_data::{entry_id, particle_id, tagged};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_protocol::play::{self, SimpleParticles};
use calcite_random::RandomSource;

use super::super::mob;
use super::super::mob::Alert;
use crate::game::{Game, send};
use crate::game::enchanted_effects::Wielded;
use crate::game::entities::Member;

const ITEMS: &str = "minecraft:item";
const ENTITIES: &str = "minecraft:entity_type";
const PLAYER: &str = "minecraft:player";
const ZOMBIFIED_PIGLIN: &str = "minecraft:zombified_piglin";
const ENDERMAN: &str = "minecraft:enderman";
const TICKS_PER_SECOND: i32 = 20;
const NO_CANDY_CANES: &str = "aether:no_candy_cane_drops";
const NO_AMBROSIUM: &str = "aether:no_ambrosium_drops";
const UNLAUNCHABLE: &str = "aether:unlaunchable";
const PIGS: &str = "aether:pigs";
const CANDY_CANE: &str = "aether:candy_cane";
const AMBROSIUM: &str = "aether:ambrosium_shard";
const FLAME: &str = "minecraft:flame";
const HOLY_WEAR: i32 = 10;
const VAMPIRE_HEALING: f32 = 1.0;
const AMBROSIUM_CHANCE: i32 = 25;
const LAUNCH: f64 = 1.0;
const FLAMES: usize = 20;
const FLAME_SPREAD: f64 = 0.02;
const FLAME_BACK: f64 = 5.0;

struct Target {
    id: i32,
    kind: usize,
    position: [f64; 3],
    width: f64,
    height: f64,
    /// On the ground, or in some fluid.
    launchable: bool,
}

impl Game {
    /// `hurtEnemy` of the sword that someone living was hit with.
    pub(in crate::game) fn aether_weapon_hits(&mut self, level: usize, victim: Member, attacker: Member, weapon: &ItemStack) {
        if !crate::modded::aether::present() {
            return;
        }
        let Some(name) = calcite_data::registry(ITEMS).and_then(|items| items.name_of(weapon.item as usize)).and_then(|name| name.strip_prefix("aether:")) else {
            return;
        };
        let charged = match attacker {
            Member::Player(connection) => self.player(connection).is_some_and(|player| player.recharged()),
            Member::Entity(_) => true,
        };
        let Some(target) = self.weapon_target(level, victim).filter(|_| charged) else {
            return;
        };
        let is = |tag: &str| tagged(ENTITIES, tag, target.kind as u32);
        match name {
            "lightning_sword" => {
                let owner = match attacker {
                    Member::Player(connection) => self.player(connection).map(|player| player.uuid()),
                    Member::Entity(id) => self.entities[level].get(id).map(|entity| entity.uuid),
                };
                self.call_lightning(level, target.position, owner);
            }
            "holy_sword" if crate::modded::aether::damage::unholy(target.kind) => self.wear_wielded(level, Wielded { owner: attacker, slot: EquipmentSlot::MainHand }, HOLY_WEAR),
            "vampire_blade" => self.vampire_feeds(level, attacker),
            "pig_slayer" if is(PIGS) => self.pig_slain(level, &target, attacker),
            "candy_cane_sword" if !is(NO_CANDY_CANES) => {
                if self.shared.world.levels[level].random.next_boolean() {
                    self.weapon_drops(level, CANDY_CANE, target.position);
                }
            }
            "holystone_sword" if !is(NO_AMBROSIUM) => {
                if self.shared.world.levels[level].random.next_int_bounded(AMBROSIUM_CHANCE) == 0 {
                    self.weapon_drops(level, AMBROSIUM, target.position);
                }
            }
            "gravitite_sword" if !is(UNLAUNCHABLE) && target.launchable => self.weapon_launches(level, victim, target.id),
            _ => {}
        }
    }

    fn weapon_target(&self, level: usize, victim: Member) -> Option<Target> {
        match victim {
            Member::Player(connection) => {
                let player = self.player(connection)?;
                let size = player.dimensions(&self.shared);
                Some(Target {
                    id: player.entity_id(),
                    kind: calcite_data::entity_type_id(PLAYER)?,
                    position: player.position(),
                    width: f64::from(size.width),
                    height: f64::from(size.height),
                    launchable: player.on_ground_or_in_fluid(),
                })
            }
            Member::Entity(id) => {
                let entity = self.entities[level].get(id)?;
                let size = entity.size();
                Some(Target {
                    id,
                    kind: entity.kind,
                    position: entity.body.position,
                    width: f64::from(size.width),
                    height: f64::from(size.height),
                    launchable: entity.body.on_ground || entity.in_water() || entity.in_lava(),
                })
            }
        }
    }

    /// `AbstractArrowMixin.tick`: everyone's client learns of a Phoenix arrow, tick after tick, and it sheds flames.
    pub(in crate::game) fn phoenix_burns(&mut self, level: usize, arrow: i32, position: [f64; 3], flames: usize) {
        let packet = crate::modded::aether::player::phoenix_arrow_packet(arrow);
        let everyone: Vec<_> = self.in_game().map(|(connection, _)| connection).collect();
        for connection in everyone {
            self.send_aether(connection, packet.clone());
        }
        let flame = particle_id(FLAME);
        for _ in 0..flames {
            let position = crate::game::play::aether_gear::flame_position(position, &mut self.shared.world.levels[level].random);
            self.send_nearby_particles(level, position, &SimpleParticles { particle: flame, position, spread: [0.0; 3], speed: [0.0; 3], count: 1 });
        }
    }

    /// `WeaponHooks.phoenixArrowHit`, before the arrow's own hit.
    pub(in crate::game) fn phoenix_ignites(&mut self, level: usize, arrow: i32, struck: Member, kind: usize) {
        let time = self.entities[level].get(arrow).and_then(|entity| crate::game::entities::arrow::state_of(entity).phoenix).filter(|&time| time > 0);
        if let Some(time) = time.filter(|_| calcite_data::entity_type_id(ENDERMAN) != Some(kind)) {
            self.ignite_member(level, struck, time * TICKS_PER_SECOND);
        }
    }

    fn weapon_drops(&mut self, level: usize, item: &str, position: [f64; 3]) {
        if let Some(item) = entry_id(ITEMS, item) {
            self.spawn_at_location(level, ItemStack::new(item, 1, Patch::default()), position);
        }
    }

    fn vampire_feeds(&mut self, level: usize, attacker: Member) {
        match attacker {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection).filter(|player| player.health() < player.max_health())
                    && let Some(aether) = player.aether_mut()
                {
                    aether.vampire_healing = true;
                }
            }
            Member::Entity(id) => {
                let Some(entity) = self.entities[level].get_mut(id) else {
                    return;
                };
                let hurt = mob::state(entity).is_some_and(|mob| mob::health(&entity.data) < mob.living.max_health());
                if hurt {
                    mob::heal(entity, VAMPIRE_HEALING);
                }
            }
        }
    }

    fn weapon_launches(&mut self, level: usize, victim: Member, id: i32) {
        self.push_member(level, id, [0.0, LAUNCH, 0.0]);
        if let Member::Player(connection) = victim
            && let (Some(player), Some(peer)) = (self.player(connection), self.peers.get(&connection))
        {
            send(&peer.commands, play::set_entity_motion(id, player.server_delta()));
        }
    }

    fn pig_slain(&mut self, level: usize, target: &Target, attacker: Member) {
        let hunted = match attacker {
            Member::Player(connection) => self.player(connection).filter(|player| !player.is_creative()).map(|player| player.entity_id()),
            Member::Entity(id) => Some(id),
        };
        if let Some(hunted) = hunted.filter(|_| calcite_data::entity_type_id(ZOMBIFIED_PIGLIN) == Some(target.kind)) {
            self.piglins_roused(level, target, hunted);
        }
        let flame = particle_id(FLAME);
        for _ in 0..FLAMES {
            let random = &mut self.shared.world.levels[level].random;
            let spread: [f64; 3] = std::array::from_fn(|_| random.next_gaussian() * FLAME_SPREAD);
            let [x, y, z] = target.position;
            let position = [
                x + f64::from(random.next_float()) * target.width * 2.0 - target.width - spread[0] * FLAME_BACK,
                y + f64::from(random.next_float()) * target.height - spread[1] * FLAME_BACK,
                z + f64::from(random.next_float()) * target.width * 2.0 - target.width - spread[2] * FLAME_BACK,
            ];
            self.send_nearby_particles(level, position, &SimpleParticles { particle: flame, position, spread: spread.map(|axis| axis as f32), speed: [0.0; 3], count: 1 });
        }
    }

    /// `setTarget` and `callAlertOthers` of a struck zombified piglin.
    fn piglins_roused(&mut self, level: usize, target: &Target, hunted: i32) {
        let Some(piglin) = self.entities[level].get_mut(target.id) else {
            return;
        };
        mob::aim(piglin, hunted);
        let within = mob::state(piglin).map_or(0.0, |mob| mob.living.attributes.value(FOLLOW_RANGE));
        let store = &self.entities[level];
        let mobs = store
            .search(&mob::zombified_piglin::alert_area(target.position, within))
            .into_iter()
            .filter(|&id| id != target.id && store.get(id).is_some_and(|other| other.kind == target.kind && mob::state(other).is_some()))
            .collect();
        self.alert(level, &Alert { mobs, target: hunted, alert_others: true });
    }
}
