use calcite_data::{Block, BlockState, RandomTickRule};
use calcite_lighting::{ColumnLight, LightLayer};
use calcite_world::{Chunk, Section};

use super::plans::Plan;
use super::within_world;
use crate::world::Level;
use crate::world::weathering::{can_carry, stays_alive};

const SIDE: usize = 16;
const TOP_LAYER: usize = 2;
const MOST_SPAN: usize = 14;
const REACH_BELOW: usize = 3;
const LAYERS: usize = TOP_LAYER + MOST_SPAN + REACH_BELOW;
const BARE_LAYERS: usize = 4;
const WHOLE_ROW: u16 = u16::MAX;
const NOTHING: u64 = 14;
const UNKNOWN: u64 = 15;
const NOWHERE: [u64; SIDE] = [NOTHING * (u64::MAX / 15); SIDE];
const OPEN_SKY: u8 = 15;
const REMEMBERED_KINDS: usize = 32;

const TICKING: u8 = 1;
const TURF: u8 = 1 << 1;
const BASE: u8 = 1 << 2;
const STIFLES: u8 = 1 << 3;
const BARS: u8 = 1 << 4;

type Rows = [u16; SIDE];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Verdict {
    Nothing,
    Quiet { open: bool },
    Unknown,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Surface {
    lights: u64,
    base: i32,
    span: i32,
    columns: [u64; SIDE],
    open: Rows,
}

#[derive(Clone, Copy)]
struct Turf {
    block: Block,
    spread: BlockState,
    base: Block,
}

#[derive(Clone, Copy)]
struct Layer {
    ticking: Rows,
    turf: Rows,
    base: Rows,
    stifles: Rows,
    bars: Rows,
}

struct Kinds {
    turf: Turf,
    known: [(u32, u8); REMEMBERED_KINDS],
}

struct Reader<'a> {
    chunk: &'a Chunk,
    kinds: Kinds,
}

impl Surface {
    pub fn unread() -> Surface {
        Surface { lights: 0, base: 0, span: 0, columns: NOWHERE, open: [0; SIDE] }
    }

    #[inline(always)]
    pub fn verdict(&self, [x, y, z]: [i32; 3]) -> Verdict {
        let layer = y.wrapping_sub(self.base);
        if !(0..self.span).contains(&layer) {
            return Verdict::Unknown;
        }
        let (x, z) = (x & 15, (z & 15) as usize);
        match self.columns[z] >> (x << 2) & 15 {
            UNKNOWN => Verdict::Unknown,
            found if found == layer as u64 => Verdict::Quiet { open: self.open[z] >> x & 1 != 0 },
            _ => Verdict::Nothing,
        }
    }

    pub fn lights(&self) -> u64 {
        self.lights
    }

    fn note(&mut self, (x, z): (usize, usize), quiet_at: Option<u64>) {
        let shift = x << 2;
        let row = &mut self.columns[z];
        let found = match quiet_at {
            Some(layer) if *row >> shift & 15 == NOTHING => layer,
            _ => UNKNOWN,
        };
        *row = *row & !(15 << shift) | found << shift;
    }
}

impl Kinds {
    fn of(turf: Turf) -> Kinds {
        Kinds { turf, known: [(u32::MAX, 0); REMEMBERED_KINDS] }
    }

    fn describe(&self, state: BlockState) -> u8 {
        let flag = |holds: bool, flag: u8| if holds { flag } else { 0 };
        let Turf { block, spread, base } = self.turf;
        flag(state.is_randomly_ticking(), TICKING)
            | flag(state.block() == block, TURF)
            | flag(state.block() == base, BASE)
            | flag(!stays_alive(spread, state), STIFLES)
            | flag(!can_carry(spread, state), BARS)
    }

    #[inline(always)]
    fn kind(&mut self, id: u32) -> u8 {
        let slot = id as usize % REMEMBERED_KINDS;
        if self.known[slot].0 != id {
            self.known[slot] = (id, self.describe(state_of(id)));
        }
        self.known[slot].1
    }

    fn layer(&mut self, states: &[u32; SIDE * SIDE]) -> Layer {
        let mut layer = Layer { ticking: [0; SIDE], turf: [0; SIDE], base: [0; SIDE], stifles: [0; SIDE], bars: [0; SIDE] };
        for (z, row) in states.as_chunks::<SIDE>().0.iter().enumerate() {
            let kinds = row.map(|id| self.kind(id));
            let (halves, _) = kinds.as_chunks::<8>();
            let words = [u64::from_le_bytes(halves[0]), u64::from_le_bytes(halves[1])];
            layer.ticking[z] = flagged(words, TICKING);
            layer.turf[z] = flagged(words, TURF);
            layer.base[z] = flagged(words, BASE);
            layer.stifles[z] = flagged(words, STIFLES);
            layer.bars[z] = flagged(words, BARS);
        }
        layer
    }
}

fn state_of(id: u32) -> BlockState {
    u16::try_from(id).ok().and_then(BlockState::from_id).unwrap_or(BlockState::AIR)
}

fn flagged(words: [u64; 2], flag: u8) -> u16 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const GATHER: u64 = 0x0102_0408_1020_4080;
    let gathered = |word: u64| ((word >> flag.trailing_zeros() & ONES).wrapping_mul(GATHER) >> 56) as u16;
    gathered(words[0]) | gathered(words[1]) << 8
}

fn widened(rows: &Rows) -> Rows {
    let wide = rows.map(|row| row | row << 1 | row >> 1);
    std::array::from_fn(|z| wide[z] | if z > 0 { wide[z - 1] } else { 0 } | wide.get(z + 1).copied().unwrap_or(0))
}

fn columns_of(mut row: u16) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let x = (row != 0).then(|| row.trailing_zeros() as usize)?;
        row &= row - 1;
        Some(x)
    })
}

fn section_at(chunk: &Chunk, y: i32) -> Option<&Section> {
    chunk.section_index(y).map(|index| &chunk.sections[index])
}

fn read_states(chunk: &Chunk, y: i32) -> [u32; SIDE * SIDE] {
    let mut states = [0; SIDE * SIDE];
    if let Some(section) = section_at(chunk, y) {
        section.blocks.read_layer((y & 15) as usize, &mut states);
    }
    states
}

fn turf_in(states: &[u32; SIDE * SIDE]) -> Option<Turf> {
    let mut last = None;
    states.iter().find_map(|&id| {
        if last.replace(id) == Some(id) {
            return None;
        }
        let block = state_of(id).block();
        if block.random_tick_rule() != RandomTickRule::Spreading {
            return None;
        }
        Some(Turf { block, spread: block.default_state(), base: block.base_block()? })
    })
}

fn highest_turf(plan: &Plan, chunk: &Chunk) -> Option<(i32, Turf)> {
    (0..plan.len()).rev().find_map(|at| {
        let index = plan.section(at);
        let layers = chunk.sections.get(index)?.ticking_layers();
        let min_y = chunk.min_y + ((index as i32) << 4);
        (0..16).rev().filter(|layer| layers >> layer & 1 != 0).find_map(|layer| Some((min_y + layer, turf_in(&read_states(chunk, min_y + layer))?)))
    })
}

impl Reader<'_> {
    fn layer(&mut self, y: i32) -> Layer {
        self.kinds.layer(&read_states(self.chunk, y))
    }
}

fn read_surface((top, turf): (i32, Turf), chunk: &Chunk, column: Option<&ColumnLight>) -> Surface {
    let mut reader = Reader { chunk, kinds: Kinds::of(turf) };
    let above = [reader.layer(top + 2), reader.layer(top + 1)];
    let mut layers = [above[0]; LAYERS];
    layers[1] = above[1];
    let y_of = |at: usize| top + TOP_LAYER as i32 - at as i32;
    let mut covered: Rows = [0; SIDE];
    let (mut span, mut bare) = (0, 0);
    while span < MOST_SPAN && bare < BARE_LAYERS && covered != [WHOLE_ROW; SIDE] {
        let at = TOP_LAYER + span;
        layers[at] = reader.layer(y_of(at));
        bare = if layers[at].turf == [0; SIDE] { bare + 1 } else { 0 };
        covered = std::array::from_fn(|z| covered[z] | layers[at].turf[z]);
        span += 1;
    }
    for (at, layer) in layers.iter_mut().enumerate().skip(TOP_LAYER + span).take(REACH_BELOW) {
        *layer = reader.layer(y_of(at));
    }
    let open: [Rows; LAYERS] = std::array::from_fn(|at| match at.checked_sub(1) {
        Some(above) => widened(&std::array::from_fn(|z| layers[at].base[z] & !layers[above].bars[z])),
        None => [0; SIDE],
    });
    let base = y_of(TOP_LAYER + span - 1);
    let mut surface = Surface { lights: 0, base, span: span as i32, columns: NOWHERE, open: [0; SIDE] };
    let (min_x, min_z) = (chunk.x << 4, chunk.z << 4);
    let is_open = |pos: [i32; 3]| column.is_some_and(|column| column.light_value(LightLayer::Sky, pos) == OPEN_SKY && column.light_value(LightLayer::Block, pos) == 0);
    for at in TOP_LAYER..TOP_LAYER + span {
        let y = y_of(at);
        for z in 0..SIDE {
            let reachable = open[at - 1..=at + REACH_BELOW].iter().fold(0, |any, rows| any | rows[z]);
            let quiet = layers[at].turf[z] & !layers[at - 1].stifles[z] & !reachable;
            for x in columns_of(layers[at].ticking[z]) {
                let rests = quiet >> x & 1 != 0;
                surface.note((x, z), rests.then_some((y - base) as u64));
                if rests && is_open([min_x + x as i32, y + 1, min_z + z as i32]) {
                    surface.open[z] |= 1 << x;
                }
            }
        }
    }
    surface
}

impl Level {
    pub(super) fn read_surface(&self, plan: &Plan) -> Surface {
        let chunk = self.loaded_chunk(plan.pos.0, plan.pos.1).filter(|_| within_world(plan.pos));
        let found = chunk.and_then(|chunk| Some((chunk, highest_turf(plan, chunk).filter(|(top, _)| chunk.section_index(top + 1).is_some())?)));
        let Some((chunk, turf)) = found else {
            return Surface::unread();
        };
        Surface { lights: self.light.version(), ..read_surface(turf, chunk, self.light.column(plan.pos)) }
    }
}
