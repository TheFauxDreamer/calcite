use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::context::SamplerContext;
use crate::definition::Axis;
use crate::key_hasher::FastMap;
use crate::mth::chunk_key;
use crate::sampler::volume::fill_column;
use crate::sampler::{Node, NodeId, Program};
use crate::volume::Volume;

const KEPT_TILES: usize = 1 << 11;
const TILE_SIDE: i32 = 4;
const TILE_COLUMNS: usize = 16;
const NEAR_TILES: usize = 16;
const UNSET: u32 = u32::MAX;

pub(crate) struct ColumnTile {
    values: Box<[AtomicU32]>,
}

#[derive(Default)]
pub(crate) struct ColumnTiles {
    kept: FastMap<i64, Arc<ColumnTile>>,
    order: VecDeque<i64>,
}

pub(crate) type SharedTiles = Arc<Mutex<ColumnTiles>>;

pub(crate) struct NearTiles {
    shared: SharedTiles,
    slots: usize,
    near: [Option<([i32; 2], Arc<ColumnTile>)>; NEAR_TILES],
}

#[derive(Clone, Copy)]
struct TileNode {
    slot: usize,
    input: NodeId,
    slice: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Tile,
    Column,
}

impl ColumnTile {
    fn new(slots: usize) -> ColumnTile {
        ColumnTile { values: (0..slots * TILE_COLUMNS).map(|_| AtomicU32::new(UNSET)).collect() }
    }

    fn get(&self, slot: usize, column: usize) -> Option<f32> {
        let bits = self.values[slot * TILE_COLUMNS + column].load(Ordering::Relaxed);
        (bits != UNSET).then(|| f32::from_bits(bits))
    }

    fn set(&self, slot: usize, column: usize, value: f32) {
        self.values[slot * TILE_COLUMNS + column].store(value.to_bits(), Ordering::Relaxed);
    }
}

impl ColumnTiles {
    fn tile(&mut self, [x, z]: [i32; 2], slots: usize) -> Arc<ColumnTile> {
        let key = chunk_key(x, z);
        if let Some(tile) = self.kept.get(&key) {
            return Arc::clone(tile);
        }
        if self.order.len() >= KEPT_TILES
            && let Some(oldest) = self.order.pop_front()
        {
            self.kept.remove(&oldest);
        }
        let tile = Arc::new(ColumnTile::new(slots));
        self.kept.insert(key, Arc::clone(&tile));
        self.order.push_back(key);
        tile
    }
}

impl NearTiles {
    pub(crate) fn new(shared: SharedTiles, slots: usize) -> NearTiles {
        NearTiles { shared, slots, near: Default::default() }
    }

    fn tile(&mut self, at: [i32; 2]) -> Arc<ColumnTile> {
        let near = &mut self.near[((at[0] & 3) << 2 | at[1] & 3) as usize];
        if let Some((held, tile)) = near
            && *held == at
        {
            return Arc::clone(tile);
        }
        let tile = self.shared.lock().expect("no thread panics holding the column tiles").tile(at, self.slots);
        *near = Some((at, Arc::clone(&tile)));
        tile
    }
}

fn column_in_tile(block_x: i32, block_z: i32) -> usize {
    ((block_x >> 2 & 3) << 2 | block_z >> 2 & 3) as usize
}

fn is_power_of_two(scale: f64) -> bool {
    scale == 0.0 || scale.is_normal() && scale.to_bits() << 12 == 0
}

fn on_tile_columns(volume: &Volume) -> bool {
    volume.fits_on_grid([TILE_SIDE, 1, TILE_SIDE])
}

impl Program {
    pub(crate) fn is_flat(&self, id: NodeId) -> bool {
        self.flat[id as usize]
    }

    pub(super) fn node_is_flat(&self, node: &Node) -> bool {
        match node {
            Node::Constant(_) | Node::SliceY(..) => true,
            Node::Gradient(gradient) => gradient.axis != Axis::Y,
            Node::Cache { input, .. } => self.is_flat(*input),
            _ => false,
        }
    }

    pub(super) fn reads_columns_alike(&self, node: &Node) -> bool {
        let alike = |id: &NodeId| self.alike[*id as usize];
        match node {
            Node::Constant(_) | Node::Gradient(_) | Node::ShiftB(_) | Node::EndIslands => true,
            Node::External(field, _) => *field != crate::context::Field::Beardifier,
            Node::Noise { xz_scale, y_scale, .. } => is_power_of_two(*xz_scale) && is_power_of_two(*y_scale),
            Node::ShiftedXz { .. }
            | Node::Map(..)
            | Node::Zip(..)
            | Node::Abs(_)
            | Node::Square(_)
            | Node::Cube(_)
            | Node::LeakyRelu(..)
            | Node::Negate(_)
            | Node::Squeeze(_)
            | Node::Add(..)
            | Node::ConstAdd(..)
            | Node::Sub(..)
            | Node::ConstSub(..)
            | Node::Mul(..)
            | Node::ConstMul(..)
            | Node::Div(..)
            | Node::ConstDiv(..)
            | Node::Min(..)
            | Node::ConstMin(..)
            | Node::Max(..)
            | Node::ConstMax(..)
            | Node::Clamp(..)
            | Node::Lerp(..)
            | Node::LerpConstFirst(..)
            | Node::LerpConstSecond(..)
            | Node::RangeChoice { .. }
            | Node::RangeChoiceConst { .. }
            | Node::IntervalSelect { .. }
            | Node::IntervalSelectSingle { .. }
            | Node::Cache { .. }
            | Node::SliceX(..)
            | Node::SliceY(..)
            | Node::SliceZ(..)
            | Node::SliceXz(..)
            | Node::FindTopSurface { .. }
            | Node::Spline(_) => self.inputs(node).iter().all(alike),
            _ => false,
        }
    }

    pub(super) fn is_costly(&self, node: &Node) -> bool {
        matches!(node, Node::Noise { .. } | Node::ShiftB(_) | Node::ShiftedXz { .. } | Node::EndIslands)
            || self.inputs(node).iter().any(|&input| self.costly[input as usize])
    }

    pub(super) fn slot_for(&mut self, node: &Node) -> Option<usize> {
        let Node::SliceY(input, _) = node else { return None };
        if !self.alike[*input as usize] || !self.costly[*input as usize] {
            return None;
        }
        let mut inner = *input;
        while let Node::Cache { input, .. } = &self.nodes[inner as usize] {
            inner = *input;
        }
        Some(self.tile_slots[inner as usize].unwrap_or_else(|| {
            self.tile_slot_count += 1;
            self.tile_slot_count - 1
        }))
    }

    fn tile_node(&self, id: NodeId) -> Option<TileNode> {
        let slot = self.tile_slots[id as usize]?;
        let Node::SliceY(input, slice) = &self.nodes[id as usize] else { unreachable!("only sliced nodes have a slot") };
        Some(TileNode { slot, input: *input, slice: *slice })
    }

    pub(crate) fn has_tile(&self, ctx: &SamplerContext, id: NodeId, volume: &Volume) -> bool {
        ctx.has_tiles() && self.tile_slots[id as usize].is_some() && on_tile_columns(volume) && !self.reads_context(ctx, id, volume)
    }

    pub(crate) fn sample_tiles(&self, ctx: &mut SamplerContext, id: NodeId, out: &mut [f32], volume: &Volume) -> bool {
        if !self.has_tile(ctx, id, volume) {
            return false;
        }
        let node = self.tile_node(id).expect("the node has a slot");
        let dense = volume.step_x == TILE_SIDE && volume.step_z == TILE_SIDE && volume.size_x > 1 && volume.size_z > 1;
        let fill = if dense { Fill::Tile } else { Fill::Column };
        for x in 0..volume.size_x {
            let block_x = volume.block_x(x);
            for z in 0..volume.size_z {
                let value = self.tile_value(ctx, node, fill, [block_x, volume.block_z(z)]);
                fill_column(out, volume, x, z, value);
            }
        }
        true
    }

    pub(crate) fn sample_tile_point(&self, ctx: &mut SamplerContext, id: NodeId, [x, z]: [i32; 2]) -> Option<f32> {
        if (x | z) & (TILE_SIDE - 1) != 0 || !ctx.has_tiles() {
            return None;
        }
        let node = self.tile_node(id)?;
        let point = Volume::blocks([1, 1, 1], [x, node.slice, z]);
        (!self.reads_context(ctx, id, &point)).then(|| self.tile_value(ctx, node, Fill::Column, [x, z]))
    }

    fn tile_value(&self, ctx: &mut SamplerContext, node: TileNode, fill: Fill, [block_x, block_z]: [i32; 2]) -> f32 {
        let at = [block_x >> 4, block_z >> 4];
        let tile = ctx.near_tiles().tile(at);
        let column = column_in_tile(block_x, block_z);
        if let Some(value) = tile.get(node.slot, column) {
            return value;
        }
        if fill == Fill::Column {
            let mut value = [0.0; 1];
            self.sample_volume(ctx, node.input, &mut value, &Volume::blocks([1, 1, 1], [block_x, node.slice, block_z]));
            tile.set(node.slot, column, value[0]);
            return value[0];
        }
        let mut values = [0.0; TILE_COLUMNS];
        let volume = Volume::stepped([TILE_SIDE, 1, TILE_SIDE], [at[0] << 4, node.slice, at[1] << 4], [TILE_SIDE; 3]);
        self.sample_volume(ctx, node.input, &mut values, &volume);
        for (column, &value) in values.iter().enumerate() {
            tile.set(node.slot, column, value);
        }
        values[column]
    }
}
