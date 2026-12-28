//! `ScatterFeature`: plants strewn around a place on the ground, in water or in the sky.

use calcite_data::{BetterEndBlock, BlockState, BonemealRule, Direction};
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_double_plant, is_end_stone, is_water_block, ray};
use super::super::maths::{HORIZONTAL, TAU, between, block_at, float_between, float_cos, float_sin, floor, length_2d};
use super::super::zone::Zone;
use super::seeds;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, relative, tag, with, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::survive::can_survive;
use crate::feature::traits::can_be_replaced;
use crate::feature::defs::ProviderDef;

const LOWEST: i32 = 5;
const LAND_REACH: i32 = 16;
const WATER_TOP: i32 = 128;
const SKY_REACH: i32 = 5;
const RIPE: &str = "3";

/// Where a scatter feature looks for its places.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Habitat {
    /// By the height of the terrain, or of everything there.
    Ground { terrain: bool },
    Water,
    Sky,
}

impl Habitat {
    /// `getCenterGround`.
    fn center<L: FeatureLevel>(self, level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3]) -> [i32; 3] {
        match self {
            Habitat::Ground { terrain } => {
                let kind = if terrain { HeightmapKind::WorldSurfaceWg } else { HeightmapKind::WorldSurface };
                [x, level.height(kind, x, z), z]
            }
            Habitat::Water => water_from(level, [x, 0, z]),
            Habitat::Sky => {
                let _ = y;
                [x, 32 + level.next_level_int(random, 192 - 32 + 1), z]
            }
        }
    }

    /// `canSpawn`.
    fn holds<L: LevelReader>(self, level: &L, center: [i32; 3]) -> bool {
        match self {
            Habitat::Ground { .. } => {
                let ground = level.block(below(center));
                center[1] >= LOWEST && (is_end_stone(ground) || tag("betterend:scatter_feature/extra_ground").contains(ground.block()))
            }
            Habitat::Water => is_water_block(level.block(center)),
            Habitat::Sky => true,
        }
    }

    /// `getYOffset`.
    fn above_center(self) -> i32 {
        if self == Habitat::Water { -5 } else { 5 }
    }

    /// `getGroundPlant`: the place itself, near where one was drawn.
    fn settle<L: FeatureLevel>(self, level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
        match self {
            Habitat::Ground { .. } => {
                let down = ray(level, [x, y, z], Direction::Down, LAND_REACH);
                let far = down > self.above_center() * 2 || down == 0 && !level.is_empty_block([x, y, z]);
                (!far).then_some([x, y - down, z])
            }
            Habitat::Water => Some(water_from(level, [x, y, z])).filter(|at| at[1] < WATER_TOP),
            Habitat::Sky => Some([x, y - SKY_REACH + level.next_level_int(random, 2 * SKY_REACH + 1), z]),
        }
    }
}

fn water_from<L: LevelReader>(level: &L, mut position: [i32; 3]) -> [i32; 3] {
    while position[1] < WATER_TOP && level.fluid(position).is_empty() {
        position = above(position);
    }
    position
}

struct Scatter {
    habitat: Habitat,
    radius: i32,
    /// One in so many places that fit gets its plant.
    chance: i32,
}

/// A place that was drawn, with the center and the radius of the whole patch.
struct Spot {
    position: [i32; 3],
    center: [i32; 3],
    radius: f32,
}

impl Spot {
    /// How far out the place is, blurred.
    fn from_center(&self, random: &mut impl RandomSource) -> f32 {
        let away = |axis: usize| (self.center[axis] - self.position[axis]) as f32;
        length_2d(away(0), away(2)) / self.radius * 0.6 + random.next_float() * 0.4
    }
}

impl Scatter {
    fn place<L: FeatureLevel, T>(
        &self,
        level: &mut L,
        random: &mut L::Random,
        origin: [i32; 3],
        mut choose: impl FnMut(&mut L, &mut L::Random, &Spot) -> Option<T>,
        mut generate: impl FnMut(&mut L, &mut L::Random, [i32; 3], T),
    ) -> bool {
        let center = self.habitat.center(level, random, origin);
        if !self.habitat.holds(level, center) {
            return false;
        }
        let radius = float_between(self.radius as f32 * 0.5, self.radius as f32, random);
        let count = floor(f64::from(radius * radius * float_between(1.5, 3.0, random)));
        let zone = Zone::of(level);
        for _ in 0..count {
            let position = block_at(center, offset_within(radius, self.habitat.above_center(), random));
            if !zone.contains(position) {
                continue;
            }
            let Some(position) = self.habitat.settle(level, random, position) else {
                continue;
            };
            let Some(chosen) = choose(level, random, &Spot { position, center, radius }) else {
                continue;
            };
            if self.chance < 2 || random.next_int_bounded(self.chance) == 0 {
                generate(level, random, position, chosen);
            }
        }
        true
    }
}

/// A place in a disc, all of it as likely.
pub(super) fn offset_within(radius: f32, height: i32, random: &mut impl RandomSource) -> [f32; 3] {
    let out = radius * f64::from(random.next_float()).sqrt() as f32;
    let angle = random.next_float() * TAU;
    [out * float_cos(angle), height as f32, out * float_sin(angle)]
}

fn when(fits: bool) -> Option<()> {
    fits.then_some(())
}

fn survives<L: LevelReader>(level: &L, name: &str, position: [i32; 3]) -> bool {
    can_survive(block(name).default_state(), level, position)
}

/// Places a plant, whole if it is two blocks high.
fn put<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], plant: BlockState) {
    if is_double_plant(plant) {
        let plant = with(plant, "rotation", &random.next_int_bounded(4).to_string());
        set(level, random, position, plant);
        set(level, random, above(position), with_flag(plant, "top", true));
    } else {
        set(level, random, position, plant);
    }
}

pub fn single_plants<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    origin: [i32; 3],
    (plant, radius, terrain): (&ProviderDef, i32, bool),
) -> bool {
    let scatter = Scatter { habitat: Habitat::Ground { terrain }, radius, chance: 1 };
    let choose = |level: &mut L, random: &mut L::Random, spot: &Spot| {
        let plant = plant.state(level, random, spot.position);
        can_survive(plant, level, spot.position).then_some(plant)
    };
    scatter.place(level, random, origin, choose, |level, random, position, plant| {
        use BetterEndBlock as Class;
        match plant.block().bonemeal_rule() {
            BonemealRule::BetterEnd(Class::PottableCropBlock) => set(level, random, position, with(plant, "age", RIPE)),
            BonemealRule::BetterEnd(Class::BasePlantWithAgeBlock | Class::CavePumpkinVineBlock) => {
                let age = random.next_int_bounded(4).to_string();
                set(level, random, position, with(plant, "age", &age));
            }
            _ => put(level, random, position, plant),
        }
    })
}

pub fn double_plants<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    origin: [i32; 3],
    (small, large, radius): (&ProviderDef, &ProviderDef, i32),
) -> bool {
    let scatter = Scatter { habitat: Habitat::Ground { terrain: true }, radius, chance: 1 };
    let choose = |level: &mut L, random: &mut L::Random, spot: &Spot| {
        let provider = if spot.from_center(random) < 0.5 { large } else { small };
        let plant = provider.state(level, random, spot.position);
        can_survive(plant, level, spot.position).then_some(plant)
    };
    scatter.place(level, random, origin, choose, put)
}

pub fn blue_vines<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    const SEED: &str = "betterend:blue_vine_seed";
    let scatter = Scatter { habitat: Habitat::Ground { terrain: true }, radius, chance: 1 };
    let choose = |level: &mut L, random: &mut L::Random, spot: &Spot| {
        let small = spot.from_center(random) > 0.5;
        survives(level, SEED, spot.position).then_some(small)
    };
    scatter.place(level, random, origin, choose, |level, random, position, small| {
        if small {
            let age = random.next_int_bounded(4).to_string();
            set(level, random, position, with(block(SEED).default_state(), "age", &age));
        } else {
            seeds::blue_vine(level, random, position);
        }
    })
}

pub fn glowing_pillars<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    let scatter = Scatter { habitat: Habitat::Ground { terrain: true }, radius, chance: 10 };
    let choose = |level: &mut L, _: &mut L::Random, spot: &Spot| when(survives(level, "betterend:glowing_pillar_seed", spot.position));
    scatter.place(level, random, origin, choose, |level, random, position, ()| seeds::glowing_pillar(level, random, position))
}

pub fn lanceleaves<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    let scatter = Scatter { habitat: Habitat::Ground { terrain: true }, radius, chance: 5 };
    let choose = |level: &mut L, _: &mut L::Random, spot: &Spot| when(survives(level, "betterend:lanceleaf_seed", spot.position));
    scatter.place(level, random, origin, choose, |level, random, position, ()| seeds::lanceleaf(level, random, position))
}

pub fn end_lotus_leaves<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    let floats = |level: &L, position: [i32; 3]| level.is_empty_block(position) && is_water_block(level.block(below(position)));
    let scatter = Scatter { habitat: Habitat::Ground { terrain: false }, radius, chance: 15 };
    let choose = |level: &mut L, _: &mut L::Random, spot: &Spot| when(floats(level, spot.position));
    let zone = Zone::of(level);
    scatter.place(level, random, origin, choose, |level, random, position, ()| {
        let [x, y, z] = position;
        let within = zone.contains([x - 1, y, z - 1]) && zone.contains([x + 1, y, z + 1]);
        if within && (x - 1..=x + 1).all(|x| (z - 1..=z + 1).all(|z| floats(level, [x, y, z]))) {
            for (at, state) in seeds::lotus_leaf(position) {
                set(level, random, at, state);
            }
        }
    })
}

/// `UnderwaterPlantFeature`, and `CharniaFeature` with a chance of its own.
pub fn underwater_plants<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    origin: [i32; 3],
    (plant, radius, chance): (&ProviderDef, i32, i32),
) -> bool {
    let scatter = Scatter { habitat: Habitat::Water, radius, chance };
    let choose = |level: &mut L, random: &mut L::Random, spot: &Spot| {
        let plant = plant.state(level, random, spot.position);
        (is_water_block(level.block(spot.position)) && can_survive(plant, level, spot.position)).then_some(plant)
    };
    scatter.place(level, random, origin, choose, put)
}

fn in_water<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    origin: [i32; 3],
    (radius, chance): (i32, i32),
    mut generate: impl FnMut(&mut L, &mut L::Random, [i32; 3]),
) -> bool {
    let scatter = Scatter { habitat: Habitat::Water, radius, chance };
    let choose = |level: &mut L, _: &mut L::Random, spot: &Spot| when(is_water_block(level.block(spot.position)));
    scatter.place(level, random, origin, choose, |level, random, position, ()| generate(level, random, position))
}

pub fn end_lilies<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    in_water(level, random, origin, (radius, 15), |level, random, position| {
        seeds::end_lily(level, random, position);
    })
}

pub fn end_lotuses<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    in_water(level, random, origin, (radius, 15), |level, random, position| {
        seeds::end_lotus(level, random, position);
    })
}

pub fn hydraluxes<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    in_water(level, random, origin, (radius, 15), |level, random, position| {
        seeds::hydralux(level, random, position);
    })
}

pub fn menger_sponges<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    let sponge = block("betterend:menger_sponge_wet").default_state();
    let lotus = block("betterend:end_lotus_stem");
    in_water(level, random, origin, (radius, 5), |level, random, position| {
        set(level, random, position, sponge);
        if !random.next_boolean() {
            return;
        }
        for direction in Direction::ALL {
            let beside = direction.relative(position);
            let state = level.block(beside);
            if state.block() != lotus && (!level.fluid(beside).is_empty() || can_be_replaced(state)) {
                set(level, random, beside, sponge);
            }
        }
    })
}

pub fn filaluxes<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], radius: i32) -> bool {
    let vine = block("betterend:filalux").default_state();
    let wings = block("betterend:filalux_wings").default_state();
    let lantern = block("betterend:filalux_lantern").default_state();
    let scatter = Scatter { habitat: Habitat::Sky, radius, chance: 10 };
    let choose = |level: &mut L, _: &mut L::Random, spot: &Spot| {
        let position = spot.position;
        let open = level.is_empty_block(position) && HORIZONTAL.iter().all(|side| level.is_empty_block(side.relative(position)));
        let is_far = |direction: Direction| ray(level, position, direction, SKY_REACH + 2) > SKY_REACH - 2;
        when(open && is_far(Direction::Up) && is_far(Direction::Down))
    };
    scatter.place(level, random, origin, choose, |level, random, position, ()| {
        set(level, random, position, lantern);
        for side in [Direction::Up].into_iter().chain(HORIZONTAL) {
            set(level, random, side.relative(position), with(wings, "facing", side.name()));
        }
        let length = between(1, 3, random);
        for depth in 1..=length {
            let shape = if depth == length { "bottom" } else if depth == 1 { "top" } else { "middle" };
            set(level, random, relative(position, Direction::Down, depth), with(vine, "shape", shape));
        }
    })
}
