//! BCLib's signed distance fields (`org.betterx.bclib.sdf`), the shapes most of Better End's features are made of.

use std::cell::Cell;
use std::rc::Rc;

use calcite_data::BlockState;
use calcite_java::mth;
use calcite_math::{atan2, cos, java_clamp};
use calcite_random::RandomSource;

use super::maths::{Quaternion, Vec3, dot, dot_2d, length, length_2d, lerp, max, min};

/// What a primitive is made of.
#[derive(Clone)]
pub enum Block<'a> {
    State(BlockState),
    /// Changed between two fills of one shape.
    Changing(Rc<Cell<BlockState>>),
    At(Rc<dyn Fn([i32; 3]) -> BlockState + 'a>),
}

impl From<BlockState> for Block<'_> {
    fn from(state: BlockState) -> Self {
        Block::State(state)
    }
}

impl Block<'_> {
    fn at(&self, position: [i32; 3]) -> BlockState {
        match self {
            Block::State(state) => *state,
            Block::Changing(state) => state.get(),
            Block::At(state) => state(position),
        }
    }
}

enum Shape {
    Sphere { radius: f32 },
    Line { radius: f32, start: Vec3, end: Vec3 },
    Torus { big: f32, small: f32 },
    CappedCone { bottom: f32, top: f32, height: f32 },
    HexPrism { radius: f32, height: f32 },
    Flatland,
}

impl Shape {
    fn distance(&self, [x, y, z]: Vec3) -> f32 {
        match *self {
            Shape::Sphere { radius } => length([x, y, z]) - radius,
            Shape::Line { radius, start, end } => {
                let from_start = [x - start[0], y - start[1], z - start[2]];
                let along = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
                let part = java_clamp(dot(from_start, along) / dot(along, along), 0.0, 1.0);
                length(std::array::from_fn(|axis| from_start[axis] - along[axis] * part)) - radius
            }
            Shape::Torus { big, small } => length_2d(length_2d(x, z) - big, y) - small,
            Shape::CappedCone { bottom, top, height } => {
                let out = length_2d(x, z);
                let (slope_x, slope_y) = (top - bottom, 2.0 * height);
                let cap_x = out - min(out, if y < 0.0 { bottom } else { top });
                let cap_y = y.abs() - height;
                let part = java_clamp(dot_2d(top - out, height - y, slope_x, slope_y) / dot_2d(slope_x, slope_y, slope_x, slope_y), 0.0, 1.0);
                let side_x = out - top + slope_x * part;
                let side_y = y - height + slope_y * part;
                let sign = if side_x < 0.0 && cap_y < 0.0 { -1.0 } else { 1.0 };
                sign * f64::from(min(dot_2d(cap_x, cap_y, cap_x, cap_y), dot_2d(side_x, side_y, side_x, side_y))).sqrt() as f32
            }
            Shape::HexPrism { radius, height } => {
                let [x, y, z] = [x.abs(), y.abs(), z.abs()];
                max(y - height, max(x * 0.866_025 + z * 0.5, z) - radius)
            }
            Shape::Flatland => y,
        }
    }
}

enum Join {
    Union,
    SmoothUnion { radius: f32 },
    Subtraction,
}

enum Change<'a> {
    Rotate(Quaternion),
    Translate(Vec3),
    Scale(f32),
    Scale3(Vec3),
    Move(Rc<dyn Fn(Vec3) -> Vec3 + 'a>),
    Displace(Rc<dyn Fn(Vec3) -> f32 + 'a>),
    RandomlyDisplace { min: f32, max: f32 },
    FlatWave { rays: i32, intensity: f32, angle: f32 },
    Round(f32),
    Invert,
}

enum Node<'a> {
    Primitive { shape: Shape, block: Block<'a> },
    Pair { join: Join, first: Sdf<'a>, second: Sdf<'a>, chose_first: Cell<bool> },
    Changed { change: Change<'a>, source: Sdf<'a> },
}

/// A shape, which other shapes can share as in Java: a pair remembers which of its two the last distance came from.
#[derive(Clone)]
pub struct Sdf<'a>(Rc<Node<'a>>);

impl<'a> Sdf<'a> {
    fn primitive(shape: Shape, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf(Rc::new(Node::Primitive { shape, block: block.into() }))
    }

    pub fn sphere(radius: f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::Sphere { radius }, block)
    }

    pub fn line(radius: f32, start: Vec3, end: Vec3, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::Line { radius, start, end }, block)
    }

    pub fn torus(big: f32, small: f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::Torus { big, small }, block)
    }

    pub fn capped_cone(bottom: f32, top: f32, height: f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::CappedCone { bottom, top, height }, block)
    }

    pub fn hex_prism(radius: f32, height: f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::HexPrism { radius, height }, block)
    }

    pub fn flatland(block: impl Into<Block<'a>>) -> Sdf<'a> {
        Sdf::primitive(Shape::Flatland, block)
    }

    fn pair(self, join: Join, second: Sdf<'a>) -> Sdf<'a> {
        Sdf(Rc::new(Node::Pair { join, first: self, second, chose_first: Cell::new(false) }))
    }

    pub fn union(self, second: Sdf<'a>) -> Sdf<'a> {
        self.pair(Join::Union, second)
    }

    pub fn smooth_union(self, radius: f32, second: Sdf<'a>) -> Sdf<'a> {
        self.pair(Join::SmoothUnion { radius }, second)
    }

    pub fn subtract(self, second: Sdf<'a>) -> Sdf<'a> {
        self.pair(Join::Subtraction, second)
    }

    fn change(self, change: Change<'a>) -> Sdf<'a> {
        Sdf(Rc::new(Node::Changed { change, source: self }))
    }

    pub fn rotate(self, axis: Vec3, angle: f32) -> Sdf<'a> {
        self.change(Change::Rotate(Quaternion::around(axis, angle)))
    }

    pub fn translate(self, x: f32, y: f32, z: f32) -> Sdf<'a> {
        self.change(Change::Translate([x, y, z]))
    }

    pub fn scale(self, scale: f32) -> Sdf<'a> {
        self.change(Change::Scale(scale))
    }

    pub fn scale3(self, x: f32, y: f32, z: f32) -> Sdf<'a> {
        self.change(Change::Scale3([x, y, z]))
    }

    pub fn map_position(self, change: impl Fn(Vec3) -> Vec3 + 'a) -> Sdf<'a> {
        self.change(Change::Move(Rc::new(change)))
    }

    pub fn displace(self, displacement: impl Fn(Vec3) -> f32 + 'a) -> Sdf<'a> {
        self.change(Change::Displace(Rc::new(displacement)))
    }

    /// `SDFDisplacement` by `MHelper.randRange(min, max, random)`.
    pub fn randomly_displace(self, min: f32, max: f32) -> Sdf<'a> {
        self.change(Change::RandomlyDisplace { min, max })
    }

    pub fn flat_wave(self, rays: i32, intensity: f32, angle: f32) -> Sdf<'a> {
        self.change(Change::FlatWave { rays, intensity, angle })
    }

    pub fn round(self, radius: f32) -> Sdf<'a> {
        self.change(Change::Round(radius))
    }

    pub fn invert(self) -> Sdf<'a> {
        self.change(Change::Invert)
    }

    pub fn distance(&self, at: Vec3, random: &mut impl RandomSource) -> f32 {
        let [x, y, z] = at;
        match &*self.0 {
            Node::Primitive { shape, .. } => shape.distance(at),
            Node::Pair { join, first, second, chose_first } => {
                let a = first.distance(at, random);
                let b = second.distance(at, random);
                chose_first.set(a < b);
                match *join {
                    Join::Union => min(a, b),
                    Join::SmoothUnion { radius } => {
                        let part = java_clamp(0.5 + 0.5 * (b - a) / radius, 0.0, 1.0);
                        lerp(part, b, a) - radius * part * (1.0 - part)
                    }
                    Join::Subtraction => max(a, -b),
                }
            }
            Node::Changed { change, source } => match change {
                Change::Rotate(rotation) => source.distance(rotation.transform(at), random),
                Change::Translate([dx, dy, dz]) => source.distance([x - dx, y - dy, z - dz], random),
                Change::Scale(scale) => source.distance([x / scale, y / scale, z / scale], random) * scale,
                Change::Scale3(scale) => source.distance([x / scale[0], y / scale[1], z / scale[2]], random),
                Change::Move(change) => source.distance(change(at), random),
                Change::Displace(displacement) => source.distance(at, random) + displacement(at),
                Change::RandomlyDisplace { min, max } => {
                    let distance = source.distance(at, random);
                    distance + (min + random.next_float() * (max - min))
                }
                Change::FlatWave { rays, intensity, angle } => {
                    let turn = atan2(f64::from(x), f64::from(z)) * f64::from(*rays) + f64::from(*angle);
                    source.distance(at, random) + cos(turn) as f32 * intensity
                }
                Change::Round(radius) => source.distance(at, random) - radius,
                Change::Invert => -source.distance(at, random),
            },
        }
    }

    /// The block at a position, going by the last distance asked for.
    pub fn block(&self, position: [i32; 3]) -> BlockState {
        match &*self.0 {
            Node::Primitive { block, .. } => block.at(position),
            Node::Pair { first, second, chose_first, .. } => if chose_first.get() { first.block(position) } else { second.block(position) },
            Node::Changed { source, .. } => source.block(position),
        }
    }
}

/// `Mth.floor` of a float sum, for shapes placed by a scaled point.
pub fn floor(value: f32) -> i32 {
    mth::floor(f64::from(value))
}
