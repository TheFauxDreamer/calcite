use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use calcite_structures::definition::structures;
use calcite_structures::place::{ChunkPlacer, Finalize, SpawnedEntity, StartStore, draw_finalize};
use calcite_structures::placement::is_structure_chunk;
use calcite_structures::references::summaries;
use calcite_structures::{Dimension, References, StructureStart, StructureState, create_references, create_structures};
use calcite_worldgen::feature::{Decorator, Region};
use calcite_worldgen::{GeneratorShape, LastResult, ProtoChunk};

use super::chunk_print;

const STARTS_PER_STRUCTURE: usize = 2;
const CHUNKS_PER_PIECE: usize = 4;

pub type Starts = HashMap<[i32; 2], Vec<StructureStart>>;

struct Store<'s>(&'s mut Starts);

impl StartStore for Store<'_> {
    fn with_start(&mut self, structure: usize, chunk: [i32; 2], place: &mut dyn FnMut(&mut StructureStart)) {
        if let Some(start) = self.0.get_mut(&chunk).and_then(|starts| starts.iter_mut().find(|start| start.structure == structure)) {
            place(start);
        }
    }
}

pub struct Timing<'t> {
    pub placement: &'t mut Duration,
    pub placed_chunks: &'t mut usize,
    pub print: bool,
}

pub struct Placing<'p> {
    pub name: &'p str,
    pub seed: i64,
    pub radius: i32,
    pub dimension: &'p Dimension<'p>,
    pub structure_state: &'p StructureState,
    pub decorator: &'p Decorator,
    pub shape: GeneratorShape,
}

pub struct Collected<'c> {
    pub out: &'c mut Vec<String>,
    pub ported: &'c HashSet<&'c str>,
}

pub type BuildTerrain<'b> = dyn FnMut(&Starts, [i32; 2], &mut LastResult) -> Vec<ProtoChunk> + 'b;

fn candidates(state: &StructureState, radius: i32) -> Vec<[i32; 2]> {
    let mut chunks = Vec::new();
    for x in -radius..radius {
        for z in -radius..radius {
            if state.possible_sets().iter().any(|&set| is_structure_chunk(state, set, x, z)) {
                chunks.push([x, z]);
            }
        }
    }
    chunks
}

fn targets(order: &[([i32; 2], usize)], generated: &Starts, ported: &HashSet<&str>) -> Vec<[i32; 2]> {
    let mut taken: HashMap<&str, usize> = HashMap::new();
    let mut kinds = HashSet::new();
    let mut targets = Vec::new();
    for (chunk, index) in order {
        let start = &generated[chunk][*index];
        let name = structures()[start.structure].name;
        if !ported.contains(name) {
            continue;
        }
        let count = taken.entry(name).or_insert(0);
        *count += 1;
        if *count > STARTS_PER_STRUCTURE {
            continue;
        }
        let first = start.pieces.first().expect("starts have pieces");
        let last = start.pieces.last().expect("starts have pieces");
        for piece in [first, last] {
            let mut added = 0;
            let mut x = piece.bb.min_x >> 4;
            while x <= piece.bb.max_x >> 4 && added < CHUNKS_PER_PIECE {
                let mut z = piece.bb.min_z >> 4;
                while z <= piece.bb.max_z >> 4 && added < CHUNKS_PER_PIECE {
                    if !targets.contains(&[x, z]) {
                        targets.push([x, z]);
                    }
                    added += 1;
                    z += 1;
                }
                x += 1;
            }
        }
        for piece in &start.pieces {
            if kinds.insert(piece.kind.id()) {
                let [x, _, z] = piece.bb.center();
                if !targets.contains(&[x >> 4, z >> 4]) {
                    targets.push([x >> 4, z >> 4]);
                }
            }
        }
    }
    targets
}

fn in_chunk(entity: &SpawnedEntity, [x, z]: [i32; 2]) -> bool {
    let [entity_x, _, entity_z] = entity.position.map(|value| value.floor() as i32);
    entity_x >> 4 == x && entity_z >> 4 == z
}

pub fn starts_in(generated: &Starts, chunk: [i32; 2]) -> &[StructureStart] {
    generated.get(&chunk).map_or(&[], Vec::as_slice)
}

pub fn place_targets(placing: &Placing, last: &mut LastResult, (collected, timing): (Collected, Timing), terrain: &mut BuildTerrain, before_decorating: &dyn Fn()) {
    let Collected { out, ported } = collected;
    let Timing { placement, placed_chunks, print } = timing;
    let mut generated: Starts = HashMap::new();
    let mut order = Vec::new();
    for chunk in candidates(placing.structure_state, placing.radius) {
        let starts = create_structures(placing.dimension, placing.structure_state, chunk, last);
        order.extend((0..starts.len()).map(|index| (chunk, index)));
        generated.insert(chunk, starts);
    }
    for target in targets(&order, &generated, ported) {
        let mut chunks = terrain(&generated, target, last);
        before_decorating();
        let references = create_references(target, |source| summaries(starts_in(&generated, source)));
        let placed = references.clone();
        let mut store = Store(&mut generated);
        let mut placer = ChunkPlacer::new(placing.seed, references, &mut store, Finalize::new(draw_finalize)).with_ground(placing.dimension);
        let mut region = Region::new(placing.seed, placing.shape, &mut chunks);
        placing.decorator.decorate_with_structures(&mut region, &mut |step, region, random, seed| {
            let begin = Instant::now();
            placer.place_step(step, region, random, seed);
            *placement += begin.elapsed();
        });
        *placed_chunks += 1;
        let entities = std::mem::take(&mut placer.entities);
        drop(placer);
        for (index, chunk) in chunks.iter().enumerate().filter(|_| print) {
            let offset = [index as i32 % 3 - 1, index as i32 / 3 - 1];
            let prefix = format!("{} {} {},{} {},{}", placing.name, placing.seed, target[0], target[1], offset[0], offset[1]);
            let spawned: Vec<SpawnedEntity> = entities.iter().filter(|entity| in_chunk(entity, [chunk.x(), chunk.z()])).cloned().collect();
            chunk_print::print(out, &prefix, chunk, &spawned);
        }
        if print {
            print_placed_starts(out, &format!("{} {} {},{}", placing.name, placing.seed, target[0], target[1]), &placed, &generated);
        }
    }
}

fn print_placed_starts(out: &mut Vec<String>, prefix: &str, references: &References, generated: &Starts) {
    let mut structures: Vec<(&str, usize)> = references.structures().map(|(structure, _)| (structures()[structure].name, structure)).collect();
    structures.sort();
    for (_, structure) in structures {
        for source in references.for_structure(structure) {
            if let Some(start) = starts_in(generated, source).iter().find(|start| start.structure == structure) {
                out.push(format!("{prefix} placed {}", start.save(source)));
            }
        }
    }
}
