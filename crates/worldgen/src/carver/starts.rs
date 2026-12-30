use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use calcite_data::TagSet;
use calcite_random::{LegacyRandom, RandomSource};

use crate::biome::{Biome, BiomeSource, biome_def};
use crate::carver::better_end::{self, EndCaves, RoundCave};
use crate::carver::canyon::Canyon;
use crate::carver::cave::{self, Room, Tunnel};
use crate::carver::{CarvingMask, RANGE};
use crate::climate::LastResult;
use crate::definition::{BiomeCarvers, CarverDef, EndTunnelDef, carvers};
use crate::key_hasher::FastMap;
use crate::mth::chunk_key;
use crate::providers::Generation;
use crate::random_state::RandomState;

const KEPT_CHUNKS: usize = 1 << 12;
const SIDE: i32 = RANGE * 2 + 1;
const SOURCES: usize = (SIDE * SIDE) as usize;
const UNTOUCHED: f64 = f64::INFINITY;
const CARVER_REGISTRY: &str = "minecraft:worldgen/carver";

pub enum CarverStart {
    Room(Room),
    Tunnel(Tunnel),
    Canyon(Box<Canyon>),
    EndRoundCave(RoundCave),
    EndTunnels(&'static EndTunnelDef),
}

type Starts = Option<Arc<[CarverStart]>>;

#[derive(Clone)]
enum Source {
    Settled(Starts),
    DrawsGaussians(Biome),
}

#[derive(Clone, Default)]
pub struct CarverBiomes(Arc<Mutex<KnownStarts>>);

#[derive(Default)]
struct KnownStarts {
    tags: u64,
    sources: FastMap<i64, Source>,
    order: VecDeque<i64>,
}

pub(crate) struct NearStarts {
    min: [i32; 2],
    starts: [Starts; SOURCES],
}

impl CarverStart {
    pub fn carve(&self, (generation, end_caves): (&Generation, Option<&EndCaves>), chunk: [i32; 2], offset: [i32; 2], mask: &mut CarvingMask) {
        match self {
            CarverStart::Room(room) => room.carve(chunk, offset, mask),
            CarverStart::Tunnel(tunnel) => tunnel.carve(chunk, offset, mask),
            CarverStart::Canyon(canyon) => canyon.carve(generation, chunk, offset, mask),
            CarverStart::EndRoundCave(cave) => cave.carve(chunk, end_caves, mask),
            // Every chunk carves its own.
            CarverStart::EndTunnels(def) => {
                if offset == [0, 0] {
                    better_end::carve_tunnels(def, chunk, end_caves, mask);
                }
            }
        }
    }
}

impl NearStarts {
    pub(crate) fn iter(&self) -> impl Iterator<Item = ([i32; 2], &[CarverStart])> {
        let min = self.min;
        self.starts.iter().enumerate().filter_map(move |(index, starts)| Some((chunk_at(min, index), &**starts.as_ref()?)))
    }
}

impl KnownStarts {
    fn forget_old_tags(&mut self) {
        let tags = calcite_data::tag_generation();
        if self.tags != tags {
            self.tags = tags;
            self.sources.clear();
            self.order.clear();
        }
    }

    fn keep(&mut self, key: i64, source: Source) {
        if self.order.len() >= KEPT_CHUNKS
            && let Some(oldest) = self.order.pop_front()
        {
            self.sources.remove(&oldest);
        }
        if self.sources.insert(key, source).is_none() {
            self.order.push_back(key);
        }
    }
}

impl Source {
    fn new(state: &RandomState, biome: Biome, at: [i32; 2]) -> Source {
        let mut random = LegacyRandom::with_pending_gaussian(UNTOUCHED);
        let starts = starts_in(state, biome, at, &mut random);
        if random.pending_gaussian() == Some(UNTOUCHED) { Source::Settled(starts) } else { Source::DrawsGaussians(biome) }
    }
}

impl CarverBiomes {
    pub(crate) fn around(&self, state: &RandomState, source: &BiomeSource, last: &mut LastResult, [x, z]: [i32; 2]) -> NearStarts {
        let min = [x - RANGE, z - RANGE];
        let known: [Option<Source>; SOURCES] = {
            let mut kept = self.0.lock().expect("no thread panics holding the carver starts");
            kept.forget_old_tags();
            std::array::from_fn(|index| {
                let [x, z] = chunk_at(min, index);
                kept.sources.get(&chunk_key(x, z)).cloned()
            })
        };
        let mut found = Vec::new();
        let mut ctx = state.cached_context();
        let mut random = LegacyRandom::new(0);
        let mut index = 0;
        let starts = known.map(|known| {
            let [x, z] = chunk_at(min, index);
            index += 1;
            let known = known.unwrap_or_else(|| {
                let biome = source.noise_biome_in(state, &mut ctx, [x << 2, 0, z << 2], last);
                let known = Source::new(state, biome, [x, z]);
                found.push((chunk_key(x, z), known.clone()));
                known
            });
            match known {
                Source::Settled(starts) => starts,
                Source::DrawsGaussians(biome) => starts_in(state, biome, [x, z], &mut random),
            }
        });
        state.release_context(ctx);
        if !found.is_empty() {
            let mut kept = self.0.lock().expect("no thread panics holding the carver starts");
            for (key, source) in found {
                kept.keep(key, source);
            }
        }
        NearStarts { min, starts }
    }
}

fn chunk_at(min: [i32; 2], index: usize) -> [i32; 2] {
    [min[0] + index as i32 / SIDE, min[1] + index as i32 % SIDE]
}

fn starts_in(state: &RandomState, biome: Biome, source: [i32; 2], random: &mut LegacyRandom) -> Starts {
    let generation = state.anchors();
    let mut starts = Vec::new();
    for (index, carver) in biome_carvers(&biome_def(biome).carvers, &calcite_data::tags()).enumerate() {
        set_large_feature_seed(random, state.seed().wrapping_add(index as i64), source);
        match &carvers()[usize::from(carver)] {
            CarverDef::Cave(def) => {
                if random.next_float() <= def.probability {
                    cave::starts(def, &generation, random, source, &mut starts);
                }
            }
            CarverDef::Canyon(def) => {
                if random.next_float() <= def.probability {
                    starts.push(CarverStart::Canyon(Box::new(Canyon::new(def, &generation, random, source))));
                }
            }
            CarverDef::EndRoundCave(def) => {
                if random.next_float() <= def.probability {
                    starts.push(CarverStart::EndRoundCave(RoundCave::new(def, &generation, random, source)));
                }
            }
            CarverDef::EndTunnel(def) => {
                if random.next_float() <= def.probability {
                    starts.push(CarverStart::EndTunnels(def));
                }
            }
        }
    }
    (!starts.is_empty()).then(|| starts.into())
}

fn biome_carvers<'t>(carvers: &BiomeCarvers, tags: &'t TagSet) -> impl Iterator<Item = u16> + 't {
    let (listed, tagged): (&'static [u16], &'t [u32]) = match carvers {
        BiomeCarvers::Listed(ids) => (ids, &[]),
        BiomeCarvers::Tagged(tag) => (&[], tags.get(CARVER_REGISTRY, tag).unwrap_or(&[])),
    };
    listed.iter().copied().chain(tagged.iter().map(|&id| id as u16))
}

fn set_large_feature_seed(random: &mut LegacyRandom, seed: i64, [x, z]: [i32; 2]) {
    random.set_wrapped_seed(seed);
    let x_scale = random.next_long();
    let z_scale = random.next_long();
    random.set_wrapped_seed(i64::from(x).wrapping_mul(x_scale) ^ i64::from(z).wrapping_mul(z_scale) ^ seed);
}
