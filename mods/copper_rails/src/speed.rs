//! `CopperSpeed`: how fast a cart may go on copper track.

use std::collections::HashMap;
use std::sync::Mutex;

use calcite_mod_api::{BlockPos, MinecartSpeed, block_name, block_property};

use crate::settings::Settings;
use crate::{COPPER_ACTIVATOR_RAIL, COPPER_DETECTOR_RAIL, COPPER_POWERED_RAIL, COPPER_RAIL};

/// The original's `copperrails.cornerCap` system property, at its default: blocks per tick a cart keeps through a curve.
pub const CORNER_CAP: f64 = 0.5;
/// How long, in game ticks, a cart counts as fast after it went faster than the game's top speed.
const MOMENTUM_TICKS: i64 = 20;
const FORGET_AFTER: usize = 256;

/// The game time each cart last went faster than the game's top speed. The original keeps it in a `WeakHashMap`, so
/// it is not saved either.
#[derive(Debug, Default)]
pub struct FastCarts(Mutex<HashMap<u128, i64>>);

impl FastCarts {
    fn mark(&self, cart: u128, now: i64) {
        let mut carts = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if carts.len() >= FORGET_AFTER {
            carts.retain(|_, then| now - *then <= MOMENTUM_TICKS);
        }
        carts.insert(cart, now);
    }

    fn recently(&self, cart: u128, now: i64) -> bool {
        let carts = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        carts.get(&cart).is_some_and(|then| now - then <= MOMENTUM_TICKS)
    }
}

/// `CopperSpeed.boosted`: the cart's top speed given the game's, `cart.base`.
pub fn boosted(settings: &Settings, fast: &FastCarts, cart: &MinecartSpeed<'_>) -> f64 {
    let base = cart.base;
    let mut pos = cart.block_position();
    let mut state = cart.block(pos);
    if shape_of(&state).is_none() {
        pos = BlockPos::new(pos.x, pos.y - 1, pos.z);
        state = cart.block(pos);
    }
    let Some(shape) = shape_of(&state) else {
        return base;
    };
    let multiplier = multiplier_for(settings, &state);
    if multiplier < 1.0 {
        return base * multiplier;
    }
    if is_curve(shape) {
        if !settings.corner_momentum() || !fast.recently(cart.cart, cart.game_time) {
            return base;
        }
        let current = cart.motion[0].hypot(cart.motion[2]);
        let limit = CORNER_CAP.min(base * settings.max_multiplier());
        let speed = base.max(current.min(limit));
        if speed > base {
            fast.mark(cart.cart, cart.game_time);
        }
        return speed;
    }
    if multiplier == 1.0 {
        return base;
    }
    let along_x = match shape {
        "east_west" => true,
        "north_south" => false,
        _ => return base,
    };
    let motion = if along_x { cart.motion[0] } else { cart.motion[2] };
    let direction = if motion >= 0.0 { 1 } else { -1 };
    let mut boosted = base * multiplier;
    let lookahead = boosted.ceil() as i32 + 1;
    for step in 1..=lookahead {
        let ahead = if along_x { BlockPos::new(pos.x + direction * step, pos.y, pos.z) } else { BlockPos::new(pos.x, pos.y, pos.z + direction * step) };
        let ahead_state = cart.block(ahead);
        let ahead_shape = shape_of(&ahead_state);
        if ahead_shape.is_some_and(is_curve) && settings.corner_momentum() {
            boosted = boosted.min(base.max(CORNER_CAP));
            break;
        }
        if multiplier_for(settings, &ahead_state) <= 1.0 || ahead_shape != Some(shape) {
            return base;
        }
    }
    if boosted > base {
        fast.mark(cart.cart, cart.game_time);
    }
    boosted
}

/// `PoweredRailPushMixin`: copper powered rails push harder, by the powered multiplier when it is above 1.
pub fn push(settings: &Settings, rail: &str, push: f64) -> f64 {
    if block_name(rail) == COPPER_POWERED_RAIL { push * settings.powered().max(1.0) } else { push }
}

fn multiplier_for(settings: &Settings, state: &str) -> f64 {
    match block_name(state) {
        COPPER_POWERED_RAIL if block_property(state, "powered") == Some("true") => settings.powered(),
        COPPER_POWERED_RAIL => 1.0,
        COPPER_RAIL | COPPER_DETECTOR_RAIL | COPPER_ACTIVATOR_RAIL => settings.rail(),
        _ => 1.0,
    }
}

/// The rail shape, if the block is a rail (`BaseRailBlock`): every rail, and only rails, has a `shape` with these
/// values.
fn shape_of(state: &str) -> Option<&str> {
    block_property(state, "shape").filter(|shape| RAIL_SHAPES.contains(shape))
}

const RAIL_SHAPES: [&str; 10] = [
    "north_south",
    "east_west",
    "ascending_east",
    "ascending_west",
    "ascending_north",
    "ascending_south",
    "south_east",
    "south_west",
    "north_west",
    "north_east",
];

fn is_curve(shape: &str) -> bool {
    matches!(shape, "north_east" | "north_west" | "south_east" | "south_west")
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::LevelId;

    const BASE: f64 = 0.4;

    /// A straight copper track along x from x = 0 to `length - 1`, at y = 0, then `after` at x = `length`.
    fn track(rail: &'static str, length: i32, after: &'static str) -> impl Fn(BlockPos) -> String {
        move |pos: BlockPos| {
            if pos.y != 0 || pos.z != 0 || pos.x < 0 {
                "minecraft:air".to_owned()
            } else if pos.x < length {
                format!("{rail}[shape=east_west,waterlogged=false]")
            } else if pos.x == length {
                after.to_owned()
            } else {
                "minecraft:air".to_owned()
            }
        }
    }

    fn speed(settings: &Settings, fast: &FastCarts, blocks: &dyn Fn(BlockPos) -> String, x: f64, motion: [f64; 3], time: i64) -> f64 {
        let level = LevelId::new("minecraft:overworld");
        boosted(settings, fast, &MinecartSpeed::new(7, &level, ([x, 0.0625, 0.5], motion), time, BASE, blocks))
    }

    #[test]
    fn copper_track_doubles_the_speed_when_the_way_ahead_is_copper() {
        let settings = Settings::default();
        let fast = FastCarts::default();
        let long = track(COPPER_RAIL, 20, "minecraft:air");
        assert_eq!(speed(&settings, &fast, &long, 2.5, [0.3, 0.0, 0.0], 100), BASE * 2.0);
        assert!(fast.recently(7, 110));
        assert!(!fast.recently(7, 121));
    }

    #[test]
    fn the_end_of_copper_track_ahead_keeps_the_game_speed() {
        let settings = Settings::default();
        let fast = FastCarts::default();
        let short = track(COPPER_RAIL, 3, "minecraft:rail[shape=east_west,waterlogged=false]");
        assert_eq!(speed(&settings, &fast, &short, 1.5, [0.3, 0.0, 0.0], 0), BASE);
        assert_eq!(speed(&settings, &fast, &short, 1.5, [-0.3, 0.0, 0.0], 0), BASE, "backwards runs off the track's start");
    }

    #[test]
    fn a_curve_ahead_caps_the_speed() {
        let settings = Settings::default();
        let fast = FastCarts::default();
        let curve = track(COPPER_RAIL, 2, "minecraft:rail[shape=north_west,waterlogged=false]");
        assert_eq!(speed(&settings, &fast, &curve, 0.5, [0.3, 0.0, 0.0], 0), CORNER_CAP);
        settings.set_corner_momentum(false);
        assert_eq!(speed(&settings, &fast, &curve, 0.5, [0.3, 0.0, 0.0], 0), BASE);
    }

    #[test]
    fn unpowered_copper_powered_rail_is_vanilla_and_slow_settings_slow_down() {
        let settings = Settings::default();
        let fast = FastCarts::default();
        let unpowered = |pos: BlockPos| {
            if pos.y == 0 && pos.z == 0 { format!("{COPPER_POWERED_RAIL}[powered=false,shape=east_west,waterlogged=false]") } else { "minecraft:air".to_owned() }
        };
        assert_eq!(speed(&settings, &fast, &unpowered, 0.5, [0.3, 0.0, 0.0], 0), BASE);
        settings.set_rail(0.5);
        let long = track(COPPER_RAIL, 20, "minecraft:air");
        assert_eq!(speed(&settings, &fast, &long, 2.5, [0.3, 0.0, 0.0], 0), BASE * 0.5);
    }

    #[test]
    fn the_rail_below_counts_and_other_blocks_do_not() {
        let settings = Settings::default();
        let fast = FastCarts::default();
        let long = track(COPPER_RAIL, 20, "minecraft:air");
        let level = LevelId::new("minecraft:overworld");
        let above = MinecartSpeed::new(7, &level, ([2.5, 1.0, 0.5], [0.3, 0.0, 0.0]), 0, BASE, &long);
        assert_eq!(boosted(&settings, &fast, &above), BASE * 2.0);
        let stairs = |_: BlockPos| "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]".to_owned();
        assert_eq!(speed(&settings, &fast, &stairs, 0.5, [0.3, 0.0, 0.0], 0), BASE);
    }

    #[test]
    fn copper_powered_rails_push_harder() {
        let settings = Settings::default();
        let rail = format!("{COPPER_POWERED_RAIL}[powered=true,shape=east_west,waterlogged=false]");
        assert_eq!(push(&settings, &rail, 0.06), 0.12);
        assert_eq!(push(&settings, "minecraft:powered_rail[powered=true,shape=east_west,waterlogged=false]", 0.06), 0.06);
        settings.set_powered(0.5);
        assert_eq!(push(&settings, &rail, 0.06), 0.06);
    }
}
