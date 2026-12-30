use crate::biome::Biome;
use crate::climate::{COMPACT_BOUND, LastResult, ParameterList, Space, parameter_distance, quantize};
use crate::context::SamplerContext;
use crate::random_state::RandomState;
use crate::volume::Volume;

const LANES: usize = 8;
const FLAT_AXES: [usize; 5] = [0, 1, 2, 3, 5];
const DEPTH_AXIS: usize = 4;
const OFFSET_AXIS: usize = 6;
const MAX_GROUPS: usize = 8;
const OUTSIDE: i32 = 1_000_000;
const SIDE: i32 = 4;
const COLUMNS: usize = 16;

type FlatTarget = [i32; FLAT_AXES.len()];

struct Boxes {
    low: [[i32; LANES]; FLAT_AXES.len()],
    last: [[i32; LANES]; FLAT_AXES.len()],
    offset: [i64; LANES],
}

struct DepthGroup {
    depth: [i64; 2],
    levels: [Vec<Boxes>; 3],
    leaves: Vec<GroupLeaf>,
}

#[derive(Clone, Copy)]
struct GroupLeaf {
    node: u32,
    order: u32,
    biome: Biome,
}

pub(crate) struct DepthGroups(Vec<DepthGroup>);

#[derive(Clone, Copy)]
struct Nearest {
    distance: i64,
    leaf: usize,
}

type ColumnNearest = [Nearest; MAX_GROUPS];

pub(crate) struct ColumnClimate<'l> {
    list: &'l ParameterList,
    groups: &'l DepthGroups,
    targets: [[i64; FLAT_AXES.len()]; COLUMNS],
    depths: Vec<f32>,
    height: usize,
    nearest: [Option<ColumnNearest>; COLUMNS],
    hints: [usize; MAX_GROUPS],
}

impl Boxes {
    const EMPTY: Boxes = Boxes { low: [[OUTSIDE; LANES]; FLAT_AXES.len()], last: [[OUTSIDE; LANES]; FLAT_AXES.len()], offset: [0; LANES] };

    #[inline]
    fn distances(&self, target: &FlatTarget) -> [i64; LANES] {
        let mut totals = self.offset;
        for ((low, last), &target) in self.low.iter().zip(&self.last).zip(target) {
            for lane in 0..LANES {
                let distance = (target - last[lane]).max(low[lane] - target).max(0);
                totals[lane] += i64::from(distance) * i64::from(distance);
            }
        }
        totals
    }

    fn bounds(&self) -> ([[i32; 2]; FLAT_AXES.len()], i64) {
        let axes = std::array::from_fn(|axis| {
            let held = |lanes: &[i32; LANES]| lanes.iter().copied().filter(|&value| value != OUTSIDE).collect::<Vec<i32>>();
            let low = held(&self.low[axis]).into_iter().min().expect("a box group is never empty");
            let last = held(&self.last[axis]).into_iter().max().expect("a box group is never empty");
            [low, last]
        });
        let held = (0..LANES).filter(|&lane| self.low[0][lane] != OUTSIDE);
        (axes, held.map(|lane| self.offset[lane]).min().expect("a box group is never empty"))
    }

    fn set(&mut self, lane: usize, axes: [[i32; 2]; FLAT_AXES.len()], offset: i64) {
        for (axis, [low, last]) in axes.into_iter().enumerate() {
            self.low[axis][lane] = low;
            self.last[axis][lane] = last;
        }
        self.offset[lane] = offset;
    }
}

fn grouped(boxes: impl Iterator<Item = ([[i32; 2]; FLAT_AXES.len()], i64)>) -> Vec<Boxes> {
    let mut groups = Vec::new();
    for (index, (axes, offset)) in boxes.enumerate() {
        if index % LANES == 0 {
            groups.push(Boxes::EMPTY);
        }
        groups.last_mut().expect("a group was just pushed").set(index % LANES, axes, offset);
    }
    groups
}

impl DepthGroups {
    pub(crate) fn new(leaves: &[(u32, Space, Biome)]) -> Option<DepthGroups> {
        let bounded = |space: &Space| space.iter().flatten().all(|bound| bound.unsigned_abs() <= COMPACT_BOUND as u64) && space.iter().all(|[low, high]| low <= high);
        if !leaves.iter().all(|(_, space, _)| bounded(space)) {
            return None;
        }
        let mut depths: Vec<[i64; 2]> = Vec::new();
        for (_, space, _) in leaves {
            if !depths.contains(&space[DEPTH_AXIS]) {
                depths.push(space[DEPTH_AXIS]);
            }
        }
        if depths.len() > MAX_GROUPS {
            return None;
        }
        Some(DepthGroups(depths.into_iter().map(|depth| DepthGroup::new(depth, leaves)).collect()))
    }
}

impl DepthGroup {
    fn new(depth: [i64; 2], leaves: &[(u32, Space, Biome)]) -> DepthGroup {
        let mut held = Vec::new();
        let mut boxes = Vec::new();
        for (order, &(node, space, biome)) in leaves.iter().enumerate() {
            if space[DEPTH_AXIS] != depth {
                continue;
            }
            held.push(GroupLeaf { node, order: order as u32, biome });
            let offset = parameter_distance(&space[OFFSET_AXIS], 0);
            boxes.push((FLAT_AXES.map(|axis| [space[axis][0] as i32, (space[axis][1] - 1) as i32]), offset * offset));
        }
        let lowest = grouped(boxes.into_iter());
        let middle = grouped(lowest.iter().map(Boxes::bounds));
        let highest = grouped(middle.iter().map(Boxes::bounds));
        DepthGroup { depth, levels: [highest, middle, lowest], leaves: held }
    }

    fn nearest(&self, target: &FlatTarget, hint: usize) -> Nearest {
        let mut best = Nearest { distance: self.levels[2][hint / LANES].distances(target)[hint % LANES], leaf: hint };
        for at in 0..self.levels[0].len() {
            self.descend(0, at, target, &mut best);
        }
        best
    }

    fn descend(&self, level: usize, at: usize, target: &FlatTarget, best: &mut Nearest) {
        let distances = self.levels[level][at].distances(target);
        let leaves_per_lane = LANES.pow(2 - level as u32);
        for (lane, &distance) in distances.iter().enumerate() {
            let child = at * LANES + lane;
            if distance > best.distance || distance == best.distance && child * leaves_per_lane >= best.leaf {
                continue;
            }
            if level == 2 {
                *best = Nearest { distance, leaf: child };
            } else {
                self.descend(level + 1, child, target, best);
            }
        }
    }
}

impl<'l> ColumnClimate<'l> {
    pub(crate) fn sample(list: &'l ParameterList, state: &RandomState, ctx: &mut SamplerContext, volume: &Volume) -> Option<ColumnClimate<'l>> {
        let groups = list.depth_groups()?;
        let functions = state.climate();
        if volume.size_x != SIDE || volume.size_z != SIDE || !FLAT_AXES.iter().all(|&axis| state.is_flat(functions[axis])) {
            return None;
        }
        let flat = Volume { size_y: 1, ..*volume };
        let mut targets = [[0; FLAT_AXES.len()]; COLUMNS];
        for (index, &axis) in FLAT_AXES.iter().enumerate() {
            let mut values = [0.0; COLUMNS];
            state.sample_volume(ctx, functions[axis], &mut values, &flat);
            for (target, value) in targets.iter_mut().zip(values) {
                target[index] = quantize(value);
            }
        }
        if targets.iter().flatten().any(|target| target.unsigned_abs() > COMPACT_BOUND as u64) {
            return None;
        }
        let mut depths = vec![0.0; volume.len()];
        state.sample_volume(ctx, functions[DEPTH_AXIS], &mut depths, volume);
        Some(ColumnClimate { list, groups, targets, depths, height: volume.size_y as usize, nearest: [None; COLUMNS], hints: [0; MAX_GROUPS] })
    }

    fn column(&mut self, column: usize) -> ColumnNearest {
        if let Some(nearest) = self.nearest[column] {
            return nearest;
        }
        let target = self.targets[column].map(|value| value as i32);
        let mut nearest = [Nearest { distance: i64::MAX, leaf: 0 }; MAX_GROUPS];
        for ((nearest, group), hint) in nearest.iter_mut().zip(&self.groups.0).zip(&mut self.hints) {
            *nearest = group.nearest(&target, *hint);
            *hint = nearest.leaf;
        }
        self.nearest[column] = Some(nearest);
        nearest
    }

    pub(crate) fn biome(&mut self, [x, y, z]: [i32; 3], last: &mut LastResult) -> Biome {
        let column = (x * SIDE + z) as usize;
        let depth = quantize(self.depths[column * self.height + y as usize]);
        let nearest = self.column(column);
        let mut best_distance = i64::MAX;
        let mut best: Option<GroupLeaf> = None;
        for (nearest, group) in nearest.iter().zip(&self.groups.0) {
            let away = parameter_distance(&group.depth, depth);
            let distance = nearest.distance.wrapping_add(away.wrapping_mul(away));
            let leaf = group.leaves[nearest.leaf];
            if best.is_none_or(|best| distance < best_distance || distance == best_distance && leaf.order < best.order) {
                best_distance = distance;
                best = Some(leaf);
            }
        }
        let best = best.expect("a parameter list has at least one depth group");
        if last.is(best.node) {
            return best.biome;
        }
        let [temperature, humidity, continentalness, erosion, weirdness] = self.targets[column];
        let target = [temperature, humidity, continentalness, erosion, depth, weirdness, 0];
        self.list.keep_last_if_as_near(&target, best_distance, last).unwrap_or_else(|| {
            last.set(best.node);
            best.biome
        })
    }
}
