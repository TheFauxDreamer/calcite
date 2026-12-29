//! The megalakes (`LakePiece`).

use std::sync::OnceLock;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::double_plant_stays;
use calcite_worldgen::feature::betterend::ground::{is_double_plant, is_end_stone, known, replaceable_or_plant};
use calcite_worldgen::feature::betterend::maths::HORIZONTAL;
use calcite_worldgen::feature::betterend::surface::top_material;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::traits::fluid;
use calcite_worldgen::feature::PosKind;
use calcite_worldgen::tags::BlockTag;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::{block, state};

use super::floor_life::{FloorLife, hash_share};
use super::skirt::{Ground, close_under_water, fill_down, height, passable, taper};
use super::view::View;
use crate::betterend::lakes::Lake;

const CLAMP_REACH: i32 = 8;
const LEAST_CLAMP: f32 = 0.01;
const GROUND_SEARCH: i32 = 32;
const SHELL: i32 = 4;
const FURTHEST_BANK: f64 = 72.0;
const MOST_RAISE: i32 = 5;
const FLUSH: f64 = 3.0;
const SHORE: f64 = 16.0;
const DIKE: i32 = 3;
const FAR_OUT: f64 = 288.0;
/// How far past the chunk its shore distances look.
const RELAX: usize = 6;
const OUTER: usize = 16 + 2 * RELAX + 2;
const INNER: usize = 16 + 2 * RELAX;

const DENSE_UNTIL: f64 = 4.0;
const THIN_FROM: f64 = 7.0;
const TAIL: f64 = 0.04;
const TAIL_UNTIL: f64 = 12.0;
const PATCH_CHANCE: f64 = 0.6;
const PATCH_SALT: i64 = 45_141;
const PICK_SALT: i64 = 24_301;
const FUR_SALT: i64 = 61_680;
const FUR_CHANCE: f64 = 0.35;

struct RimPlant {
    state: BlockState,
    weight: i32,
    soil_only: bool,
    /// Whether the block stands a little off its place, as grass does.
    is_offset: bool,
}

fn rim_plants() -> [RimPlant; 12] {
    let plant = |state, weight| RimPlant { state, weight, soil_only: false, is_offset: true };
    [
        plant(state!("betterend:jungle_grass"), 30),
        plant(state!("betterend:umbrella_moss"), 22),
        plant(state!("betterend:twisted_umbrella_moss"), 12),
        plant(state!("betterend:creeping_moss"), 12),
        plant(state!("betterend:blooming_cooksonia"), 6),
        plant(state!("betterend:salteago"), 4),
        plant(state!("betterend:vaiolush_fern"), 4),
        plant(state!("betterend:chorus_grass"), 10),
        plant(state!("betterend:shadow_plant"), 8),
        RimPlant { soil_only: true, ..plant(state!("betterend:filalux_wings"), 8) },
        RimPlant { is_offset: false, ..plant(state!("betterend:blue_vine_fur"), 5) },
        plant(state!("betterend:amber_grass"), 10),
    ]
}

struct Tags {
    soil: BlockTag,
    sand: BlockTag,
}

fn tags() -> &'static Tags {
    static TAGS: OnceLock<Tags> = OnceLock::new();
    TAGS.get_or_init(|| Tags { soil: BlockTag::load("wunder:surfaces/soil"), sand: BlockTag::load("minecraft:sand") })
}

fn is_dust(state: BlockState) -> bool {
    state.block() == block!("betterend:endstone_dust")
}

fn is_plain_end_stone(state: BlockState) -> bool {
    state.block() == block!("minecraft:end_stone")
}

fn is_loose_plant(state: BlockState) -> bool {
    !state.is_air() && fluid(state).is_empty() && replaceable_or_plant(state)
}

fn squared(value: f64) -> f64 {
    value * value
}

/// A value for each column of the chunk.
struct PerColumn<T>(Vec<T>);

impl<T: Copy> PerColumn<T> {
    fn at(&self, x: i32, z: i32) -> T {
        self.0[((x & 15) * 16 + (z & 15)) as usize]
    }
}

impl Lake {
    fn is_allowed<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> bool {
        if let Some(allowed) = self.allowed.get(x, z) {
            return allowed;
        }
        let allowed = self.biome.is(view.placing.level.biome([x, view.max_y(), z])) && (view.terrain_height(x, z) - self.center[1]).abs() < 8;
        self.allowed.put(x, z, allowed);
        allowed
    }

    /// How much of the lake a column may have, going by the columns around it.
    fn share<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> f32 {
        if let Some(share) = self.shares.get(x, z) {
            return share;
        }
        let (mut height, mut max) = (0.0f32, 0.0f32);
        for dx in -CLAMP_REACH..=CLAMP_REACH {
            for dz in -CLAMP_REACH..=CLAMP_REACH {
                let out = dx * dx + dz * dz;
                if out < CLAMP_REACH * CLAMP_REACH {
                    let part = 1.0 - f64::from(out).sqrt() as f32 / CLAMP_REACH as f32;
                    max += part;
                    height += f32::from(u8::from(self.is_allowed(view, x + dx, z + dz))) * part;
                }
            }
        }
        let share = (height / max).clamp(0.0, 1.0);
        self.shares.put(x, z, share);
        share
    }

    /// The squares of how far a column is from the middle, along x and along z, which noise bends.
    fn bent(&self, x: i32, z: i32) -> [f64; 2] {
        let (nx, nz) = (f64::from(x) * 0.1, f64::from(z) * 0.1);
        let along = |at: i32, layer: f64| squared(f64::from(at) + self.noise.eval(nx, nz, layer) * 10.0);
        [along(x - self.center[0], 100.0), along(z - self.center[2], -100.0)]
    }

    fn lift(&self, x: i32, z: i32) -> f64 {
        self.noise.eval_2d(f64::from(x) * 0.1, f64::from(z) * 0.1) * 1.5 + 1.5
    }

    fn edge<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> f64 {
        let [along_x, along_z] = self.bent(x, z);
        let under = (f64::from(self.water_level - 1) - self.lift(x, z) - f64::from(self.center[1])) * f64::from(self.aspect());
        let reach = if (along_x + along_z).sqrt() - f64::from(self.radius) > FAR_OUT {
            f64::from(self.radius * self.radius)
        } else {
            squared(f64::from(self.radius * self.share(view, x, z)))
        };
        along_x + along_z - reach + under * under
    }

    /// How far each column is from the water's edge.
    fn shore_distances<L: TemplateLevel>(&mut self, view: &View<L>) -> PerColumn<f64> {
        let [min_x, min_z] = view.min.map(|min| min - RELAX as i32 - 1);
        let mut edges = vec![0.0; OUTER * OUTER];
        for x in 0..OUTER {
            for z in 0..OUTER {
                edges[x * OUTER + z] = self.edge(view, min_x + x as i32, min_z + z as i32);
            }
        }
        let mut raw = vec![0.0; INNER * INNER];
        for x in 0..INNER {
            for z in 0..INNER {
                let at = (x + 1) * OUTER + z + 1;
                let along_x = (edges[at + OUTER] - edges[at - OUTER]) * 0.5;
                let along_z = (edges[at + 1] - edges[at - 1]) * 0.5;
                let slope: f64 = along_x * along_x + along_z * along_z;
                raw[x * INNER + z] = edges[at] / slope.sqrt().max(1.0);
            }
        }
        let mut distances = vec![0.0; 256];
        for x in 0..16 {
            for z in 0..16 {
                let mut best: f64 = raw[(x + RELAX) * INNER + z + RELAX];
                for dx in 0..=2 * RELAX {
                    for dz in 0..=2 * RELAX {
                        let [far_x, far_z] = [dx, dz].map(|at| at as i32 - RELAX as i32);
                        let distance = raw[(x + dx) * INNER + z + dz] + f64::from(far_x * far_x + far_z * far_z).sqrt();
                        if distance < best {
                            best = distance;
                        }
                    }
                }
                distances[x * 16 + z] = best;
            }
        }
        PerColumn(distances)
    }

    /// The ground's material in each column, before the lake changes it.
    fn materials<L: TemplateLevel>(&self, view: &View<L>) -> PerColumn<BlockState> {
        let fallback = self.biome.id().map_or(known().end_stone, top_material);
        let heights = self.lowest().max(view.min_y())..=self.highest();
        let material = |x: i32, z: i32| {
            let ground = heights.clone().rev().map(|y| view.block([x, y, z])).find(|&state| fluid(state).is_empty() && !passable(state));
            let ground = ground.filter(|&state| known().terrain.contains(state.block()) && !is_plain_end_stone(state) && !is_dust(state));
            ground.map_or(fallback, |state| state.block().default_state())
        };
        PerColumn((0..256).map(|column| material(column >> 4, column & 15)).collect())
    }

    /// Bare end stone in patches among the shore's own ground.
    fn patched(&self, material: BlockState, [x, z]: [i32; 2], bias: f64) -> BlockState {
        if self.noise.eval(f64::from(x) * 0.1, f64::from(z) * 0.1, 200.0) < bias { known().end_stone } else { material }
    }

    fn chance(&self, column: [i32; 2], salt: i64) -> f64 {
        hash_share(column, i64::from(self.seed) + salt)
    }

    fn has_plant(&self, column: [i32; 2], out: f64) -> bool {
        let chance = match out {
            _ if out >= SHORE => return false,
            _ if out <= DENSE_UNTIL => 1.0,
            _ if out < THIN_FROM => TAIL + 0.96 * (1.0 - smooth((out - DENSE_UNTIL) / 3.0)),
            _ if out <= TAIL_UNTIL => TAIL,
            _ => TAIL * (SHORE - out) / 4.0,
        };
        self.chance(column, 0) < chance
    }

    fn has_moss(&self, column: [i32; 2], out: f64) -> bool {
        let [x, z] = column.map(|at| f64::from(at) * 0.12);
        if self.noise.eval(x, z, 800.0) < -0.15 {
            return false;
        }
        let mut chance = PATCH_CHANCE;
        if out > DENSE_UNTIL {
            chance *= 1.0 - smooth(((out - DENSE_UNTIL) / 3.0).min(1.0));
        }
        self.chance(column, PATCH_SALT) < chance
    }
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

pub fn place<L: TemplateLevel>(lake: &mut Lake, view: &mut View<L>) {
    let materials = lake.materials(view);
    let distances = lake.shore_distances(view);
    let [min_x, min_z] = view.min;
    for x in min_x..min_x + 16 {
        for z in min_z..min_z + 16 {
            let share = lake.share(view, x, z);
            Column { lake, x, z, share, out: distances.at(x, z), material: materials.at(x, z) }.place(view);
        }
    }
    place_shore(lake, view, &distances, &materials);
    fix_water(lake, view, &materials);
    FloorLife { surface: lake.water_level - 1, biome: lake.biome.id(), seed: i64::from(lake.seed) }.place(view);
}

struct Column<'l> {
    lake: &'l Lake,
    x: i32,
    z: i32,
    share: f32,
    /// How far out from the water's edge.
    out: f64,
    material: BlockState,
}

impl Column<'_> {
    fn position(&self, y: i32) -> [i32; 3] {
        [self.x, y, self.z]
    }

    fn patched(&self, bias: f64) -> BlockState {
        self.lake.patched(self.material, [self.x, self.z], bias)
    }

    fn profile(&self, surface: i32) -> i32 {
        height(&self.lake.noise, [self.x, self.z], self.out, surface)
    }

    fn place<L: TemplateLevel>(&self, view: &mut View<L>) {
        let surface = self.lake.water_level - 1;
        let bank = self.raise_bank(view, surface);
        if self.out < FURTHEST_BANK && self.share >= LEAST_CLAMP {
            self.cut_back(view, surface + 1, 2 * surface + 1 - self.profile(surface));
        }
        if self.share < LEAST_CLAMP {
            return;
        }
        self.dig(view, bank);
        if self.out <= FLUSH && view.fluid(self.position(surface)).is_empty() {
            let ground = Ground::probe(view, self.position(surface), GROUND_SEARCH);
            if ground.fluid_top.is_none() && ground.ground.is_some_and(|y| y < surface) {
                ground.fill(view, self.position(surface), self.patched(-0.55), SHELL);
            }
        }
        if self.out <= SHORE + 1.0 {
            close_under_water(view, self.position(surface), GROUND_SEARCH);
        }
    }

    /// Raises low ground beside the lake. Gives how high it is now.
    fn raise_bank<L: TemplateLevel>(&self, view: &mut View<L>, surface: i32) -> i32 {
        if self.out <= 0.0 || self.out >= FURTHEST_BANK {
            return surface;
        }
        let ground = Ground::probe(view, self.position(surface), GROUND_SEARCH);
        let Some(low) = ground.reference().filter(|&low| low < surface) else {
            return surface;
        };
        let bank = taper(low, self.profile(surface), MOST_RAISE);
        if bank > low {
            ground.fill(view, self.position(bank), self.patched(-0.55), SHELL);
        }
        bank
    }

    /// Lowers ground that stands over the shore.
    fn cut_back<L: TemplateLevel>(&self, view: &mut View<L>, from: i32, envelope: i32) {
        let mut top = from - 1;
        for y in from..from + GROUND_SEARCH {
            let state = view.block(self.position(y));
            if passable(state) {
                break;
            }
            if !fluid(state).is_empty() || !(known().terrain.contains(state.block()) || is_end_stone(state)) {
                return;
            }
            top = y;
        }
        if top < from || (top + 1..=top + 4).any(|y| !passable(view.block(self.position(y)))) {
            return;
        }
        let low = (from - 1).max(top - (taper(envelope, top, MOST_RAISE) - envelope));
        if low >= top || (low + 1..=top).any(|y| self.is_near_fluid(view, y)) {
            return;
        }
        let surface = view.block(self.position(top));
        for y in (low + 1..=top + 4).rev() {
            view.set(self.position(y), BlockState::AIR);
        }
        if known().terrain.contains(surface.block()) {
            view.set(self.position(low), surface);
        }
    }

    /// Whether there is a fluid above, or within the chunk beside.
    fn is_near_fluid<L: TemplateLevel>(&self, view: &View<L>, y: i32) -> bool {
        if !view.fluid(self.position(y + 1)).is_empty() {
            return true;
        }
        let [x, z] = [self.x, self.z].map(|at| at & 15);
        for far_x in (x - DIKE).max(0)..=(x + DIKE).min(15) {
            let left = DIKE - (far_x - x).abs();
            for far_z in (z - left).max(0)..=(z + left).min(15) {
                if [far_x, far_z] != [x, z] && !view.fluid([far_x, y, far_z]).is_empty() {
                    return true;
                }
            }
        }
        false
    }

    fn dig<L: TemplateLevel>(&self, view: &mut View<L>, bank: i32) {
        let lake = self.lake;
        let center_y = lake.center[1];
        let [along_x, along_z] = lake.bent(self.x, self.z);
        let lift = lake.lift(self.x, self.z);
        let reach = f64::from(lake.radius * self.share);
        let rim = squared(reach + 8.0) + 100.0;
        let reach = squared(reach);
        for level in (lake.lowest()..=lake.highest()).rev() {
            let y = (f64::from(level) + lift) as i32;
            let under = (level - center_y) as f32 * lake.aspect();
            let distance = along_x + f64::from(under * under) + along_z;
            if distance < reach {
                let state = view.block(self.position(y));
                if is_end_stone(state) || state.is_air() || is_loose_plant(state) {
                    let is_dry = y >= lake.water_level;
                    if !is_dry || state.is_air() || !self.is_near_fluid(view, y) {
                        view.set(self.position(y), if is_dry { state!("minecraft:cave_air") } else { known().water });
                    }
                }
            } else if distance <= rim && y < center_y && y <= bank {
                self.line(view, y, (distance - reach) / (rim - reach));
            }
        }
    }

    /// Lines the lake, so much the less often the further out.
    fn line<L: TemplateLevel>(&self, view: &mut View<L>, y: i32, along: f64) {
        let position = self.position(y);
        let state = view.block(position);
        let level = &*view.placing.level;
        if !fluid(state).is_empty() || level.collision_shape_full_block(state, position) || level.redstone_conductor(state, position) {
            return;
        }
        let over = view.block(self.position(y + 3));
        let lining = if !view.is_air(self.position(y + 1)) {
            if fluid(over).is_empty() { known().end_stone } else { state!("betterend:endstone_dust") }
        } else if over.is_air() {
            self.patched(-0.55)
        } else {
            self.patched(0.0)
        };
        let chance = if along > 0.85 { 0.2 } else if along > 0.6 { 0.5 } else { 1.0 };
        if chance >= 1.0 || view.random().next_double() < chance {
            view.set(position, lining);
            fill_down(view, self.position(y - 1));
        }
    }
}

fn place_shore<L: TemplateLevel>(lake: &Lake, view: &mut View<L>, distances: &PerColumn<f64>, materials: &PerColumn<BlockState>) {
    let surface = lake.water_level - 1;
    let [min_x, min_z] = view.min;
    let plants = rim_plants();
    for x in min_x..min_x + 16 {
        for z in min_z..min_z + 16 {
            let out = distances.at(x, z);
            if out >= SHORE {
                continue;
            }
            let has_moss = out < THIN_FROM && lake.has_moss([x, z], out);
            if !has_moss && !lake.has_plant([x, z], out) {
                continue;
            }
            let mut y = surface + 8;
            while y > surface - 12 && passable(view.block([x, y, z])) && view.fluid([x, y, z]).is_empty() {
                y -= 1;
            }
            let top = view.block([x, y, z]);
            if !fluid(top).is_empty() || passable(top) || !view.is_air([x, y + 1, z]) {
                continue;
            }
            if has_moss && (is_plain_end_stone(top) || is_dust(top) || tags().sand.contains(top.block())) {
                let material = materials.at(x, z);
                view.set([x, y, z], if tags().soil.contains(material.block()) { material } else { state!("betterend:end_moss") });
            }
            if lake.has_plant([x, z], out) {
                place_rim_plant(lake, view, &plants, [x, y, z]);
            }
        }
    }
}

fn place_rim_plant<L: TemplateLevel>(lake: &Lake, view: &mut View<L>, plants: &[RimPlant], [x, y, z]: [i32; 3]) {
    let ground = view.block([x, y, z]);
    let is_soil = tags().soil.contains(ground.block()) && !is_dust(ground) && !tags().sand.contains(ground.block()) && !is_plain_end_stone(ground);
    let at = [x, y + 1, z];
    let fitting: Vec<&RimPlant> = plants.iter().filter(|plant| (is_soil || !plant.soil_only) && can_survive(plant.state, view.placing.level, at)).collect();
    let total: i32 = fitting.iter().map(|plant| plant.weight).sum();
    let mut pick = lake.chance([x, z], PICK_SALT) * f64::from(total);
    for plant in fitting {
        pick -= f64::from(plant.weight);
        if pick < 0.0 {
            if plant.is_offset || lake.chance([x, z], FUR_SALT) < FUR_CHANCE {
                view.set(at, plant.state);
            }
            return;
        }
    }
}

/// Holds the water in, and takes away what has nothing to stand on any more.
fn fix_water<L: TemplateLevel>(lake: &Lake, view: &mut View<L>, materials: &PerColumn<BlockState>) {
    let [min_x, min_z] = view.min;
    for x in 0..16 {
        for z in 0..16 {
            let column = [min_x + x, min_z + z];
            for y in lake.lowest()..=lake.bounding_box().max_y {
                let position = [x, y, z];
                if view.fluid(position).is_empty() {
                    fix_dry(view, position);
                    continue;
                }
                let is_inside = |at: i32| at > 1 && at < 15;
                let leaks = view.is_air([x, y - 1, z])
                    || is_inside(x) && is_inside(z) && HORIZONTAL.iter().any(|&side: &Direction| view.is_air(side.relative(position)));
                if leaks {
                    let above = view.block([x, y + 1, z]);
                    let state = if above.is_air() {
                        lake.patched(materials.at(x, z), column, 0.0)
                    } else if fluid(above).is_empty() {
                        known().end_stone
                    } else {
                        state!("betterend:endstone_dust")
                    };
                    place_pillar(view, position, state);
                }
            }
        }
    }
}

fn place_pillar<L: TemplateLevel>(view: &mut View<L>, [x, y, z]: [i32; 3], top: BlockState) {
    view.set([x, y, z], top);
    let mut y = y - 1;
    while !view.fluid([x, y, z]).is_empty() {
        view.set([x, y, z], known().end_stone);
        y -= 1;
    }
}

fn fix_dry<L: TemplateLevel>(view: &mut View<L>, position: [i32; 3]) {
    let state = view.block(position);
    let at = view.at(position);
    let level = &*view.placing.level;
    let stays = || if is_double_plant(state) { double_plant_stays(state, level, at) } else { can_survive(state, level, at) };
    if is_loose_plant(state) && !stays() {
        view.set(position, BlockState::AIR);
    } else if state.is_randomly_ticking() && level.generating_center().is_some() {
        view.level().mark_for_post_processing(at, PosKind::Fixed);
    }
}
