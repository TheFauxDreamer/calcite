use std::collections::HashMap;

use calcite_data::{BlockState, Direction};
use calcite_physics::VoxelShape;

const TOUCH_TOLERANCE: f64 = 1.0e-7;

#[derive(Default)]
pub struct Occlusion {
    known: HashMap<(usize, usize, Direction), bool>,
}

impl Occlusion {
    pub fn can_pass_through_wall(&mut self, direction: Direction, (source, source_shape): (BlockState, VoxelShape), (target, target_shape): (BlockState, VoxelShape)) -> bool {
        if source_shape.is_empty() && target_shape.is_empty() {
            return true;
        }
        let passes = || !merged_face_occludes(&Grid::of(source_shape), &Grid::of(target_shape), direction);
        if source.has_dynamic_shape() || target.has_dynamic_shape() {
            return passes();
        }
        let key = (usize::from(source.id()), usize::from(target.id()), direction);
        *self.known.entry(key).or_insert_with(passes)
    }
}

struct Grid {
    shape: VoxelShape,
    coords: [Vec<f64>; 3],
}

impl Grid {
    fn of(shape: VoxelShape) -> Grid {
        let coords = std::array::from_fn(|axis| shape.coords(axis).collect());
        Grid { shape, coords }
    }

    fn coords(&self, axis: usize) -> &[f64] {
        &self.coords[axis]
    }

    fn is_full(&self, x: usize, y: usize, z: usize) -> bool {
        self.shape.is_full_wide([x, y, z].map(|cell| cell as i32))
    }
}

struct Face<'a> {
    shape: &'a Grid,
    axis: usize,
    layer: usize,
}

fn merged_face_occludes(source: &Grid, target: &Grid, direction: Direction) -> bool {
    let axis = direction.axis();
    let positive = matches!(direction, Direction::Up | Direction::South | Direction::East);
    let (first, second) = if positive { (source, target) } else { (target, source) };
    let faces = [upper_face(first, axis), lower_face(second, axis)];
    let [u, v] = other_axes(axis);
    let breaks = |axis: usize| {
        let mut points = vec![0.0, 1.0];
        for face in faces.iter().flatten() {
            points.extend(face.shape.coords(axis).iter().copied().filter(|point| (0.0..=1.0).contains(point)));
        }
        points.sort_by(f64::total_cmp);
        points.dedup();
        points
    };
    let (us, vs) = (breaks(u), breaks(v));
    us.windows(2).all(|du| {
        vs.windows(2).all(|dv| {
            let center = [(du[0] + du[1]) / 2.0, (dv[0] + dv[1]) / 2.0];
            faces.iter().flatten().any(|face| face.covers(center))
        })
    })
}

fn other_axes(axis: usize) -> [usize; 2] {
    match axis {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

fn upper_face(shape: &Grid, axis: usize) -> Option<Face<'_>> {
    let coords = shape.coords(axis);
    let cells = coords.len().checked_sub(1)?;
    let last_full = (0..cells).rev().find(|&layer| layer_has_full(shape, axis, layer))?;
    touches(coords[last_full + 1], 1.0).then_some(Face { shape, axis, layer: cells - 1 })
}

fn lower_face(shape: &Grid, axis: usize) -> Option<Face<'_>> {
    let coords = shape.coords(axis);
    let cells = coords.len().checked_sub(1)?;
    let first_full = (0..cells).find(|&layer| layer_has_full(shape, axis, layer))?;
    touches(coords[first_full], 0.0).then_some(Face { shape, axis, layer: 0 })
}

fn touches(value: f64, edge: f64) -> bool {
    (value - edge).abs() <= TOUCH_TOLERANCE
}

fn layer_has_full(shape: &Grid, axis: usize, layer: usize) -> bool {
    let [u, v] = other_axes(axis);
    let (nu, nv) = (shape.coords(u).len() - 1, shape.coords(v).len() - 1);
    (0..nu).any(|i| (0..nv).any(|j| cell_full(shape, axis, layer, i, j)))
}

fn cell_full(shape: &Grid, axis: usize, layer: usize, i: usize, j: usize) -> bool {
    match axis {
        0 => shape.is_full(layer, i, j),
        1 => shape.is_full(i, layer, j),
        _ => shape.is_full(i, j, layer),
    }
}

impl Face<'_> {
    fn covers(&self, [u, v]: [f64; 2]) -> bool {
        let [u_axis, v_axis] = other_axes(self.axis);
        let (Some(i), Some(j)) = (cell_at(self.shape.coords(u_axis), u), cell_at(self.shape.coords(v_axis), v)) else {
            return false;
        };
        cell_full(self.shape, self.axis, self.layer, i, j)
    }
}

fn cell_at(coords: &[f64], point: f64) -> Option<usize> {
    let index = coords.partition_point(|&coord| coord <= point);
    (index > 0 && index < coords.len()).then(|| index - 1)
}
