use calcite_data::Direction;

use crate::feature::level::FeatureLevel;

pub struct Bounds {
    min: [i32; 3],
    max: [i32; 3],
}

impl Bounds {
    pub fn empty() -> Bounds {
        Bounds { min: [i32::MAX; 3], max: [i32::MIN; 3] }
    }

    pub fn include(&mut self, position: [i32; 3]) {
        self.min = std::array::from_fn(|axis| self.min[axis].min(position[axis]));
        self.max = std::array::from_fn(|axis| self.max[axis].max(position[axis]));
    }

    pub fn min(&self) -> [i32; 3] {
        self.min
    }

    pub fn size(&self) -> [i32; 3] {
        std::array::from_fn(|axis| self.max[axis] - self.min[axis] + 1)
    }

    pub fn contains(&self, position: [i32; 3]) -> bool {
        (0..3).all(|axis| (self.min[axis]..=self.max[axis]).contains(&position[axis]))
    }

    pub fn local(&self, position: [i32; 3]) -> [i32; 3] {
        std::array::from_fn(|axis| position[axis] - self.min[axis])
    }
}

pub struct VoxelShape {
    size: [i32; 3],
    bits: Vec<bool>,
}

impl VoxelShape {
    pub fn new(size: [i32; 3]) -> VoxelShape {
        let count = size.iter().map(|&length| length as usize).product();
        VoxelShape { size, bits: vec![false; count] }
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        ((x * self.size[1] + y) * self.size[2] + z) as usize
    }

    pub fn fill(&mut self, position: [i32; 3]) {
        let index = self.index(position);
        self.bits[index] = true;
    }

    pub fn is_full(&self, position: [i32; 3]) -> bool {
        self.bits[self.index(position)]
    }
}

const PASSES: [(Direction, Direction, [usize; 3]); 3] =
    [(Direction::North, Direction::South, [0, 1, 2]), (Direction::Down, Direction::Up, [2, 0, 1]), (Direction::West, Direction::East, [1, 2, 0])];

pub fn update_shape_at_edge<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    flags: u32,
    shape: &VoxelShape,
    start: [i32; 3],
) {
    let size = shape.size.map(|length| length as usize);
    let strides = [size[1] * size[2], size[2], 1];
    for (negative, positive, [a_axis, b_axis, c_axis]) in PASSES {
        for a in 0..size[a_axis] {
            for b in 0..size[b_axis] {
                let line = a * strides[a_axis] + b * strides[b_axis];
                let mut last_full = false;
                for c in 0..=size[c_axis] {
                    let full = c != size[c_axis] && shape.bits[line + c * strides[c_axis]];
                    if full != last_full {
                        let (inside, direction) = if full { (c, negative) } else { (c - 1, positive) };
                        let mut local = [0; 3];
                        local[a_axis] = a as i32;
                        local[b_axis] = b as i32;
                        local[c_axis] = inside as i32;
                        update_face(level, random, flags, start, local, direction);
                    }
                    last_full = full;
                }
            }
        }
    }
}

fn update_face<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    flags: u32,
    start: [i32; 3],
    local: [i32; 3],
    direction: Direction,
) {
    let position: [i32; 3] = std::array::from_fn(|axis| start[axis] + local[axis]);
    let neighbor_position = direction.relative(position);
    let state = level.block(position);
    let neighbor = level.block(neighbor_position);
    let updated = level.update_shape(random, state, position, direction, neighbor);
    if updated != state {
        level.set_block(random, position, updated, flags & !1);
    }
    let updated_neighbor = level.update_shape(random, neighbor, neighbor_position, direction.opposite(), updated);
    if updated_neighbor != neighbor {
        level.set_block(random, neighbor_position, updated_neighbor, flags & !1);
    }
}
