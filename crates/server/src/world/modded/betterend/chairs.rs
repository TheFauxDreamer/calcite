//! BCLib's furniture to sit on. The seats are entities (`game/entities/chair.rs`).

use calcite_data::{BetterEndBlock, BlockState, UseRule};

use super::super::super::Level;
use super::super::super::blocks::Pos;
use super::super::super::interaction::{Effect, is_true};

const TOP: &str = "top";

/// `instanceof AbstractChair`.
pub fn is_chair_block(state: BlockState) -> bool {
    matches!(state.block().use_rule(), UseRule::BetterEnd(BetterEndBlock::AbstractChair | BetterEndBlock::BaseChair))
}

/// How high in its block the seat is: `(height - 3) / 16`.
pub fn chair_seat(state: BlockState) -> f64 {
    let height: f32 = match state.block().use_rule() {
        UseRule::BetterEnd(BetterEndBlock::BaseChair) => 10.0,
        _ if state.block().name().ends_with("_bar_stool") => 15.0,
        // Taburets.
        _ => 9.0,
    };
    f64::from((height - 3.0) / 16.0)
}

impl Level {
    /// `AbstractChair.onPlace`, which writes to the log each time.
    pub(in crate::world) fn chair_placed(&mut self, state: BlockState, pos: Pos, old: BlockState) {
        let [x, y, z] = pos;
        let described = crate::world::block_entities::state_name;
        crate::log::info(&format!("Created at BlockPos{{x={x}, y={y}, z={z}}}, {}, {}", described(state), described(old)));
        if !is_true(state, TOP) {
            crate::game::entities::chair::log_creation(pos, state);
            self.queue_effect(Effect::Chair(pos, state));
        }
    }
}
