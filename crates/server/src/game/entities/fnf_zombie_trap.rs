//! Friends & Foes' `ZombieHorseTrapTriggerGoal.tick`, once a player springs a zombie horse trap: lightning for show, a
//! zombie on the trap's horse, and three more zombie horsemen pushed apart, each zombie armed with an iron sword and a
//! chainmail helmet if it had none, the two enchanted afresh; then the player's `activate_zombie_horse_trap`.

use calcite_data::entity_type_id;
use calcite_items::EquipmentSlot;

use super::entity::Entity;
use super::mob::friendsandfoes::zombie_horse::{self, ZombieTrapSpring};
use super::mob::{self, Circumstances, MobKind};
use super::{StoreHost, create_entity, default_stack, riding};
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::shared::Shared;

const ZOMBIE: &str = "minecraft:zombie";
const ZOMBIE_HORSE: &str = "minecraft:zombie_horse";
const IRON_SWORD: &str = "minecraft:iron_sword";
const CHAINMAIL_HELMET: &str = "minecraft:chainmail_helmet";
const INVULNERABLE_TICKS: i32 = 60;
const ENCHANTED_SLOTS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::Head];

impl Game {
    pub(super) fn spring_zombie_trap(&mut self, level: usize, id: i32, spring: &ZombieTrapSpring) {
        let Some(horse) = self.entities[level].get_mut(id) else {
            return;
        };
        zombie_horse::sprung(horse);
        let position = horse.body.position;
        let spawn = self.trap_circumstances(level, position);
        let bolt = self.flash_trap(level, position);
        // Java's `getZombie` gives null where zombies can't be made, and the goal then fails on it; here the trap
        // only flashes.
        if let Some(pushes) = spring.pushes
            && let Some(mut rider) = self.trap_zombie(level, &spawn, position)
        {
            if let Some(horse) = self.entities[level].get_mut(id) {
                riding::mount(&mut rider, horse);
            }
            self.spawn_entity(level, rider);
            for push in pushes {
                let Some(mut mount) = self.trap_zombie_horse(level, &spawn, position) else {
                    continue;
                };
                let Some(mut rider) = self.trap_zombie(level, &spawn, mount.body.position) else {
                    continue;
                };
                riding::mount(&mut rider, &mut mount);
                mount.body.push([push[0], 0.0, push[1]]);
                self.spawn_entity(level, mount);
                self.spawn_entity(level, rider);
            }
        }
        let Some(bolt) = bolt.and_then(|bolt| self.loot_facts(Target::Entity(level, bolt))) else {
            return;
        };
        if let Some(connection) = self.player_by_profile(spring.player) {
            self.player_suffers(connection, |player, arena| player.trigger_zombie_horse_trap(&bolt, arena));
        }
    }

    /// `getHorse`: a tame adult zombie horse, kept, at the trap.
    fn trap_zombie_horse(&mut self, level: usize, spawn: &Circumstances, position: [f64; 3]) -> Option<Entity> {
        let mut horse = create_entity(entity_type_id(ZOMBIE_HORSE)?, self.shared.next_entity_id())?;
        mob::finalize_spawn_in(&mut horse, spawn, &mut self.shared.world.levels[level].random, &mut None, &mut mob::NoHost);
        horse.snap_to(position);
        horse.invulnerable_time = INVULNERABLE_TICKS;
        mob::equine::tame_adult(&mut horse);
        Some(horse)
    }

    /// `getZombie`: an adult zombie, kept, at its horse. Like Java's, it spawns where it was made, at the origin,
    /// before it is placed; a chicken it took as a jockey there stays one, unridden. (Java spawns a new chicken with
    /// the zombie on it, which leaves it a tick later; this one starts unridden.)
    fn trap_zombie(&mut self, level: usize, spawn: &Circumstances, position: [f64; 3]) -> Option<Entity> {
        let mut zombie = create_entity(entity_type_id(ZOMBIE)?, self.shared.next_entity_id())?;
        let Shared { world, entity_ids, .. } = &mut self.shared;
        let mut host = StoreHost { store: &self.entities[level], ids: entity_ids, jockey: None };
        mob::finalize_spawn_in(&mut zombie, spawn, &mut world.levels[level].random, &mut None, &mut host);
        let left = host.jockey.take();
        for chicken in super::jockeys::abandoned(&mut self.entities[level], left) {
            self.spawn_entity(level, chicken);
        }
        let Entity { behavior, data, .. } = &mut zombie;
        let state = mob::mob_mut(behavior);
        if let MobKind::Zombie(kind) = &mut state.kind {
            kind.set_baby(data, &mut state.living, false);
        }
        zombie.snap_to(position);
        zombie.invulnerable_time = INVULNERABLE_TICKS;
        let Entity { behavior, random, .. } = &mut zombie;
        let state = mob::mob_mut(behavior);
        state.persistence_required = true;
        if state.equipment.get(EquipmentSlot::MainHand).is_none() {
            state.equipment.set(EquipmentSlot::MainHand, default_stack(IRON_SWORD));
        }
        if state.equipment.get(EquipmentSlot::Head).is_none() {
            state.equipment.set(EquipmentSlot::Head, default_stack(CHAINMAIL_HELMET));
        }
        for slot in ENCHANTED_SLOTS {
            let Some(mut stack) = state.equipment.get(slot).cloned() else {
                continue;
            };
            stack.clear_enchantments();
            mob::enchant_from_provider(&mut stack, random, &spawn.hazard);
            state.equipment.set(slot, Some(stack));
        }
        Some(zombie)
    }
}
