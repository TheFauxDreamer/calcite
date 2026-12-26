mod analog;
mod diode;
mod experimental_wire;
mod note;
mod orientation;
mod rod;
mod powered;
mod sources;
mod torch;
mod wire;
mod wire_targets;

use std::cell::Cell;
use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, RedstoneRule};
use calcite_worldgen::feature::LevelReader;

use super::Level;
use super::creaking_heart::is_creaking_heart;
use super::tags::block_tag;
use super::containers::TRAPPED_CHEST;
use super::blocks::{Pos, UPDATE_ALL};
use super::interaction::{facing, is_true, value, with, with_bool};

pub use analog::signal_from as container_signal;
pub(in crate::world) use orientation::{Orientation, with_front};
pub use sources::plate_signal;

const POWERED: &str = "powered";
const POWER: &str = "power";
const MAX_SIGNAL: i32 = 15;
const GOLEM_STATUES: &str = "minecraft:copper_golem_statues";
pub const EXPERIMENT: &str = "minecraft:redstone_experiments";

static REDSTONE_BLOCK: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:redstone_block").expect("a vanilla block"));

#[derive(Default)]
pub struct Redstone {
    silent_wires: Cell<bool>,
    varying: Cell<bool>,
    targets: wire_targets::Targets,
    experimental: bool,
    wire_orientations: Option<Vec<(Pos, i32)>>,
    torch_toggles: Vec<(Pos, i64)>,
}

impl Level {
    pub fn set_redstone_experiments(&mut self, enabled: bool) {
        self.redstone.experimental = enabled;
    }

    pub(in crate::world) fn redstone_experiments(&self) -> bool {
        self.redstone.experimental
    }

    pub fn watch_wire_orientations(&mut self, watched: bool) {
        if watched != self.redstone.wire_orientations.is_some() {
            self.redstone.wire_orientations = watched.then(Vec::new);
        }
    }

    pub fn take_wire_orientations(&mut self) -> Vec<(Pos, i32)> {
        self.redstone.wire_orientations.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub(in crate::world) fn wire_inputs_written(&mut self, pos: Pos) {
        let rewrites = self.chunks.rewrites();
        self.redstone.targets.written(pos, rewrites);
    }

    pub fn signal(&self, pos: Pos, direction: Direction) -> i32 {
        self.signal_in(&|pos| self.block(pos), pos, direction)
    }

    fn signal_in(&self, blocks: &impl Fn(Pos) -> BlockState, pos: Pos, direction: Direction) -> i32 {
        let state = blocks(pos);
        let signal = self.weak_signal(state, pos, direction);
        if self.conductor(state, pos) {
            signal.max(self.direct_signal_to_in(blocks, pos))
        } else {
            signal
        }
    }

    pub fn has_signal(&self, pos: Pos, direction: Direction) -> bool {
        self.signal(pos, direction) > 0
    }

    pub fn direct_signal(&self, pos: Pos, direction: Direction) -> i32 {
        self.direct_signal_in(&|pos| self.block(pos), pos, direction)
    }

    fn direct_signal_in(&self, blocks: &impl Fn(Pos) -> BlockState, pos: Pos, direction: Direction) -> i32 {
        let state = blocks(pos);
        match state.block().redstone_rule() {
            RedstoneRule::Wire if self.redstone.silent_wires.get() => 0,
            RedstoneRule::Wire | RedstoneRule::Comparator => self.weak_signal(state, pos, direction),
            RedstoneRule::Container if state.block() == *TRAPPED_CHEST => {
                self.redstone.varying.set(true);
                if direction == Direction::Up { self.trapped_chest_signal(pos) } else { 0 }
            }
            _ => state.direct_signal(direction),
        }
    }

    fn direct_signal_to_in(&self, blocks: &impl Fn(Pos) -> BlockState, pos: Pos) -> i32 {
        let mut result = 0;
        for direction in Direction::ALL {
            result = result.max(self.direct_signal_in(blocks, direction.relative(pos), direction));
            if result >= MAX_SIGNAL {
                return result;
            }
        }
        result
    }

    pub fn has_neighbor_signal(&self, pos: Pos) -> bool {
        Direction::ALL
            .into_iter()
            .any(|direction| self.has_signal(direction.relative(pos), direction))
    }

    pub fn best_own_or_neighbor_signal(&self, pos: Pos) -> i32 {
        let state = self.block(pos);
        let own = if state.is_signal_source() { self.own_signal(state, pos) } else { 0 };
        self.best_neighbor_signal(pos).max(own)
    }

    fn own_signal(&self, state: BlockState, pos: Pos) -> i32 {
        match state.block().redstone_rule() {
            RedstoneRule::Wire => value(state, POWER).and_then(|power| power.parse().ok()).unwrap_or(0),
            _ => Direction::ALL.into_iter().map(|direction| self.weak_signal(state, pos, direction)).max().unwrap_or(0),
        }
    }

    pub fn best_neighbor_signal(&self, pos: Pos) -> i32 {
        self.best_neighbor_signal_in(&|pos| self.block(pos), pos)
    }

    fn best_neighbor_signal_in(&self, blocks: &impl Fn(Pos) -> BlockState, pos: Pos) -> i32 {
        let mut best = 0;
        for direction in Direction::ALL {
            let signal = self.signal_in(blocks, direction.relative(pos), direction);
            if signal >= MAX_SIGNAL {
                return MAX_SIGNAL;
            }
            best = best.max(signal);
        }
        best
    }

    pub(in crate::world) fn control_input_signal(&self, pos: Pos, direction: Direction, only_diodes: bool) -> i32 {
        let state = self.block(pos);
        let rule = state.block().redstone_rule();
        if only_diodes {
            return if is_diode(rule) { self.direct_signal(pos, direction) } else { 0 };
        }
        if state.block() == *REDSTONE_BLOCK {
            return MAX_SIGNAL;
        }
        if rule == RedstoneRule::Wire {
            return wire::power(state);
        }
        if state.is_signal_source() { self.direct_signal(pos, direction) } else { 0 }
    }

    fn weak_signal(&self, state: BlockState, pos: Pos, direction: Direction) -> i32 {
        let rule = state.block().redstone_rule();
        if matches!(rule, RedstoneRule::Comparator | RedstoneRule::Jukebox | RedstoneRule::TestBlock | RedstoneRule::Container) {
            self.redstone.varying.set(true);
        }
        match rule {
            RedstoneRule::Wire => self.wire_signal(state, pos, direction),
            RedstoneRule::Comparator => self.comparator_signal(state, pos, direction),
            RedstoneRule::Jukebox => self.jukebox_signal(pos),
            RedstoneRule::TestBlock => self.test_block_signal(state, pos),
            RedstoneRule::Container if state.block() == *TRAPPED_CHEST => self.trapped_chest_signal(pos),
            _ => state.signal(direction),
        }
    }

    fn conductor(&self, state: BlockState, pos: Pos) -> bool {
        if state.has_dynamic_shape() {
            self.redstone.varying.set(true);
        }
        self.redstone_conductor(state, pos)
    }

    pub(in crate::world) fn redstone_neighbor_changed(&mut self, state: BlockState, pos: Pos, source: Block, orientation: Option<Orientation>) {
        match state.block().redstone_rule() {
            RedstoneRule::Wire => self.wire_neighbor_changed(state, pos, source, orientation),
            RedstoneRule::Torch | RedstoneRule::WallTorch => self.torch_neighbor_changed(state, pos),
            RedstoneRule::Repeater | RedstoneRule::Comparator => self.diode_neighbor_changed(state, pos),
            RedstoneRule::Lamp => self.lamp_neighbor_changed(state, pos),
            RedstoneRule::Door => self.door_neighbor_changed(state, pos, source),
            RedstoneRule::TrapDoor => self.trapdoor_neighbor_changed(state, pos),
            RedstoneRule::FenceGate => self.gate_neighbor_changed(state, pos),
            RedstoneRule::Note => self.note_neighbor_changed(state, pos),
            RedstoneRule::Dispenser => self.dispenser_neighbor_changed(state, pos),
            RedstoneRule::Piston => self.piston_neighbor_changed(state, pos),
            RedstoneRule::PistonHead => self.head_neighbor_changed(state, pos, source, orientation),
            RedstoneRule::Hopper => self.hopper_power_changed(state, pos),
            RedstoneRule::Crafter => self.crafter_neighbor_changed(state, pos),
            RedstoneRule::Bell => self.bell_neighbor_changed(state, pos),
            RedstoneRule::Sponge => self.absorb_water(pos),
            RedstoneRule::Skull => self.skull_neighbor_changed(state, pos),
            RedstoneRule::CopperBulb => self.copper_bulb_check(state, pos),
            RedstoneRule::Shelf => self.shelf_neighbor_changed(state, pos),
            RedstoneRule::TestBlock => self.test_block_neighbor_changed(pos),
            RedstoneRule::CommandBlock => self.command_block_neighbor_changed(state, pos),
            RedstoneRule::StructureBlock => self.structure_block_neighbor_changed(pos),
            RedstoneRule::Tnt => self.prime_powered_tnt(pos),
            _ => {}
        }
    }

    pub(in crate::world) fn redstone_tick(&mut self, state: BlockState, pos: Pos) {
        match state.block().redstone_rule() {
            RedstoneRule::Torch | RedstoneRule::WallTorch => self.torch_tick(state, pos),
            RedstoneRule::Repeater => self.repeater_tick(state, pos),
            RedstoneRule::Comparator => self.refresh_comparator(state, pos),
            RedstoneRule::Lamp => self.lamp_tick(state, pos),
            RedstoneRule::Button => self.button_tick(state, pos),
            RedstoneRule::Observer => self.observer_tick(state, pos),
            RedstoneRule::Target => self.target_tick(state, pos),
            RedstoneRule::Dispenser => self.dispense(state, pos),
            RedstoneRule::Lectern => self.lectern_tick(state, pos),
            RedstoneRule::Crafter => self.crafter_tick(state, pos),
            RedstoneRule::Tripwire => self.tripwire_tick(pos),
            RedstoneRule::Plate => self.plate_tick(state, pos),
            RedstoneRule::TripwireHook => self.hook_tick(state, pos),
            RedstoneRule::LightningRod => self.rod_tick(state, pos),
            RedstoneRule::SculkSensor => self.sculk_sensor_tick(state, pos),
            RedstoneRule::TestBlock => self.test_block_tick(pos),
            RedstoneRule::CommandBlock => self.command_block_tick(state, pos),
            _ => self.natural_tick(state, pos),
        }
    }

    pub(in crate::world) fn redstone_placed(&mut self, state: BlockState, pos: Pos, old: BlockState) {
        let placed = old.block() != state.block();
        match state.block().redstone_rule() {
            RedstoneRule::Wire if placed => self.wire_placed(state, pos),
            RedstoneRule::Torch | RedstoneRule::WallTorch => self.notify_torch_neighbors(state, pos),
            RedstoneRule::Repeater | RedstoneRule::Comparator => self.update_neighbors_in_front(pos, state, Some(Direction::Up)),
            RedstoneRule::Observer if placed => self.observer_placed(state, pos),
            RedstoneRule::Target if placed => self.target_placed(state, pos),
            RedstoneRule::Piston if placed => self.piston_placed(state, pos),
            RedstoneRule::Hopper if placed => self.hopper_power_changed(state, pos),
            RedstoneRule::CopperBulb if placed => self.copper_bulb_check(state, pos),
            RedstoneRule::Sponge => self.sponge_placed(state, pos, old),
            RedstoneRule::WetSponge => self.wet_sponge_placed(pos),
            RedstoneRule::Tripwire => self.tripwire_placed(state, pos, old),
            RedstoneRule::LightningRod => self.rod_placed(state, pos, old),
            RedstoneRule::SculkSensor => self.sculk_sensor_placed(state, pos, old),
            RedstoneRule::Shelf => self.shelf_placed(state, pos, old),
            RedstoneRule::Tnt if placed => self.prime_powered_tnt(pos),
            _ => self.natural_placed(state, pos, old),
        }
    }

    pub(in crate::world) fn redstone_removed(&mut self, state: BlockState, pos: Pos, moved: bool) {
        let block = state.block();
        match block.redstone_rule() {
            RedstoneRule::Wire if !moved => self.wire_removed(state, pos),
            RedstoneRule::Torch | RedstoneRule::WallTorch if !moved => self.notify_torch_neighbors(state, pos),
            RedstoneRule::Repeater | RedstoneRule::Comparator if !moved => self.update_neighbors_in_front(pos, state, Some(Direction::Up)),
            RedstoneRule::Button | RedstoneRule::Lever if !moved && is_true(state, POWERED) => {
                self.update_attached_neighbors(state, pos);
            }
            RedstoneRule::Plate if !moved && sources::plate_signal(state) > 0 => self.update_plate_neighbors(pos, block),
            RedstoneRule::Observer => self.observer_removed(state, pos),
            RedstoneRule::Container | RedstoneRule::Jukebox | RedstoneRule::Dispenser | RedstoneRule::Hopper | RedstoneRule::Crafter => {
                self.update_neighbour_for_output_signal(pos, block);
            }
            RedstoneRule::PistonHead => self.head_removed(state, pos),
            RedstoneRule::Lectern => self.lectern_removed(state, pos),
            RedstoneRule::Tripwire => self.tripwire_removed(state, pos, moved),
            RedstoneRule::TripwireHook => self.hook_removed(state, pos, moved),
            RedstoneRule::LightningRod => self.rod_removed(state, pos),
            RedstoneRule::SculkSensor => self.sculk_sensor_removed(state, pos),
            RedstoneRule::Shelf => self.shelf_removed(state, pos),
            _ if block_tag(GOLEM_STATUES).contains(state) || is_creaking_heart(block) => self.update_neighbour_for_output_signal(pos, block),
            _ => {}
        }
    }

    fn update_all_neighbors(&mut self, pos: Pos, block: Block) {
        for direction in Direction::ALL {
            self.update_neighbors_at(direction.relative(pos), block);
        }
    }

    fn update_neighbors_in_front(&mut self, pos: Pos, state: BlockState, up: Option<Direction>) {
        let Some(direction) = facing(state) else {
            return;
        };
        self.aether_neighbors_notified(pos);
        let behind = direction.opposite().relative(pos);
        let orientation = self.initial_orientation(Some(direction.opposite()), up);
        self.neighbor_changed_at(behind, state.block(), orientation);
        self.update_neighbors_except(behind, state.block(), Some(direction), orientation);
    }

    fn set_block_and_update(&mut self, pos: Pos, state: BlockState) {
        self.set_block(pos, state, UPDATE_ALL);
    }
}

pub fn is_diode(rule: RedstoneRule) -> bool {
    matches!(rule, RedstoneRule::Repeater | RedstoneRule::Comparator)
}

fn number(state: BlockState, name: &str) -> i32 {
    value(state, name).and_then(|value| value.parse().ok()).unwrap_or(0)
}

fn with_number(state: BlockState, name: &str, number: i32) -> BlockState {
    with(state, name, &number.to_string())
}

fn with_powered(state: BlockState, powered: bool) -> BlockState {
    with_bool(state, POWERED, powered)
}
