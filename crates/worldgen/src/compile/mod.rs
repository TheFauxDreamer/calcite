mod facts;
mod ir;
mod lower;
mod lower_ops;
mod rewrite;

use std::collections::HashMap;
use std::sync::Arc;

use crate::definition::DefId;
use crate::interval::Interval;
use crate::providers::Generation;
use crate::sampler::{NodeId, Program};
use crate::seeding::Seeding;
use crate::wover_end::{IslandShape, WoverEnd};

use ir::{Arena, IrId};

const ALL_AXES: u8 = 7;
pub(crate) const DEFAULT_ISLAND_CELL: [i32; 2] = [8, 4];

struct Prepared {
    input: IrId,
    range: Interval,
    axes: u8,
}

pub struct Compiler<'s> {
    seeding: &'s Seeding,
    anchors: Generation,
    arena: Arena,
    prepared: Vec<Prepared>,
    cache_keys: HashMap<DefId, u32>,
    inlined: HashMap<DefId, IrId>,
    sliced: HashMap<(IrId, u8), IrId>,
    lowered: HashMap<IrId, NodeId>,
    noises: HashMap<u16, u32>,
    program: Program,
    /// Set while the terrain is compiled that has Better End's islands for vanilla's.
    islands: Option<IslandShape>,
    island_shape: Option<IslandShape>,
    erosion: Option<NodeId>,
}

#[derive(Clone, Copy, Debug)]
pub struct Function {
    pub node: NodeId,
    pub range: Interval,
}

impl<'s> Compiler<'s> {
    pub fn new(seeding: &'s Seeding, anchors: Generation) -> Compiler<'s> {
        Compiler {
            seeding,
            anchors,
            arena: Arena::default(),
            prepared: Vec::new(),
            cache_keys: HashMap::new(),
            inlined: HashMap::new(),
            sliced: HashMap::new(),
            lowered: HashMap::new(),
            noises: HashMap::new(),
            program: Program::default(),
            islands: None,
            island_shape: None,
            erosion: None,
        }
    }

    pub fn compile(&mut self, def: DefId) -> Function {
        let optimized = self.optimize(def);
        Function {
            node: self.lower(optimized),
            range: self.arena.range(optimized),
        }
    }

    /// Compiles a density with Better End's islands in place of what it interpolates (`TerrainGenerator.withIslandTerrain`),
    /// and gives the grid of the first of them.
    pub fn compile_with_islands(&mut self, def: DefId, end: Arc<WoverEnd>, erosion: Function, [min_y, height]: [i32; 2]) -> (Function, Option<IslandShape>) {
        self.program.end = Some(end);
        self.erosion = Some(erosion.node);
        self.islands = Some(IslandShape { cell_size: DEFAULT_ISLAND_CELL, min_y, height });
        let kept = (std::mem::take(&mut self.inlined), std::mem::take(&mut self.cache_keys));
        let function = self.compile(def);
        (self.inlined, self.cache_keys) = kept;
        self.islands = None;
        (function, self.island_shape)
    }

    pub fn finish(self) -> Program {
        self.program
    }

    fn optimize(&mut self, def: DefId) -> IrId {
        let inlined = self.inline(def);
        self.slice(inlined, ALL_AXES)
    }
}
