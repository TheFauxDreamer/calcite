//! Better End's trees and giant mushrooms (`org.betterx.betterend.world.features.trees`).

mod amaranita;
mod bushes;
mod dragon;
mod dragon_helix;
mod furred;
mod glowshroom;
mod helix;
mod jellyshroom;
mod lacugrove;
mod leaves;
mod pythadendron;
mod umbrella;

use std::collections::{HashSet, VecDeque};

use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

pub use amaranita::{amaranita_patch, gigantic_amaranita};
pub use bushes::{bush, bush_with_outer};
pub use dragon::dragon_tree;
pub use dragon_helix::dragon_helix_tree;
pub use furred::{lucernia, tenanea, tenanea_bush};
pub use glowshroom::{giant_mossy_glowshroom, grow_mossy_glowshroom, mossy_glowshroom};
pub use helix::helix_tree;
pub use jellyshroom::jellyshroom;
pub use lacugrove::{grow_lacugrove, lacugrove};
pub use pythadendron::pythadendron_tree;
pub use umbrella::umbrella_tree;

use super::fill::{Info, set};
use super::ground::{is_end_stone, known, replaceable_or_plant};
use super::maths::{TAU, Vec3, float_between, offset_cut};
use super::shape::BetterEnd;
use super::spline::{self, Spline};
use super::zone::Zone;
use crate::feature::blocks::{block, flag, property, with_flag};
use crate::feature::level::FeatureLevel;
use crate::feature::shape::ShapeClass;
use crate::feature::survive::{can_survive, facing};
use crate::feature::traits::{fluid, survive_rule};

const SCAN_DOWN: i32 = 16;
const SCAN_UP: i32 = 8;
const GATE_DOWN: i32 = 3;
const GATE_UP: i32 = 2;
const PRUNE_PASSES: usize = 16;

/// The four points most roots go by, `ROOT` after its class moved it.
const ROOT: [Vec3; 4] = [[0.1, 0.7, 0.0], [0.3, 0.3, 0.0], [0.7, 0.05, 0.0], [0.8, -0.2, 0.0]];
const ROOT_OFFSET: Vec3 = [0.0, -0.45, 0.0];
/// How the branches of the tenanea, the lucernia and the umbrella tree bend.
const BENT: [Vec3; 6] = [[0.0, 0.0, 0.0], [0.1, 0.35, 0.0], [0.2, 0.5, 0.0], [0.3, 0.55, 0.0], [0.42, 0.7, 0.0], [0.5, 1.0, 0.0]];

/// An `EndWoodenComplexMaterial`.
#[derive(Clone, Copy)]
struct Wood {
    log: BlockState,
    bark: BlockState,
}

impl Wood {
    fn of(name: &str) -> Wood {
        let part = |part: &str| block(&format!("betterend:{name}_{part}")).default_state();
        Wood { log: part("log"), bark: part("bark") }
    }

    fn has(self, state: BlockState) -> bool {
        state.block() == self.log.block() || state.block() == self.bark.block()
    }

    /// The post process most trees share: bark that has more of the tree over and under it is a log.
    fn log_inside<R: RandomSource>(self) -> impl Fn(&mut Info<'_>, &mut R) -> BlockState {
        move |info, _| if self.has(info.above()) && self.has(info.below()) { self.log } else { info.state() }
    }
}

fn stands_on<L: FeatureLevel>(level: &L, [x, y, z]: [i32; 3], ground: impl Fn(BlockState) -> bool) -> bool {
    ground(level.block([x, y - 1, z]))
}

/// The roots around a trunk, each put in only when it ends in end stone.
struct Roots<'r> {
    curve: &'r [Vec3],
    state: BlockState,
    replace: &'r dyn Fn(BlockState) -> bool,
    /// Whether a root that would leave the chunks this can change is cut short.
    fitted: bool,
    /// Whether a root goes on behind what is in its way.
    forced: bool,
}

impl Roots<'_> {
    fn place<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3], radius: f32, count: i32, zone: Zone) {
        for at in 0..count {
            let angle = at as f32 / count as f32 * TAU;
            let scale = radius * float_between(0.85, 1.15, random);
            let mut root: Spline = self.curve.to_vec();
            spline::offset(&mut root, ROOT_OFFSET);
            spline::rotate(&mut root, angle);
            spline::scale(&mut root, scale, scale, scale);
            if self.fitted {
                root = spline::fit(root, position, zone, 1.0);
            }
            if !is_end_stone(level.block(offset_cut(position, spline::last(&root)))) {
                continue;
            }
            if self.forced {
                spline::fill_force(&root, level, random, self.state, position, self.replace, Some(zone));
            } else {
                spline::fill(&root, level, random, self.state, position, self.replace, Some(zone));
            }
        }
    }
}

fn is_fur(state: BlockState) -> bool {
    survive_rule(state.block()).shape.contains(&ShapeClass::BetterEnd(BetterEnd::Fur))
}

fn remove_fur<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) {
    let left = if flag(state, "waterlogged") { known().water } else { BlockState::AIR };
    set(level, random, position, left);
}

/// `EndTreeHelper.detachFurFrom`.
fn detach_fur<L: FeatureLevel>(level: &mut L, random: &mut L::Random, zone: Zone, position: [i32; 3]) {
    for direction in Direction::ALL {
        let beside = direction.relative(position);
        if !zone.contains(beside) {
            continue;
        }
        let state = level.block(beside);
        if is_fur(state) && facing(state) == direction && !can_survive(state, level, beside) {
            remove_fur(level, random, beside, state);
        }
    }
}

fn drop_if_unsupported<L: FeatureLevel>(level: &mut L, random: &mut L::Random, zone: Zone, position: [i32; 3]) -> bool {
    if !zone.contains(position) {
        return false;
    }
    let state = level.block(position);
    if !is_fur(state) || !zone.contains(facing(state).opposite().relative(position)) || can_survive(state, level, position) {
        return false;
    }
    remove_fur(level, random, position, state);
    !is_fur(level.block(position))
}

/// `EndTreeHelper.pruneUnsupportedFur`.
fn prune_fur<L: FeatureLevel>(level: &mut L, random: &mut L::Random, zone: Zone, placed: &[[i32; 3]]) {
    for _ in 0..PRUNE_PASSES {
        let mut removed = false;
        for &position in placed {
            removed |= drop_if_unsupported(level, random, zone, position);
            for direction in Direction::ALL {
                removed |= drop_if_unsupported(level, random, zone, direction.relative(position));
            }
        }
        if !removed {
            return;
        }
    }
}

fn is_lake_water(state: BlockState) -> bool {
    state.block().property("waterlogged").is_none() && fluid(state).is_water()
}

/// `EndTreeHelper.waterlogSubmerged`: floods what the tree put in the way of a lake it stands in.
fn waterlog_submerged<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3], radius: i32) {
    let zone = Zone::of(level);
    if zone.is_disjoint([x - radius, z - radius], [x + radius, z + radius]) {
        return;
    }
    let (min_x, max_x) = (zone.clamp_x(x - radius), zone.clamp_x(x + radius));
    let (min_z, max_z) = (zone.clamp_z(z - radius), zone.clamp_z(z + radius));
    let columns = || (min_x..=max_x).flat_map(move |x| (min_z..=max_z).map(move |z| [x, z]));
    let near = (y - GATE_DOWN..=y + GATE_UP).any(|y| columns().any(|[x, z]| level.fluid([x, y, z]).is_water()));
    if !near {
        return;
    }
    let (min_y, max_y) = (y - SCAN_DOWN, y + SCAN_UP);
    let mut queue: VecDeque<[i32; 3]> = VecDeque::new();
    for y in min_y..=max_y {
        queue.extend(columns().map(|[x, z]| [x, y, z]).filter(|&at| is_lake_water(level.block(at))));
    }
    let Some(&[_, surface, _]) = queue.back() else {
        return;
    };
    let mut visited: HashSet<[i32; 3]> = queue.iter().copied().collect();
    while let Some(at) = queue.pop_front() {
        for direction in Direction::ALL {
            let next = direction.relative(at);
            let [x, y, z] = next;
            let within = (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z) && (min_y..=max_y.min(surface)).contains(&y);
            if !within || visited.contains(&next) {
                continue;
            }
            let state = level.block(next);
            let floodable = property(state, "waterlogged") == Some("false");
            if !floodable && !is_lake_water(state) {
                continue;
            }
            visited.insert(next);
            if floodable {
                set(level, random, next, with_flag(state, "waterlogged", true));
            }
            queue.push_back(next);
        }
    }
}

/// The replace rule of most trees: their own leaves, and whatever plants are.
fn or_plant(own: Block) -> impl Fn(BlockState) -> bool + Copy {
    move |state| state.block() == own || replaceable_or_plant(state)
}
