use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{is_end_stone, is_nylium, known, replaceable_or_plant};
use super::super::maths::{HORIZONTAL, between};
use super::super::sdf;
use super::super::spline;
use super::super::zone::Zone;
use super::{Wood, set, stands_on, waterlog_submerged};
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, offset, relative, with};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::can_be_replaced;

const PATCH_RADIUS: i32 = 4;

struct Blocks {
    stem: BlockState,
    hyphae: BlockState,
    hymenophore: BlockState,
    lantern: BlockState,
    cap: BlockState,
    fur: BlockState,
}

impl Blocks {
    fn new() -> Blocks {
        let state = |name: &str| block(&format!("betterend:amaranita_{name}")).default_state();
        Blocks {
            stem: state("stem"),
            hyphae: state("hyphae"),
            hymenophore: state("hymenophore"),
            lantern: state("lantern"),
            cap: state("cap"),
            fur: state("fur"),
        }
    }

    fn fur(&self, direction: Direction) -> BlockState {
        with(self.fur, "facing", direction.name())
    }
}

fn put<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) -> bool {
    let free = can_be_replaced(level.block(position));
    if free {
        set(level, random, position, state);
    }
    free
}

pub fn gigantic_amaranita<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let zone = Zone::of(level);
    let blocks = Blocks::new();
    let size = between(5, 10, random) as f32;
    let mut stem = spline::make([0.0; 3], [0.0, size, 0.0], 5);
    spline::offset_parts(&mut stem, random, [0.7, 0.0, 0.7]);
    if !spline::can_generate(&stem, 1.0, position, level, replaceable_or_plant, zone) {
        return false;
    }
    set(level, random, position, BlockState::AIR);
    let shape = spline::shape(&stem, size * 0.17, 0.2, blocks.stem);
    let [x, y, z] = spline::last(&stem);
    head(level, random, offset(position, (x + 0.5) as i32, (y + 1.5) as i32, (z + 0.5) as i32), sdf::floor(size / 1.6), &blocks);
    // The mod asks for dragon tree logs here, which a mushroom has none of.
    let dragon = Wood::of("dragon_tree");
    let (inner, outer) = (blocks.stem, blocks.hyphae);
    Fill::<L::Random>::new(shape)
        .replacing(replaceable_or_plant)
        .ignoring(move |state| dragon.has(state))
        .within(zone)
        .post(move |info, _| if info.above().block() == inner.block() && info.below().block() == inner.block() { info.state() } else { outer })
        .from(level, random, position);
    for _ in 0..3 {
        let mut strand = stem.clone();
        spline::offset_parts(&mut strand, random, [0.2, 0.0, 0.2]);
        spline::fill_force(&strand, level, random, blocks.hyphae, position, replaceable_or_plant, Some(zone));
    }
    waterlog_submerged(level, random, position, 14);
    true
}

fn head<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], radius: i32, blocks: &Blocks) {
    if radius < 2 {
        small_head(level, random, position, radius, blocks);
    } else if radius < 4 {
        medium_head(level, random, offset(position, -1, 0, -1), radius, blocks);
    } else {
        large_head(level, random, position, radius, blocks);
    }
}

/// A layer of cap blocks, those the shape leaves out excepted.
fn cap_layer<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    position: [i32; 3],
    range: std::ops::Range<i32>,
    blocks: &Blocks,
    has: impl Fn(i32, i32) -> bool,
) {
    for x in range.clone() {
        for z in range.clone() {
            if has(x, z) {
                put(level, random, offset(position, x, 0, z), blocks.cap);
            }
        }
    }
}

fn small_head<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], radius: i32, blocks: &Blocks) {
    use Direction::{East, North, South, West};
    for along in -1..2 {
        for (out, side) in [(North, East), (South, East), (East, North), (West, North)] {
            put(level, random, relative(relative(position, out, 2), side, along), blocks.hymenophore);
        }
    }
    for x in -1..2 {
        for z in -1..2 {
            let at = offset(position, x, 0, z);
            if put(level, random, at, blocks.lantern) {
                set(level, random, below(at), blocks.lantern);
                put(level, random, offset(at, 0, -2, 0), blocks.fur(Direction::Down));
            }
        }
    }
    let height = radius + 1;
    for y in 0..height {
        cap_layer(level, random, offset(position, 0, y + 1, 0), -1..2, blocks, |_, _| true);
    }
    cap_layer(level, random, offset(position, 0, height + 1, 0), -1..2, blocks, |x, z| x == 0 || z == 0);
}

/// The lanterns under the wider heads, with fur around and below them.
fn lanterns<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    position: [i32; 3],
    range: std::ops::Range<i32>,
    blocks: &Blocks,
    is_middle: impl Fn(i32) -> bool,
) {
    for x in range.clone() {
        for z in range.clone() {
            let mut at = offset(position, x, 0, z);
            if !put(level, random, at, blocks.lantern) {
                continue;
            }
            at = below(at);
            if is_middle(x) || is_middle(z) {
                set(level, random, at, blocks.lantern);
                let side = match (x, z) {
                    (0..=1, ..0) => Direction::North,
                    (0..=1, _) => Direction::South,
                    (..0, _) => Direction::West,
                    _ => Direction::East,
                };
                put(level, random, side.relative(at), blocks.fur(side));
                at = below(at);
            }
            put(level, random, at, blocks.fur(Direction::Down));
        }
    }
}

fn medium_head<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], radius: i32, blocks: &Blocks) {
    use Direction::{East, North, South, West};
    for along in -2..2 {
        for (out, distance, side) in [(North, 2, West), (South, 3, West), (East, 3, North), (West, 2, North)] {
            put(level, random, relative(relative(position, out, distance), side, along), blocks.hymenophore);
        }
    }
    let is_middle = |axis: i32| axis >> 1 == 0;
    lanterns(level, random, position, -1..3, blocks, is_middle);
    let height = radius - 1;
    for y in 0..height {
        cap_layer(level, random, offset(position, 0, y + 1, 0), -1..3, blocks, |_, _| true);
    }
    cap_layer(level, random, offset(position, 0, height + 1, 0), -1..3, blocks, |x, z| is_middle(x) || is_middle(z));
}

fn large_head<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], radius: i32, blocks: &Blocks) {
    use Direction::{East, North, South, West};
    for along in -2..3 {
        for (out, side) in [(North, East), (South, East), (East, North), (West, North)] {
            let edge = relative(relative(position, out, 3), side, along);
            for at in [edge, above(edge), out.relative(above(edge))] {
                put(level, random, at, blocks.hymenophore);
            }
        }
    }
    for at in 0..4 {
        let corner = relative(relative(above(position), HORIZONTAL[at], 3), HORIZONTAL[(at + 1) & 3], 3);
        put(level, random, corner, blocks.hymenophore);
    }
    let is_middle = |axis: i32| axis / 2 == 0;
    lanterns(level, random, position, -2..3, blocks, is_middle);
    for y in 0..3 {
        cap_layer(level, random, offset(position, 0, y + 1, 0), -2..3, blocks, |_, _| true);
    }
    for y in 4..radius + 1 {
        cap_layer(level, random, offset(position, 0, y, 0), -2..3, blocks, |x, z| {
            if y < 6 { is_middle(x) || is_middle(z) } else { (x == 0 || z == 0) && x.abs() < 2 && z.abs() < 2 }
        });
    }
}

pub fn amaranita_patch<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let is_ground = |state: BlockState| is_nylium(state) || state.block() == known().end_moss || is_end_stone(state);
    if !stands_on(level, origin, is_ground) {
        return false;
    }
    let blocks = Blocks::new();
    let mut placed = false;
    for _ in 0..between(4, 8, random) {
        let dx = between(-PATCH_RADIUS, PATCH_RADIUS, random);
        let dz = between(-PATCH_RADIUS, PATCH_RADIUS, random);
        if dx * dx + dz * dz > PATCH_RADIUS * PATCH_RADIUS {
            continue;
        }
        let (x, z) = (origin[0] + dx, origin[2] + dz);
        let surface = [x, level.height(HeightmapKind::WorldSurfaceWg, x, z), z];
        if stands_on(level, surface, is_ground) && can_be_replaced(level.block(surface)) {
            let height = between(2, 6, random);
            placed |= mushroom(level, random, surface, height, &blocks);
        }
    }
    placed
}

fn mushroom<L: FeatureLevel>(level: &mut L, random: &mut L::Random, base: [i32; 3], height: i32, blocks: &Blocks) -> bool {
    if (0..=height).any(|up| !can_be_replaced(level.block(offset(base, 0, up, 0)))) {
        return false;
    }
    for up in 0..height {
        let stem = if up != 0 && up != height - 1 { blocks.stem } else { blocks.hyphae };
        set(level, random, offset(base, 0, up, 0), stem);
    }
    let cap = offset(base, 0, height, 0);
    let glowing = random.next_int_bounded(3) == 0;
    let lantern = HORIZONTAL[random.next_int_bounded(4) as usize];
    for direction in HORIZONTAL {
        let at = direction.relative(below(cap));
        if !glowing || direction != lantern {
            put(level, random, at, blocks.hymenophore);
        } else if put(level, random, at, blocks.lantern) {
            put(level, random, below(at), blocks.fur(Direction::Down));
        }
    }
    cap_layer(level, random, cap, -1..2, blocks, |_, _| true);
    for direction in HORIZONTAL {
        put(level, random, direction.relative(above(cap)), blocks.cap);
    }
    put(level, random, above(cap), blocks.cap);
    true
}
