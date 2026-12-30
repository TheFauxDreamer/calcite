use calcite_data::{Block, BlockState};
use calcite_lighting::light_dampening_into;
use calcite_lighting::pos::Direction;
use calcite_random::{LegacyRandom, Leap, RandomSource};

use super::super::{Level, LightReader};
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::interaction::{value, with_bool};
use super::known;

const SNOWY: &str = "snowy";
const LAYERS: &str = "layers";
const THIN_SNOW: &str = "1";
const SPREAD_LIGHT: i32 = 9;
const ATTEMPTS: usize = 4;
const FULL_FLUID: u8 = 8;
const OPAQUE: u8 = 15;
const OPEN_SKY: i32 = 15;
const ACROSS: i32 = 3;
const UPWARD: i32 = 5;
const ATTEMPT_DRAWS: Leap<12> = Leap::over([ACROSS, UPWARD, ACROSS, ACROSS, UPWARD, ACROSS, ACROSS, UPWARD, ACROSS, ACROSS, UPWARD, ACROSS]);
const LOWEST: i32 = -3;

impl Level {
    pub(in crate::world) fn spreading_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        let block = state.block();
        let Some(base) = block.base_block() else {
            return;
        };
        if !self.can_stay_alive(state, [x, y, z]) {
            self.set_block([x, y, z], base.default_state(), UPDATE_ALL);
            return;
        }
        if self.max_local_raw_brightness([x, y + 1, z]) < SPREAD_LIGHT {
            return;
        }
        if is_inner(x) && is_inner(z) {
            let undrawn = self.random.current();
            let targets = [(); ATTEMPTS].map(|()| self.spread_target([x, y, z]));
            if self.is_barren(block, base, &targets) {
                return;
            }
            *self.random = undrawn;
        }
        for _ in 0..ATTEMPTS {
            let target = self.spread_target([x, y, z]);
            self.grow_over(block, base, target);
        }
    }

    fn is_barren(&self, block: Block, base: Block, targets: &[Pos; ATTEMPTS]) -> bool {
        let [[x, _, z], ..] = *targets;
        let Some(chunk) = self.loaded_chunk(x >> 4, z >> 4) else {
            return false;
        };
        let spread = block.default_state();
        let read = |[x, y, z]: Pos| chunk.block((x & 15) as usize, y, (z & 15) as usize);
        targets.iter().all(|&[x, y, z]| read([x, y, z]).block() != base || !can_carry(spread, read([x, y + 1, z])))
    }

    #[inline(always)]
    pub(in crate::world) fn passes_quiet_turf(&self, [x, y, z]: Pos, open: bool, random: &mut LegacyRandom) -> bool {
        self.touch_ticking_chunk((x >> 4, z >> 4));
        !self.lights_turf([x, y, z], open) || is_inner(x) && is_inner(z) && random.leap(&ATTEMPT_DRAWS)
    }

    fn lights_turf(&self, [x, y, z]: Pos, open: bool) -> bool {
        let light = if open { OPEN_SKY - self.sky_darken } else { self.max_local_raw_brightness([x, y + 1, z]) };
        light >= SPREAD_LIGHT
    }

    pub(in crate::world) fn quiet_turf_random_tick(&mut self, pos: Pos, open: bool) {
        let [x, y, z] = pos;
        let chunk = (x >> 4, z >> 4);
        self.touch_ticking_chunk(chunk);
        if !self.lights_turf(pos, open) {
            return;
        }
        let started = self.chunks.writes();
        let mut spreading = None;
        for _ in 0..ATTEMPTS {
            let target = self.spread_target(pos);
            let beside = (target[0] >> 4, target[2] >> 4);
            if beside == chunk && self.chunks.quiet_since(chunk, started) {
                if self.is_inside_build_height(target[1]) {
                    self.touch_ticking_chunk(chunk);
                }
                continue;
            }
            let turf = *spreading.get_or_insert_with(|| self.loaded_chunk(chunk.0, chunk.1).map(|own| own.block((x & 15) as usize, y, (z & 15) as usize).block()));
            if let Some((block, base)) = turf.and_then(|block| Some((block, block.base_block()?))) {
                self.grow_over(block, base, target);
            }
        }
    }

    fn spread_target(&mut self, [x, y, z]: Pos) -> Pos {
        [
            x + self.random.next_int_bounded(ACROSS) - 1,
            y + self.random.next_int_bounded(UPWARD) + LOWEST,
            z + self.random.next_int_bounded(ACROSS) - 1,
        ]
    }

    fn grow_over(&mut self, block: Block, base: Block, target: Pos) {
        let spread = block.default_state();
        if self.block(target).block() == base && self.can_propagate(spread, target) {
            let snowy = self.block([target[0], target[1] + 1, target[2]]).in_snow();
            self.set_block(target, with_bool(spread, SNOWY, snowy), UPDATE_ALL);
        }
    }

    pub(in crate::world) fn nylium_random_tick(&mut self, state: BlockState, [x, y, z]: Pos) {
        if light_dampening_into(state, self.block([x, y + 1, z]), Direction::Up) >= OPAQUE {
            self.set_block([x, y, z], known().netherrack.default_state(), UPDATE_ALL);
        }
    }

    pub(in crate::world) fn can_stay_alive(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        stays_alive(state, self.block([x, y + 1, z]))
    }

    pub(in crate::world) fn can_propagate(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        can_carry(state, self.block([x, y + 1, z]))
    }
}

fn is_inner(axis: i32) -> bool {
    (1..15).contains(&(axis & 15))
}

pub fn can_carry(spread: BlockState, above: BlockState) -> bool {
    stays_alive(spread, above) && !known().water.contains_fluid(above)
}

pub fn stays_alive(state: BlockState, above: BlockState) -> bool {
    if above.block() == known().snow && value(above, LAYERS) == Some(THIN_SNOW) {
        return true;
    }
    if above.fluid().amount() == FULL_FLUID {
        return false;
    }
    light_dampening_into(state, above, Direction::Up) < OPAQUE
}
