//! `FullDataSourceV2` and `FullDataPointIdMap`: one LOD section, 64 by 64 columns of data points, how sections merge
//! into their parents, and how a chunk becomes one (`LodDataBuilder.createFromChunk`).

use std::collections::HashMap;

use crate::blocks::{AIR, FULLY_OPAQUE, Palette, PLAINS};
use crate::chunk::DhChunk;
use crate::pos::{self, WIDTH, point};

/// `FullDataSourceProviderV2.ROOT_SECTION_DETAIL_LEVEL`.
pub const ROOT_DETAIL: u8 = 6 + 20;
/// `FullDataSourceProviderV2.LEAF_SECTION_DETAIL_LEVEL`.
pub const LEAF_DETAIL: u8 = 6;

/// `EDhApiWorldGenerationStep` values.
pub mod step {
    pub const DOWN_SAMPLED: i8 = -1;
    pub const EMPTY: i8 = 0;
    pub const SURFACE: i8 = 5;
    pub const FEATURES: i8 = 8;
    pub const LIGHT: i8 = 9;
}

/// `EDhApiWorldCompressionMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldCompression {
    MergeSameBlocks = 0,
    VisuallyEqual = 1,
}

impl WorldCompression {
    pub fn parse(name: &str) -> Option<WorldCompression> {
        match name {
            "MERGE_SAME_BLOCKS" => Some(WorldCompression::MergeSameBlocks),
            "VISUALLY_EQUAL" => Some(WorldCompression::VisuallyEqual),
            _ => None,
        }
    }
}

/// A biome and block state pair's wrappers.
pub type Pair = (u32, u32);

/// `FullDataPointIdMap`: data point ids to biome and block pairs.
#[derive(Debug, Clone, Default)]
pub struct IdMap {
    pairs: Vec<Pair>,
    /// `idMap`. A map read from storage leaves it empty, so its pairs are added again on the next merge, as DH does.
    ids: HashMap<Pair, i32>,
}

impl IdMap {
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    pub fn pairs(&self) -> &[Pair] {
        &self.pairs
    }

    /// The pair with this id; DH throws for an id past the end, which only corrupt data has.
    pub fn pair(&self, id: i32) -> Pair {
        self.pairs.get(id as usize).copied().unwrap_or((0, AIR))
    }

    pub fn block(&self, id: i32) -> u32 {
        self.pair(id).1
    }

    /// `addIfNotPresentAndGetId`.
    pub fn add_if_absent(&mut self, biome: u32, block: u32) -> i32 {
        let pair = (biome, block);
        if let Some(&id) = self.ids.get(&pair) {
            return id;
        }
        let id = self.pairs.len() as i32;
        self.pairs.push(pair);
        self.ids.insert(pair, id);
        id
    }

    /// `add`: a pair that may already be there.
    fn add(&mut self, pair: Pair) {
        let id = self.pairs.len() as i32;
        self.pairs.push(pair);
        self.ids.insert(pair, id);
    }

    /// What `deserialize` builds: the pairs alone.
    pub fn read(pairs: Vec<Pair>) -> IdMap {
        IdMap { pairs, ids: HashMap::new() }
    }

    /// `mergeAndReturnRemappedEntityIds`.
    fn merge(&mut self, input: &IdMap) -> Vec<i32> {
        input.pairs.iter().map(|&(biome, block)| self.add_if_absent(biome, block)).collect()
    }

    fn clear(&mut self) {
        self.pairs.clear();
        self.ids.clear();
    }
}

/// One LOD section.
#[derive(Debug, Clone)]
pub struct DataSource {
    pub pos: i64,
    pub mapping: IdMap,
    pub last_modified: i64,
    pub created: i64,
    pub gen_steps: Vec<i8>,
    pub world_compression: Vec<i8>,
    /// Columns at `x * 64 + z`, each top down.
    pub columns: Vec<Vec<i64>>,
    pub is_empty: bool,
    pub apply_to_parent: Option<bool>,
    pub apply_to_children: Option<bool>,
    pub regenerate_leaf: Option<bool>,
    cached_hash: i32,
}

pub fn index(x: usize, z: usize) -> usize {
    x * WIDTH + z
}

/// fastutil's `AbstractLongList.hashCode`.
fn long_list_hash(values: &[i64]) -> i32 {
    values.iter().fold(1i32, |hash, &value| hash.wrapping_mul(31).wrapping_add((value ^ ((value as u64) >> 32) as i64) as i32))
}

/// fastutil's `AbstractByteList.hashCode`.
fn byte_list_hash(values: &[i8]) -> i32 {
    values.iter().fold(1i32, |hash, &value| hash.wrapping_mul(31).wrapping_add(i32::from(value)))
}

/// `ensureDataColumnOrder`: top down.
fn ensure_order(column: &mut [i64]) {
    if column.len() < 2 {
        return;
    }
    if point::bottom_y(column[0]) < point::bottom_y(column[column.len() - 1]) {
        column.reverse();
    }
}

impl DataSource {
    /// `createEmpty`.
    pub fn empty(pos: i64) -> DataSource {
        DataSource {
            pos,
            mapping: IdMap::default(),
            last_modified: 0,
            created: 0,
            gen_steps: vec![step::EMPTY; WIDTH * WIDTH],
            world_compression: vec![0; WIDTH * WIDTH],
            columns: vec![Vec::new(); WIDTH * WIDTH],
            is_empty: true,
            apply_to_parent: None,
            apply_to_children: None,
            regenerate_leaf: None,
            cached_hash: 0,
        }
    }

    pub fn detail(&self) -> u8 {
        pos::detail(self.pos)
    }

    /// `hashCode`: cached when the data last changed through `updateFromDataSource`, so light baked after that is
    /// not in it.
    pub fn hash_code(&mut self) -> i32 {
        if self.cached_hash == 0 {
            self.generate_hash();
        }
        self.cached_hash
    }

    fn generate_hash(&mut self) {
        let mut result = (self.pos ^ ((self.pos as u64) >> 32) as i64) as i32;
        let deep = self.columns.iter().fold(1i32, |hash, column| hash.wrapping_mul(31).wrapping_add(long_list_hash(column)));
        result = result.wrapping_mul(31).wrapping_add(deep);
        result = result.wrapping_mul(17).wrapping_add(byte_list_hash(&self.gen_steps));
        result = result.wrapping_mul(43).wrapping_add(byte_list_hash(&self.world_compression));
        self.cached_hash = result;
    }

    /// `updateFromDataSource`: whether this section's data changed.
    pub fn update_from(&mut self, input: &DataSource, palette: &Palette, compression: WorldCompression) -> bool {
        if input.mapping.is_empty() {
            return false;
        }
        let this_detail = self.detail();
        let input_detail = input.detail();
        let remapped = self.mapping.merge(&input.mapping);
        let changed = if input_detail == this_detail {
            let changed = self.update_from_same(input, &remapped);
            if self.apply_to_parent.is_some() || input.apply_to_parent.is_some() {
                self.apply_to_parent = Some((self.apply_to_parent.unwrap_or(false) || input.apply_to_parent.unwrap_or(false)) && this_detail < ROOT_DETAIL);
            }
            if self.apply_to_children.is_some() || input.apply_to_children.is_some() {
                self.apply_to_children = Some((self.apply_to_children.unwrap_or(false) || input.apply_to_children.unwrap_or(false)) && this_detail > LEAF_DETAIL);
            }
            if self.regenerate_leaf.is_some() || input.regenerate_leaf.is_some() {
                self.regenerate_leaf = Some(self.regenerate_leaf.unwrap_or(false) || input.regenerate_leaf.unwrap_or(false));
            }
            changed
        } else if input_detail + 1 == this_detail {
            self.update_from_below(input, palette, &remapped)
        } else if input_detail == this_detail + 1 {
            self.downsample_from_above(input, &remapped)
        } else {
            return false;
        };
        self.remove_unused_ids();
        if changed {
            if compression != WorldCompression::MergeSameBlocks {
                for x in 0..WIDTH {
                    for z in 0..WIDTH {
                        if self.columns[index(x, z)].len() > 1 {
                            self.cull_hidden(palette, x, z);
                        }
                    }
                }
            }
            self.generate_hash();
        }
        changed
    }

    /// `updateFromSameDetailLevel`.
    fn update_from_same(&mut self, input: &DataSource, remapped: &[i32]) -> bool {
        let mut changed = false;
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                let index = index(x, z);
                let this_step = self.gen_steps[index];
                let input_step = input.gen_steps[index];
                let allowed = if input_step == step::DOWN_SAMPLED && (this_step == step::EMPTY || this_step == step::DOWN_SAMPLED) {
                    true
                } else {
                    input_step != step::EMPTY && this_step <= input_step
                };
                if !allowed {
                    continue;
                }
                let incoming = &input.columns[index];
                if self.columns[index].len() != incoming.len() {
                    changed = true;
                }
                // DH compares before remapping, the ids of two maps against each other.
                if !changed && self.columns[index].iter().zip(incoming).any(|(old, new)| old != new) {
                    changed = true;
                }
                self.columns[index] = incoming.iter().map(|&value| point::remap(remapped, value)).collect();
                self.gen_steps[index] = input_step;
                self.world_compression[index] = input.world_compression[index];
                self.is_empty = false;
            }
        }
        changed
    }

    /// `updateFromOneBelowDetailLevel`: a child's 2 by 2 columns into one of this section's quarter.
    fn update_from_below(&mut self, input: &DataSource, palette: &Palette, remapped: &[i32]) -> bool {
        let first_child = pos::child(self.pos, 0);
        let offset_x = if pos::x(input.pos) == pos::x(first_child) { 0 } else { WIDTH / 2 };
        let offset_z = if pos::z(input.pos) == pos::z(first_child) { 0 } else { WIDTH / 2 };
        let mut changed = false;
        for x in (0..WIDTH).step_by(2) {
            for z in (0..WIDTH).step_by(2) {
                let index = index(x / 2 + offset_x, z / 2 + offset_z);
                let corners = [index_of(x, z), index_of(x, z + 1), index_of(x + 1, z), index_of(x + 1, z + 1)];
                self.gen_steps[index] = corners.iter().map(|&corner| input.gen_steps[corner]).fold(i8::MAX, i8::min);
                self.world_compression[index] = corners.iter().map(|&corner| input.world_compression[corner]).fold(i8::MIN, i8::max);
                let merged = merge_two_by_two(input, palette, x, z);
                if self.columns[index].len() != merged.len() {
                    changed = true;
                }
                if !changed && self.columns[index].iter().zip(&merged).any(|(old, new)| old != new) {
                    changed = true;
                }
                self.columns[index] = merged.iter().map(|&value| point::remap(remapped, value)).collect();
                self.is_empty = false;
            }
        }
        changed
    }

    /// `downsampleFromOneAboveDetailLevel`: a parent's columns, each doubled, into the columns this section lacks.
    fn downsample_from_above(&mut self, input: &DataSource, remapped: &[i32]) -> bool {
        let first_child = pos::child(input.pos, 0);
        let offset_x = if pos::x(self.pos) == pos::x(first_child) { 0 } else { WIDTH / 2 };
        let offset_z = if pos::z(self.pos) == pos::z(first_child) { 0 } else { WIDTH / 2 };
        let mut changed = false;
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                let index = index(x, z);
                let input_index = index_of(x / 2 + offset_x, z / 2 + offset_z);
                self.gen_steps[index] = step::DOWN_SAMPLED;
                self.world_compression[index] = input.world_compression[input_index];
                let empty = self.columns[index].iter().all(|&value| value == point::EMPTY);
                if empty {
                    self.columns[index] = input.columns[input_index].iter().map(|&value| point::remap(remapped, value)).collect();
                    changed = true;
                }
                self.is_empty = false;
            }
        }
        changed
    }

    /// `removeUnusedIdsAndRemap`: the map rebuilt from the ids the columns use, in the order they first appear.
    fn remove_unused_ids(&mut self) {
        let mut fresh = IdMap::default();
        let mut new_by_old: HashMap<i32, i32> = HashMap::new();
        for column in &self.columns {
            for &value in column {
                let old = point::id(value);
                let (biome, block) = self.mapping.pair(old);
                new_by_old.insert(old, fresh.add_if_absent(biome, block));
            }
        }
        self.mapping.clear();
        for &pair in &fresh.pairs {
            self.mapping.add(pair);
        }
        for column in &mut self.columns {
            for value in column.iter_mut() {
                let new = new_by_old.get(&point::id(*value)).copied().unwrap_or(0);
                *value = point::set_id(*value, new);
            }
        }
    }

    /// `FullDataOcclusionCuller.cullHiddenDatapointsInColumn`.
    fn cull_hidden(&mut self, palette: &Palette, x: usize, z: usize) {
        let neighbour = |dx: isize, dz: isize| -> Option<usize> {
            let (nx, nz) = (x as isize + dx, z as isize + dz);
            ((0..WIDTH as isize).contains(&nx) && (0..WIDTH as isize).contains(&nz)).then(|| index_of(nx as usize, nz as usize))
        };
        let (Some(pos_x), Some(neg_x), Some(pos_z), Some(neg_z)) = (neighbour(1, 0), neighbour(-1, 0), neighbour(0, 1), neighbour(0, -1)) else {
            return;
        };
        if [pos_x, neg_x, pos_z, neg_z].iter().any(|&column| self.columns[column].is_empty()) {
            return;
        }
        let center = index(x, z);
        let see_through = |source: &DataSource, value: i64| {
            let block = palette.block(source.mapping.block(point::id(value)));
            block.opacity < FULLY_OPAQUE || !block.full_block
        };
        let mut indices = [pos_x, neg_x, pos_z, neg_z].map(|column| self.columns[column].len() as isize - 1);
        let mut center_index = self.columns[center].len() as isize - 1;
        while center_index >= 0 {
            let current = self.columns[center][center_index as usize];
            let column_len = self.columns[center].len() as isize;
            let skip = see_through(self, current)
                || center_index == 0
                || see_through(self, self.columns[center][center_index as usize - 1])
                || (center_index + 1 < column_len && see_through(self, self.columns[center][center_index as usize + 1]))
                || center_index + 1 == column_len;
            if skip {
                center_index -= 1;
                continue;
            }
            let mut covered = true;
            for (side, column) in [pos_x, neg_x, pos_z, neg_z].into_iter().enumerate() {
                let result = check_occlusion(self, &see_through, current, column, indices[side]);
                if result < 0 {
                    indices[side] = !result;
                    covered = false;
                    break;
                }
                indices[side] = result;
            }
            if covered {
                let column = &mut self.columns[center];
                column.remove(center_index as usize);
                let above_index = center_index as usize - 1;
                let mut above = column[above_index];
                above = point::set_bottom_y(above, point::bottom_y(current));
                above = point::set_height(above, point::height(current) + point::height(above));
                column[above_index] = above;
            }
            center_index -= 1;
        }
    }

    /// `fillWithAir`: one air data point the height of the level in each column.
    pub fn fill_with_air(&mut self, palette: &Palette, level_height: i32, compression: WorldCompression) {
        let air = self.mapping.add_if_absent(palette.read_biome(PLAINS), AIR);
        let value = point::encode(air, level_height, 0, 0, 15);
        for index in 0..WIDTH * WIDTH {
            self.columns[index].push(value);
            self.gen_steps[index] = step::LIGHT;
            self.world_compression[index] = compression as i8;
        }
        self.is_empty = false;
    }

    /// `DhLightingEngine.bakeDataSourceSkyLight`.
    pub fn bake_sky_light(&mut self, palette: &Palette, max_sky_light: u8) {
        for column in &mut self.columns {
            for value in column.iter_mut() {
                if *value != point::EMPTY {
                    *value = point::set_sky_light(*value, 0);
                }
            }
        }
        let air: Vec<bool> = self.mapping.pairs().iter().map(|&(_, block)| palette.block(block).opacity == 0).collect();
        let is_air = |value: i64| air.get(point::id(value) as usize).copied().unwrap_or(false);
        for z in 0..WIDTH {
            for x in 0..WIDTH {
                let size = self.columns[index(x, z)].len();
                for at in 0..size {
                    let value = self.columns[index(x, z)][at];
                    if !is_air(value) {
                        continue;
                    }
                    let sky = if at == 0 {
                        max_sky_light
                    } else {
                        let above = self.columns[index(x, z)][at - 1];
                        if !is_air(above) {
                            continue;
                        }
                        point::sky_light(above)
                    };
                    let value = point::set_sky_light(value, sky);
                    self.columns[index(x, z)][at] = value;
                    light_adjacent(&mut self.columns, &is_air, x, z, value);
                }
            }
        }
        for column in &mut self.columns {
            for at in 0..column.len() {
                if at == 0 {
                    column[0] = point::set_sky_light(column[0], max_sky_light);
                    continue;
                }
                let value = column[at];
                if is_air(value) {
                    continue;
                }
                let above = column[at - 1];
                let above_light = i32::from(point::sky_light(above));
                if is_air(above) {
                    column[at] = point::set_sky_light(value, above_light as u8);
                } else {
                    let opacity = i32::from(palette.block(self.mapping.block(point::id(above))).opacity);
                    let absorbed = opacity * point::height(above);
                    if absorbed < above_light {
                        column[at] = point::set_sky_light(value, (above_light - absorbed) as u8);
                    }
                }
            }
        }
    }

    /// `setSingleColumn`.
    fn set_column(&mut self, column: Vec<i64>, x: usize, z: usize, gen_step: i8, compression: WorldCompression) {
        let index = index(x, z);
        self.columns[index] = column;
        self.gen_steps[index] = gen_step;
        self.world_compression[index] = compression as i8;
    }

    /// `clearAllNonAdjData`: every column outside the strip along `direction`'s edge left as one empty point.
    pub fn clear_all_but_edge(&mut self, edge: Edge) {
        let (min_x, max_x, min_z, max_z) = edge.bounds();
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                if (min_x..max_x).contains(&x) && (min_z..max_z).contains(&z) {
                    continue;
                }
                self.columns[index(x, z)] = vec![point::EMPTY];
            }
        }
    }
}

fn index_of(x: usize, z: usize) -> usize {
    index(x, z)
}

/// `recursivelyLightAdjacentDataPoints`.
fn light_adjacent(columns: &mut [Vec<i64>], is_air: &impl Fn(i64) -> bool, x: usize, z: usize, value: i64) {
    let light = point::sky_light(value);
    if light <= 1 {
        return;
    }
    let min_y = point::bottom_y(value);
    let max_y = point::height(value) + min_y;
    for (dx, dz) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
        let (ax, az) = (x as isize + dx, z as isize + dz);
        if !(0..WIDTH as isize).contains(&ax) || !(0..WIDTH as isize).contains(&az) {
            continue;
        }
        let (ax, az) = (ax as usize, az as usize);
        let size = columns[index(ax, az)].len();
        for at in 0..size {
            let adjacent = columns[index(ax, az)][at];
            let adjacent_min = point::bottom_y(adjacent);
            let adjacent_max = point::height(adjacent) + adjacent_min;
            if adjacent_min >= max_y {
                continue;
            }
            if adjacent_max <= min_y {
                break;
            }
            if !is_air(adjacent) {
                continue;
            }
            if light - 1 > point::sky_light(adjacent) {
                let lit = point::set_sky_light(adjacent, light - 1);
                columns[index(ax, az)][at] = lit;
                light_adjacent(columns, is_air, ax, az, lit);
            }
        }
    }
}

/// `checkOcclusion`: the index in `column` that finishes covering `center`, or its complement where nothing does.
fn check_occlusion(source: &DataSource, see_through: &impl Fn(&DataSource, i64) -> bool, center: i64, column: usize, start: isize) -> isize {
    let adjacent = &source.columns[column];
    if adjacent.is_empty() || (adjacent.len() == 1 && adjacent[0] == point::EMPTY) {
        return !start;
    }
    let bottom = point::bottom_y(center);
    let top = bottom + point::height(center);
    let mut at = start;
    while at >= 0 {
        let value = adjacent[at as usize];
        let adjacent_top = point::bottom_y(value) + point::height(value);
        if adjacent_top <= bottom {
            at -= 1;
            continue;
        }
        if see_through(source, value) {
            return !at;
        }
        if adjacent_top >= top {
            return at;
        }
        at -= 1;
    }
    !at
}

/// `mergeInputTwoByTwoDataColumn`.
fn merge_two_by_two(input: &DataSource, palette: &Palette, x: usize, z: usize) -> Vec<i64> {
    let columns: [&Vec<i64>; 4] = [&input.columns[index_of(x, z)], &input.columns[index_of(x, z + 1)], &input.columns[index_of(x + 1, z)], &input.columns[index_of(x + 1, z + 1)]];
    let mut transitions: Vec<i32> = Vec::new();
    for column in columns {
        for &value in column {
            let min_y = point::bottom_y(value);
            let max_y = min_y + point::height(value);
            if !transitions.contains(&min_y) {
                transitions.push(min_y);
            }
            if !transitions.contains(&max_y) {
                transitions.push(max_y);
            }
        }
    }
    let mut merged = Vec::new();
    if transitions.is_empty() {
        return merged;
    }
    transitions.sort_unstable();
    let mut current: [isize; 4] = columns.map(|column| column.len() as isize - 1);
    let (mut last_id, mut last_block, mut last_sky) = (0, 0u8, 0u8);
    let mut current_min = transitions[0];
    let mut accumulated = 0;
    for window in transitions.windows(2) {
        let (slice_min, slice_max) = (window[0], window[1]);
        let slice_height = slice_max - slice_min;
        let sample = slice_min + slice_height / 2;
        let mut ids = [0i32; 4];
        let mut block_lights = [0i32; 4];
        let mut sky_lights = [0i32; 4];
        for (i, column) in columns.iter().enumerate() {
            while current[i] >= 0 {
                let value = column[current[i] as usize];
                let min_y = point::bottom_y(value);
                let max_y = min_y + point::height(value);
                if sample >= max_y {
                    current[i] -= 1;
                } else if sample >= min_y {
                    ids[i] = point::id(value);
                    block_lights[i] = i32::from(point::block_light(value));
                    sky_lights[i] = i32::from(point::sky_light(value));
                    break;
                } else {
                    break;
                }
            }
        }
        let id = most_common(&ids, input, palette);
        let block_light = average_with_id(&block_lights, &ids, id) as u8;
        let sky_light = average_with_id(&sky_lights, &ids, id) as u8;
        if accumulated == 0 {
            (last_id, last_block, last_sky) = (id, block_light, sky_light);
            current_min = slice_min;
            accumulated = slice_height;
        } else if id != last_id || block_light != last_block || sky_light != last_sky {
            merged.push(point::encode(last_id, accumulated, current_min, last_block, last_sky));
            (last_id, last_block, last_sky) = (id, block_light, sky_light);
            current_min = slice_min;
            accumulated = slice_height;
        } else {
            accumulated += slice_height;
        }
    }
    if accumulated > 0 {
        merged.push(point::encode(last_id, accumulated, current_min, last_block, last_sky));
    }
    ensure_order(&mut merged);
    merged
}

/// `determineMostCommonValueInColumnSlice`, with its counting as DH has it: air is skipped, and a value matching none
/// of the first three counts for the fourth.
fn most_common(ids: &[i32; 4], input: &DataSource, palette: &Palette) -> i32 {
    let mut counts = [0; 4];
    for &value in ids {
        if palette.block(input.mapping.block(value)).air {
            continue;
        }
        if value == ids[0] {
            counts[0] += 1;
        } else if value == ids[1] {
            counts[1] += 1;
        } else if value == ids[2] {
            counts[2] += 1;
        } else {
            counts[3] += 1;
        }
    }
    let max = *counts.iter().max().expect("four counts");
    (0..4).find(|&at| counts[at] == max).map_or(ids[3], |at| ids[at])
}

/// `determineAverageValueInColumnSliceWithId`.
fn average_with_id(values: &[i32; 4], ids: &[i32; 4], winner: i32) -> i32 {
    let (sum, count) = (0..4).filter(|&at| ids[at] == winner).fold((0, 0), |(sum, count), at| (sum + values[at], count + 1));
    if count == 0 { values.iter().sum::<i32>() / 4 } else { sum / count }
}

/// The four edges a section stores apart, for neighbours to read without the whole section (`EDhDirection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    North,
    South,
    East,
    West,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::North, Edge::South, Edge::East, Edge::West];

    /// `FullDataMinMaxPosUtil.getEncodedMinMaxPos`: min and max (exclusive) x, then z.
    pub fn bounds(self) -> (usize, usize, usize, usize) {
        match self {
            Edge::North => (0, WIDTH, 0, 1),
            Edge::South => (0, WIDTH, WIDTH - 1, WIDTH),
            Edge::East => (WIDTH - 1, WIDTH, 0, WIDTH),
            Edge::West => (0, 1, 0, WIDTH),
        }
    }
}

/// `LodDataBuilder.createFromChunk`: a detail 6 section holding one chunk's 16 by 16 columns. The chunk's block light
/// must be baked.
pub fn from_chunk(palette: &Palette, chunk: &DhChunk, compression: WorldCompression) -> DataSource {
    let section = pos::of_chunk(chunk.x, chunk.z);
    let mut source = DataSource::empty(section);
    source.is_empty = false;
    source.apply_to_parent = Some(true);
    let offset_x = (chunk.x & (pos::CHUNKS_WIDE - 1)) as usize * 16;
    let offset_z = (chunk.z & (pos::CHUNKS_WIDE - 1)) as usize * 16;
    let min_non_empty = chunk.min_non_empty();
    let max_build = chunk.max_build;
    let min_build = chunk.min_build;
    for rel_x in 0..16usize {
        for rel_z in 0..16usize {
            let mut column = Vec::new();
            let mut last_y = max_build;
            let mut biome = chunk.biome(palette, rel_x, last_y, rel_z);
            let mut block = AIR;
            let mut mapped = source.mapping.add_if_absent(biome, block);
            let mut block_light = 0u8;
            let mut sky_light = 15u8;
            let mut y = chunk.non_air_height(rel_x, rel_z);
            let mut top = chunk.block(palette, rel_x, y, rel_z);
            while !palette.block(top).air && y < max_build {
                y += 1;
                top = chunk.block(palette, rel_x, y, rel_z);
            }
            let mut force_single = false;
            while y >= min_non_empty {
                let new_biome = chunk.biome(palette, rel_x, y, rel_z);
                let new_block = chunk.block(palette, rel_x, y, rel_z);
                let new_block_light = chunk.block_light.get(rel_x, y + 1, rel_z);
                let new_sky_light = chunk.sky_light.get(rel_x, y + 1, rel_z);
                if new_biome != biome || new_block != block || force_single {
                    let current = palette.block(block);
                    force_single = !current.air && !current.solid && !current.liquid && current.opacity != FULLY_OPAQUE;
                    column.push(point::encode(mapped, last_y - y, y + 1 - min_build, block_light, sky_light));
                    biome = new_biome;
                    block = new_block;
                    mapped = source.mapping.add_if_absent(biome, block);
                    block_light = new_block_light;
                    sky_light = new_sky_light;
                    last_y = y;
                }
                y -= 1;
            }
            column.push(point::encode(mapped, last_y - y, y + 1 - min_build, block_light, sky_light));
            source.set_column(column, rel_x + offset_x, rel_z + offset_z, step::LIGHT, compression);
        }
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_columns_stay_top_down() {
        let mut column = vec![point::encode(1, 4, 0, 0, 0), point::encode(2, 4, 4, 0, 0)];
        ensure_order(&mut column);
        assert_eq!(point::bottom_y(column[0]), 4);
    }

    #[test]
    fn hashes_follow_fastutil() {
        assert_eq!(long_list_hash(&[]), 1);
        assert_eq!(long_list_hash(&[1]), 32);
        assert_eq!(byte_list_hash(&[-1]), 30);
    }
}
