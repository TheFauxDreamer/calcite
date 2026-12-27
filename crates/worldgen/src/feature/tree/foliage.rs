use calcite_data::Direction;
use calcite_random::RandomSource;

use crate::feature::aether::trees as aether;
use crate::feature::blocks::{HORIZONTAL, dist_manhattan, offset, relative};
use crate::feature::defs::{FoliageDef, FoliageKind};
use crate::feature::level::FeatureLevel;
use crate::feature::tree::Grower;
use crate::feature::tree::poplar;
use crate::feature::tree::trunk::Attachment;

impl FoliageDef {
    pub fn height(&self, random: &mut impl RandomSource, tree_height: i32) -> i32 {
        match &self.kind {
            FoliageKind::Blob(height)
            | FoliageKind::Bush(height)
            | FoliageKind::Fancy(height)
            | FoliageKind::Jungle(height) => *height,
            FoliageKind::Acacia => 0,
            FoliageKind::DarkOak => 4,
            FoliageKind::AetherGoldenOak => 7,
            FoliageKind::Spruce(trunk_height) | FoliageKind::AetherCrystal(trunk_height) | FoliageKind::AetherHoliday(trunk_height) => 4.max(tree_height - trunk_height.sample(random)),
            FoliageKind::Pine(height) | FoliageKind::MegaPine(height) => height.sample(random),
            FoliageKind::RandomSpread { height, .. }
            | FoliageKind::Cherry { height, .. }
            | FoliageKind::Poplar { height, .. } => height.sample(random),
        }
    }

    pub fn radius_for(&self, random: &mut impl RandomSource, trunk_height: i32) -> i32 {
        let radius = self.radius.sample(random);
        match self.kind {
            FoliageKind::Pine(_) => radius + random.next_int_bounded((trunk_height + 1).max(1)),
            _ => radius,
        }
    }

    fn skip(&self, random: &mut impl RandomSource, dx: i32, y: i32, dz: i32, radius: i32, double_trunk: bool) -> bool {
        match self.kind {
            FoliageKind::Blob(_) => dx == radius && dz == radius && (random.next_int_bounded(2) == 0 || y == 0),
            FoliageKind::Bush(_) => dx == radius && dz == radius && random.next_int_bounded(2) == 0,
            FoliageKind::Fancy(_) => {
                let square = |value: f32| value * value;
                square(dx as f32 + 0.5) + square(dz as f32 + 0.5) > (radius * radius) as f32
            }
            FoliageKind::Acacia => {
                if y == 0 {
                    (dx > 1 || dz > 1) && dx != 0 && dz != 0
                } else {
                    dx == radius && dz == radius && radius > 0
                }
            }
            FoliageKind::AetherGoldenOak => dx * dx + (y + 2) * (y + 2) + dz * dz > 12 + random.next_int_bounded(5),
            FoliageKind::Spruce(_) | FoliageKind::Pine(_) | FoliageKind::AetherCrystal(_) | FoliageKind::AetherHoliday(_) => dx == radius && dz == radius && radius > 0,
            FoliageKind::MegaPine(_) | FoliageKind::Jungle(_) => dx + dz >= 7 || dx * dx + dz * dz > radius * radius,
            FoliageKind::DarkOak => {
                if y == -1 && !double_trunk {
                    dx == radius && dz == radius
                } else {
                    y == 1 && dx + dz > radius * 2 - 2
                }
            }
            FoliageKind::RandomSpread { .. } => false,
            FoliageKind::Cherry { wide_bottom_hole, corner_hole, .. } => {
                if y == -1 && (dx == radius || dz == radius) && random.next_float() < wide_bottom_hole {
                    return true;
                }
                let corner = dx == radius && dz == radius;
                if radius > 2 {
                    corner || dx + dz > radius * 2 - 2 && random.next_float() < corner_hole
                } else {
                    corner && random.next_float() < corner_hole
                }
            }
            FoliageKind::Poplar { .. } => {
                unreachable!("poplar foliage skips locations with its own rule")
            }
        }
    }

    fn skip_signed(
        &self,
        random: &mut impl RandomSource,
        dx: i32,
        y: i32,
        dz: i32,
        radius: i32,
        double_trunk: bool,
    ) -> bool {
        if matches!(self.kind, FoliageKind::DarkOak)
            && y == 0
            && double_trunk
            && (dx == -radius || dx >= radius)
            && (dz == -radius || dz >= radius)
        {
            return true;
        }
        let (dx, dz) = if double_trunk {
            (dx.abs().min((dx - 1).abs()), dz.abs().min((dz - 1).abs()))
        } else {
            (dx.abs(), dz.abs())
        };
        self.skip(random, dx, y, dz, radius, double_trunk)
    }
}

impl<L: FeatureLevel> Grower<'_, L> {
    pub(in crate::feature) fn leaves_row(&mut self, origin: [i32; 3], radius: i32, y: i32, double_trunk: bool) {
        let extra = i32::from(double_trunk);
        for dx in -radius..=radius + extra {
            for dz in -radius..=radius + extra {
                if !self.def.foliage.skip_signed(self.random, dx, y, dz, radius, double_trunk) {
                    self.try_place_leaf(offset(origin, dx, y, dz));
                }
            }
        }
    }

    fn leaves_row_with_hanging(
        &mut self,
        origin: [i32; 3],
        radius: i32,
        y: i32,
        double_trunk: bool,
        chances: [f32; 2],
    ) {
        self.leaves_row(origin, radius, y, double_trunk);
        let extra = i32::from(double_trunk);
        let log = offset(origin, 0, -1, 0);
        for along in HORIZONTAL {
            let to_edge = along.clockwise();
            let edge_distance =
                if matches!(to_edge, Direction::South | Direction::East) { radius + extra } else { radius };
            let mut position = relative(relative(offset(origin, 0, y - 1, 0), to_edge, edge_distance), along, -radius);
            for _ in -radius..radius + extra {
                let leaves_above = self.sets.foliage.contains(offset(position, 0, 1, 0));
                if leaves_above && self.try_extension(chances[0], log, position) {
                    self.try_extension(chances[1], log, offset(position, 0, -1, 0));
                }
                position = along.relative(position);
            }
        }
    }

    fn try_extension(&mut self, chance: f32, log: [i32; 3], position: [i32; 3]) -> bool {
        if dist_manhattan(position, log) >= 7 {
            return false;
        }
        if self.random.next_float() > chance {
            return false;
        }
        self.try_place_leaf(position)
    }
}

pub fn create<L: FeatureLevel>(tree: &mut Grower<L>, attachment: Attachment, foliage_height: i32, leaf_radius: i32) {
    let foliage = &tree.def.foliage;
    let offset_y = foliage.offset.sample(tree.random);
    let Attachment { position, radius_offset, double_trunk } = attachment;
    match foliage.kind {
        FoliageKind::Blob(_) => {
            for y in (offset_y - foliage_height..=offset_y).rev() {
                let radius = (leaf_radius + radius_offset - 1 - y / 2).max(0);
                tree.leaves_row(position, radius, y, double_trunk);
            }
        }
        FoliageKind::Bush(_) => {
            for y in (offset_y - foliage_height..=offset_y).rev() {
                tree.leaves_row(position, leaf_radius + radius_offset - 1 - y, y, double_trunk);
            }
        }
        FoliageKind::Fancy(_) => {
            for y in (offset_y - foliage_height..=offset_y).rev() {
                let radius = leaf_radius + i32::from(y != offset_y && y != offset_y - foliage_height);
                tree.leaves_row(position, radius, y, double_trunk);
            }
        }
        FoliageKind::Acacia => {
            let top = offset(position, 0, offset_y, 0);
            tree.leaves_row(top, leaf_radius + radius_offset, -1 - foliage_height, double_trunk);
            tree.leaves_row(top, leaf_radius - 1, -foliage_height, double_trunk);
            tree.leaves_row(top, leaf_radius + radius_offset - 1, 0, double_trunk);
        }
        FoliageKind::Spruce(_) => {
            let mut radius = tree.random.next_int_bounded(2);
            let (mut max_radius, mut min_radius) = (1, 0);
            for y in (-foliage_height..=offset_y).rev() {
                tree.leaves_row(position, radius, y, double_trunk);
                if radius >= max_radius {
                    radius = min_radius;
                    min_radius = 1;
                    max_radius = (max_radius + 1).min(leaf_radius + radius_offset);
                } else {
                    radius += 1;
                }
            }
        }
        FoliageKind::Pine(_) => {
            let mut radius = 0;
            for y in (offset_y - foliage_height..=offset_y).rev() {
                tree.leaves_row(position, radius, y, double_trunk);
                if radius >= 1 && y == offset_y - foliage_height + 1 {
                    radius -= 1;
                } else if radius < leaf_radius + radius_offset {
                    radius += 1;
                }
            }
        }
        FoliageKind::MegaPine(_) => {
            let mut previous = 0;
            let [x, top, z] = position;
            for y in top - foliage_height + offset_y..=top + offset_y {
                let depth = top - y;
                let smooth = leaf_radius
                    + radius_offset
                    + calcite_java::mth::floor(f64::from(depth as f32 / foliage_height as f32 * 3.5));
                let jagged = if depth > 0 && smooth == previous && y & 1 == 0 { smooth + 1 } else { smooth };
                tree.leaves_row([x, y, z], jagged, 0, double_trunk);
                previous = smooth;
            }
        }
        FoliageKind::Jungle(_) => {
            let height = if double_trunk { foliage_height } else { 1 + tree.random.next_int_bounded(2) };
            for y in (offset_y - height..=offset_y).rev() {
                tree.leaves_row(position, leaf_radius + radius_offset + 1 - y, y, double_trunk);
            }
        }
        FoliageKind::DarkOak => {
            let top = offset(position, 0, offset_y, 0);
            if double_trunk {
                tree.leaves_row(top, leaf_radius + 2, -1, true);
                tree.leaves_row(top, leaf_radius + 3, 0, true);
                tree.leaves_row(top, leaf_radius + 2, 1, true);
                if tree.random.next_boolean() {
                    tree.leaves_row(top, leaf_radius, 2, true);
                }
            } else {
                tree.leaves_row(top, leaf_radius + 2, -1, false);
                tree.leaves_row(top, leaf_radius + 1, 0, false);
            }
        }
        FoliageKind::RandomSpread { attempts, .. } => {
            for _ in 0..attempts {
                let random = &mut *tree.random;
                let dx = random.next_int_bounded(leaf_radius) - random.next_int_bounded(leaf_radius);
                let dy = random.next_int_bounded(foliage_height) - random.next_int_bounded(foliage_height);
                let dz = random.next_int_bounded(leaf_radius) - random.next_int_bounded(leaf_radius);
                tree.try_place_leaf(offset(position, dx, dy, dz));
            }
        }
        FoliageKind::Cherry { hanging, hanging_extension, .. } => {
            let top = offset(position, 0, offset_y, 0);
            let radius = leaf_radius + radius_offset - 1;
            tree.leaves_row(top, radius - 2, foliage_height - 3, double_trunk);
            tree.leaves_row(top, radius - 1, foliage_height - 4, double_trunk);
            for y in (0..=foliage_height - 5).rev() {
                tree.leaves_row(top, radius, y, double_trunk);
            }
            tree.leaves_row_with_hanging(top, radius, -1, double_trunk, [hanging, hanging_extension]);
            tree.leaves_row_with_hanging(top, radius - 1, -2, double_trunk, [hanging, hanging_extension]);
        }
        FoliageKind::AetherCrystal(_) => aether::crystal_foliage(tree, attachment, offset_y),
        FoliageKind::AetherGoldenOak => aether::golden_oak_foliage(tree, attachment, foliage_height, offset_y),
        FoliageKind::AetherHoliday(_) => aether::holiday_foliage(tree, attachment, offset_y),
        FoliageKind::Poplar { side_hole, .. } => {
            let top = offset(position, 0, offset_y, 0);
            poplar::create(tree, top, leaf_radius + radius_offset - 1, foliage_height, double_trunk, side_hole);
        }
    }
}
