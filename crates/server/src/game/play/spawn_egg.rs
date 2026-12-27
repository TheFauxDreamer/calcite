use crate::outbox::Outbox;
use calcite_data::game_rule_ids::SPAWNER_BLOCKS_WORK;
use calcite_data::{Direction, GameEvent};
use calcite_items::Value;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play;
use crate::game::text::Text;
use crate::game::send;

use calcite_items::ItemStack;
use calcite_physics::block_collision_shape;
use calcite_protocol::play::BlockHit;

use super::PlayListener;
use super::block_item::Used;
use super::hanging::EntityPlan;
use super::item_use::{Held, Swing, UseOrigin, UseResult};
use super::sight::Signal;
use crate::world::Level;
use crate::world::clip::ClipFluid;
use crate::game::Shared;
use crate::game::spawn_eggs::{Hatching, can_spawn, egg_type, snapped};
use crate::world::block_entities::type_name;
use crate::game::entities::mob::aether::moa::MOA;
use crate::modded::aether::moa_types::MoaType;

type SetSpawner = fn(&mut Level, [i32; 3], &str, Option<&Compound>) -> bool;

const MOB_SPAWNER: &str = "minecraft:mob_spawner";
const TRIAL_SPAWNER: &str = "minecraft:trial_spawner";
const NOT_ENABLED: &str = "advMode.notEnabled.spawner";
const BLOCK_CHANGE: &str = "minecraft:block_change";
const ENTITY_DATA: &str = "minecraft:entity_data";

impl PlayListener {
    pub(super) fn hatch_on_block(&mut self, stack: &mut ItemStack, hit: BlockHit, plan: &mut EntityPlan, (commands, shared): (&Outbox, &mut Shared)) -> Used {
        let Some(kind) = egg_type(stack).filter(|kind| can_spawn(*kind, shared.difficulty())) else {
            return Used::Fail;
        };
        let level = &shared.world.levels[self.level];
        let state = level.block(hit.pos);
        match state.block_entity_type().map(type_name) {
            Some(MOB_SPAWNER) => return self.set_spawner(stack, kind, hit.pos, Level::set_spawner_entity, (commands, shared)),
            Some(TRIAL_SPAWNER) => return self.set_spawner(stack, kind, hit.pos, Level::set_trial_spawner_entity, (commands, shared)),
            _ => {}
        }
        let spawn_pos = if block_collision_shape(state, level, hit.pos).is_empty() { hit.pos } else { hit.direction.relative(hit.pos) };
        let moved_up = spawn_pos != hit.pos && hit.direction == Direction::Up;
        let id = shared.next_entity_id();
        let Some(entity) = snapped(kind, (spawn_pos, true, moved_up), (&mut shared.world, self.level, id)) else {
            return Used::Fail;
        };
        plan.placed = Some(entity);
        plan.hatched_at = Some((spawn_pos, stack.clone()));
        stack.consume(1, self.has_infinite_materials());
        Used::Success { to_self: false }
    }

    /// `SliderSpawnEggItem.useOn`: a slider appears with its corner, not its center, by where the player clicked.
    pub(super) fn hatch_slider(&mut self, stack: &mut ItemStack, hit: BlockHit, plan: &mut EntityPlan, (commands, shared): (&Outbox, &mut Shared)) -> Used {
        let Some(kind) = egg_type(stack).filter(|kind| can_spawn(*kind, shared.difficulty())) else {
            return Used::Fail;
        };
        let level = &shared.world.levels[self.level];
        let state = level.block(hit.pos);
        match state.block_entity_type().map(type_name) {
            Some(MOB_SPAWNER) => return self.set_spawner(stack, kind, hit.pos, Level::set_spawner_entity, (commands, shared)),
            Some(TRIAL_SPAWNER) => return self.set_spawner(stack, kind, hit.pos, Level::set_trial_spawner_entity, (commands, shared)),
            _ => {}
        }
        let beside = if block_collision_shape(state, level, hit.pos).is_empty() { hit.pos } else { hit.direction.relative(hit.pos) };
        let [x, _, z] = hit.location().map(|axis| (axis + 0.5).floor() as i32);
        let id = shared.next_entity_id();
        let Some(entity) = snapped(kind, ([x, beside[1], z], false, false), (&mut shared.world, self.level, id)) else {
            return Used::Fail;
        };
        plan.placed = Some(entity);
        plan.hatched_at = Some((hit.pos, stack.clone()));
        stack.consume(1, self.has_infinite_materials());
        Used::Success { to_self: false }
    }

    fn set_spawner(&mut self, stack: &mut ItemStack, kind: usize, pos: [i32; 3], set: SetSpawner, (commands, shared): (&Outbox, &mut Shared)) -> Used {
        if !shared.world.rules.boolean(SPAWNER_BLOCKS_WORK) {
            send(commands, play::system_chat(&Text::translatable(NOT_ENABLED, Vec::new()).into_tag(), false));
            return Used::Fail;
        }
        let op = shared.players.op_level(self.profile.id) > 0;
        let data = match stack.component(ENTITY_DATA).map(|data| data.field(1)) {
            Some(Value::Nbt(Tag::Compound(data))) if op => Some(data.clone()),
            _ => None,
        };
        let level = &mut shared.world.levels[self.level];
        if !set(level, pos, calcite_data::entity_types()[kind].name, data.as_ref()) {
            return Used::Pass;
        }
        self.vibrate_on(GameEvent::named(BLOCK_CHANGE), pos.map(|axis| f64::from(axis) + 0.5), None);
        stack.count -= 1;
        Used::Success { to_self: false }
    }

    fn hatch_at(&mut self, stack: &mut ItemStack, kind: usize, placement: ([i32; 3], bool, bool), shared: &mut Shared) -> Used {
        let id = shared.next_entity_id();
        let Some(entity) = snapped(kind, placement, (&mut shared.world, self.level, id)) else {
            return Used::Fail;
        };
        self.signal(Signal::Hatched(Box::new(Hatching { entity, spawn_pos: placement.0, source: self.vibration_source(), egg: Some(stack.clone()) })));
        stack.consume(1, self.has_infinite_materials());
        Used::Success { to_self: false }
    }

    pub(super) fn hatch_in_fluid(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let hit = self.pov_hit(origin.shared, ClipFluid::SourceOnly);
        if hit.miss {
            return UseResult::Pass;
        }
        let Some(kind) = egg_type(stack).filter(|kind| can_spawn(*kind, origin.shared.difficulty())) else {
            return UseResult::Fail;
        };
        let level = &origin.shared.world.levels[self.level];
        if !level.block(hit.pos).is_liquid_block() {
            return UseResult::Pass;
        }
        if !self.may_interact(origin.shared, hit.pos) || !self.may_place_on(stack, level, hit.direction.opposite().relative(hit.pos)) {
            return UseResult::Fail;
        }
        match self.hatch_at(stack, kind, (hit.pos, false, false), origin.shared) {
            Used::Success { .. } => {
                self.signal(Signal::UsedAfterSpawn(stack.item));
                UseResult::Success { swing: Swing::Predicted, held: Held::Same }
            }
            _ => UseResult::Fail,
        }
    }
}

const SPAWNER: &str = "minecraft:spawner";

/// `MoaEggItem`: in creative mode, an egg sets out a grown moa of its kind that a player raised.
impl PlayListener {
    pub(super) fn hatch_moa_on_block(&mut self, stack: &ItemStack, hit: BlockHit, plan: &mut EntityPlan, shared: &mut Shared) -> Used {
        let (Some(kind), Some(moa)) = (MoaType::of_egg(stack.item), calcite_data::entity_type_id(MOA)) else {
            return Used::Fail;
        };
        if !self.is_creative() {
            return Used::Fail;
        }
        let level = &mut shared.world.levels[self.level];
        let state = level.block(hit.pos);
        if state.block().name() == SPAWNER {
            let mut data = Compound::new();
            data.insert("MoaType".to_owned(), Tag::String(kind.id.clone()));
            data.insert("PlayerGrown".to_owned(), Tag::Byte(1));
            if level.set_spawner_entity(hit.pos, MOA, Some(&data)) {
                return Used::Consume;
            }
        }
        let spawn_pos = if block_collision_shape(state, level, hit.pos).is_empty() { hit.pos } else { hit.direction.relative(hit.pos) };
        let moved_up = spawn_pos != hit.pos && hit.direction == Direction::Up;
        let id = shared.next_entity_id();
        if let Some(entity) = snapped(moa, (spawn_pos, true, moved_up), (&mut shared.world, self.level, id)) {
            plan.placed = Some(entity);
            plan.hatched_at = Some((hit.pos, stack.clone()));
        }
        Used::Consume
    }

    pub(super) fn hatch_moa_in_fluid(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        let Some(moa) = calcite_data::entity_type_id(MOA).filter(|_| self.is_creative()) else {
            return UseResult::Fail;
        };
        let hit = self.pov_hit(origin.shared, ClipFluid::SourceOnly);
        if hit.miss || !origin.shared.world.levels[self.level].block(hit.pos).is_liquid_block() {
            return UseResult::Pass;
        }
        let level = &origin.shared.world.levels[self.level];
        if !self.may_interact(origin.shared, hit.pos) || !self.may_place_on(stack, level, hit.direction.opposite().relative(hit.pos)) {
            return UseResult::Fail;
        }
        match self.hatch_at(stack, moa, (hit.pos, false, false), origin.shared) {
            Used::Success { .. } => {
                self.signal(Signal::UsedAfterSpawn(stack.item));
                UseResult::Success { swing: Swing::None, held: Held::Same }
            }
            _ => UseResult::Pass,
        }
    }
}
