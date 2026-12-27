//! What The Aether's blocks ask of the entities around them.

use std::rc::Rc;

use calcite_data::entity_type_id;
use calcite_physics::CollisionContext;
use calcite_protocol::play::{self, SimpleParticles};
use calcite_random::RandomSource;

use super::super::Behavior;
use super::super::create_entity;
use super::super::falling::{hurt_when_floating, is_anvil, start_floating};
use super::super::mob::SpawnReason;
use super::floating::FLOATING_BLOCK;
use crate::game::Game;
use crate::game::component::{Decoding, decode};
use crate::game::sounds::{PLAYERS, SoundEvent};
use crate::game::spawn_eggs::{can_spawn, snapped};
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::interaction::{SOUND_SOURCE_BLOCKS, facing};
use crate::world::modded::aether::{AetherEvent, Incubated, trap};

const MIMIC: &str = "aether:mimic";
const MIMIC_SOUND: &str = "aether:block.chest_mimic.open";
const TRAP_SOUND: &str = "aether:block.dungeon_trap.trigger";
const EXTINGUISH: &str = "minecraft:block.fire.extinguish";
const LARGE_SMOKE: &str = "minecraft:large_smoke";
const SMOKE: usize = 10;
const TRAP_REACH: f32 = 3.0;
const CENTER: f64 = 0.5;
const VOLUME: f32 = 0.5;

fn center(pos: Pos) -> [f64; 3] {
    pos.map(|axis| f64::from(axis) + CENTER)
}

fn bottom_center([x, y, z]: Pos) -> [f64; 3] {
    [f64::from(x) + CENTER, f64::from(y), f64::from(z) + CENTER]
}

impl Game {
    pub(in crate::game) fn aether_event(&mut self, level: usize, event: AetherEvent) {
        match event {
            AetherEvent::Float { pos, state, natural, by_tool } => {
                let Some(mut entity) = entity_type_id(FLOATING_BLOCK).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
                    return;
                };
                start_floating(&mut entity, pos, state, natural);
                if by_tool && is_anvil(state.block()) {
                    hurt_when_floating(&mut entity);
                }
                self.spawn_entity(level, entity);
            }
            AetherEvent::Mimic { pos, state } => self.release_mimic(level, pos, state),
            AetherEvent::Trap { pos, state, position, y_rot } => self.spring_dungeon_trap(level, pos, state, (position, y_rot)),
            AetherEvent::Smothered { pos } => self.smother(level, pos),
            AetherEvent::Function { pos, name } => {
                if let Some(function) = self.functions.library.function(&name).cloned() {
                    let mut source = (*self.game_loop_source()).clone();
                    source.position = bottom_center(pos);
                    source.level = level;
                    self.execute_function(&function, Rc::new(source));
                }
            }
            AetherEvent::Incubated(hatched) => self.hatch_incubated(level, *hatched),
        }
    }

    fn aether_block_sound(&mut self, level: usize, name: &'static str, pos: Pos) {
        let pitch = self.shared.world.levels[level].random.next_float() * 0.1 + 0.9;
        self.play_sound(level, &SoundEvent { name, source: SOUND_SOURCE_BLOCKS }, center(pos), VOLUME, pitch);
    }

    /// `ChestMimicBlock.spawnMimic`.
    fn release_mimic(&mut self, level: usize, pos: Pos, state: calcite_data::BlockState) {
        if let Some(kind) = entity_type_id(MIMIC).filter(|&kind| can_spawn(kind, self.shared.difficulty()))
            && let Some(mut mimic) = create_entity(kind, self.shared.next_entity_id())
        {
            let yaw = facing(state).map_or(0.0, crate::game::command_blocks::y_rot);
            mimic.snap_to(bottom_center(pos));
            mimic.body.rotation = [yaw, 0.0];
            mimic.body.head = yaw;
            let id = mimic.id;
            self.spawn_entity(level, mimic);
            self.clear_block(level, pos);
            self.aether_block_sound(level, MIMIC_SOUND, pos);
            self.send_to_entity_trackers(level, id, &play::entity_event(id, crate::game::entities::mob::aether::mimic::SPAWN_EVENT));
        }
    }

    fn clear_block(&mut self, level: usize, pos: Pos) {
        let air = calcite_data::Block::from_name("minecraft:air").expect("vanilla has air").default_state();
        self.shared.world.levels[level].set_block(pos, air, UPDATE_ALL);
    }

    /// `TrappedBlock.stepOn`.
    fn spring_dungeon_trap(&mut self, level: usize, pos: Pos, state: calcite_data::BlockState, (from, y_rot): ([f64; 3], f32)) {
        let Some((facade, guard)) = trap(state) else {
            return;
        };
        self.shared.world.levels[level].set_block(pos, facade, UPDATE_ALL);
        let angle = y_rot * (std::f32::consts::PI / 180.0);
        let (sin, cos) = (calcite_java::mth::sin(f64::from(angle)), calcite_java::mth::cos(f64::from(angle)));
        let to = [
            f64::from(pos[0]) + CENTER - f64::from(sin * TRAP_REACH),
            f64::from(pos[1]) + 1.0,
            f64::from(pos[2]) + CENTER + f64::from(cos * TRAP_REACH),
        ];
        let hit = self.shared.world.levels[level].clip_colliders_for(from, to, &CollisionContext::empty());
        let at = if hit.miss { hit.pos } else { hit.direction.relative(hit.pos) };
        if let Some(kind) = entity_type_id(guard) {
            self.spawn_triggered(level, kind, (at, false));
        }
        self.aether_block_sound(level, TRAP_SOUND, pos);
    }

    /// `EntityType.spawn` with the reason `TRIGGERED`.
    fn spawn_triggered(&mut self, level: usize, kind: usize, (pos, try_move_down): (Pos, bool)) {
        if !can_spawn(kind, self.shared.difficulty()) {
            return;
        }
        let id = self.shared.next_entity_id();
        let Some(mut entity) = snapped(kind, (pos, try_move_down, false), (&mut self.shared.world, level, id)) else {
            return;
        };
        let rider = self.finalize_hosted(level, &mut entity, SpawnReason::Triggered);
        self.spawn_sounding(level, entity, rider);
    }

    /// `IncubatorBlockEntity.incubate`.
    fn hatch_incubated(&mut self, level: usize, hatched: Incubated) {
        let Incubated { pos: [x, y, z], egg, entity: kind, tag, player } = hatched;
        if !can_spawn(kind, self.shared.difficulty()) {
            return;
        }
        let id = self.shared.next_entity_id();
        let Some(mut entity) = snapped(kind, ([x, y + 1, z], true, false), (&mut self.shared.world, level, id)) else {
            return;
        };
        let rider = self.finalize_hosted(level, &mut entity, SpawnReason::Triggered);
        if let Some(tag) = tag.filter(|_| matches!(entity.behavior, Behavior::Mob(_))) {
            entity.load_additional(&tag);
        }
        entity.apply_stack_config(&egg);
        entity.set_custom_name(egg.custom_name().and_then(|name| decode(&Decoding::new(), name).into_result().ok()));
        self.spawn_sounding(level, entity, rider);
        if let Some(player) = player.and_then(|uuid| self.player_by_uuid(uuid)) {
            self.player_suffers(player, |player, arena| player.trigger_incubated(&egg, arena));
        }
    }

    /// `RecipeHooks.banOrConvert`: smoke over the block, and the sound of a fire going out.
    fn smother(&mut self, level: usize, pos: Pos) {
        let [x, y, z] = bottom_center(pos);
        let particles = SimpleParticles { particle: calcite_data::particle_id(LARGE_SMOKE), position: [x, y + 1.0, z], spread: [0.0; 3], speed: [0.0; 3], count: 1 };
        for _ in 0..SMOKE {
            self.send_nearby_particles(level, particles.position, &particles);
        }
        self.play_sound(level, &SoundEvent { name: EXTINGUISH, source: PLAYERS }, center(pos), 1.0, 1.0);
    }
}
