mod reading;
mod weather;

use std::cell::{OnceCell, RefCell};
use std::sync::Arc;

use calcite_data::{
    AttributeEntry, AttributeTrack, DimensionType, EnvValue, SpawnSettings, TimelineData, attribute_default, attributes_provided_by_biomes, entity_types, every_biome_attribute,
    env_ids, environment_attributes, timelines,
};
use calcite_world::{Clocks, apply_modifier, sample_attribute_track, sanitize_attribute, state_change_lerp};

pub use reading::{AttributeBiomes, block_center};
use weather::WeatherEntries;

const BIOMES: &str = "minecraft:worldgen/biome";

enum Layer {
    Constant(&'static AttributeEntry),
    Biome,
    Timeline { timeline: usize, track: &'static AttributeTrack },
    Weather { rain: Option<AttributeEntry>, thunder: Option<AttributeEntry> },
}

struct Sampler {
    attribute: usize,
    base: EnvValue,
    layers: Vec<Layer>,
    positional: bool,
}

pub struct Weather {
    pub rain: f32,
    pub thunder: f32,
}

impl Weather {
    pub const CLEAR: Weather = Weather { rain: 0.0, thunder: 0.0 };
}

pub struct Environment {
    samplers: Vec<Option<Sampler>>,
    timelines: Vec<&'static TimelineData>,
    timeline_ticks: RefCell<Vec<Option<i64>>>,
    cache: RefCell<Vec<Option<EnvValue>>>,
    spawn_costs: OnceCell<Vec<bool>>,
    biome_spawns: OnceCell<Option<Vec<Arc<SpawnSettings>>>>,
}

struct OnlyBiome(u32);

impl AttributeBiomes for OnlyBiome {
    fn attribute_biome(&self, _: [i32; 3]) -> Option<u32> {
        Some(self.0)
    }
}

fn timeline(name: &str) -> Option<&'static TimelineData> {
    timelines().iter().find(|timeline| timeline.name == name)
}

fn push_timelines(layers: &mut [Vec<Layer>], timelines: &[&'static TimelineData], first: usize) {
    for (index, timeline) in timelines.iter().enumerate() {
        for track in &timeline.tracks {
            layers[track.attribute].push(Layer::Timeline { timeline: first + index, track });
        }
    }
}

fn layers_by_attribute(dimension: &'static DimensionType, timelines: &[&'static TimelineData], weather: bool, extra: &[&'static TimelineData]) -> Vec<Vec<Layer>> {
    let mut layers: Vec<Vec<Layer>> = environment_attributes().iter().map(|_| Vec::new()).collect();
    for entry in &dimension.attributes {
        layers[entry.attribute].push(Layer::Constant(entry));
    }
    for &attribute in attributes_provided_by_biomes() {
        layers[attribute].push(Layer::Biome);
    }
    push_timelines(&mut layers, timelines, 0);
    if weather {
        let entries = WeatherEntries::new();
        for attribute in entries.attributes() {
            let find = |list: &[AttributeEntry]| list.iter().find(|entry| entry.attribute == attribute).cloned();
            layers[attribute].push(Layer::Weather { rain: find(&entries.rain), thunder: find(&entries.thunder) });
        }
    }
    push_timelines(&mut layers, extra, timelines.len());
    layers
}

fn bake(attribute: usize, layers: Vec<Layer>) -> Option<Sampler> {
    if layers.is_empty() {
        return None;
    }
    let mut base = attribute_default(attribute).clone();
    let mut layers = layers.into_iter().peekable();
    while let Some(Layer::Constant(entry)) = layers.peek() {
        base = apply_modifier(entry.operation, &base, &entry.argument);
        layers.next();
    }
    let layers: Vec<Layer> = layers.collect();
    let positional = layers.iter().any(|layer| matches!(layer, Layer::Biome));
    Some(Sampler { attribute, base, layers, positional })
}

fn mark_spawn_costs(value: &EnvValue, costed: &mut [bool]) {
    match value {
        EnvValue::Spawns(settings) => {
            for cost in &settings.costs {
                if let Some(slot) = costed.get_mut(usize::from(cost.entity_type)) {
                    *slot = true;
                }
            }
        }
        _ => costed.fill(true),
    }
}

fn weathered(value: EnvValue, level: f32, entry: Option<&AttributeEntry>) -> EnvValue {
    match entry {
        Some(entry) if level > 0.0 => {
            let changed = apply_modifier(entry.operation, &value, &entry.argument);
            state_change_lerp(level, &value, &changed)
        }
        _ => value,
    }
}

impl Environment {
    pub fn new(dimension: &'static DimensionType, can_have_weather: bool) -> Environment {
        Environment::with_extra_timelines(dimension, can_have_weather, &[])
    }

    pub fn with_extra_timelines(dimension: &'static DimensionType, can_have_weather: bool, extra: &[String]) -> Environment {
        let own: Vec<&'static TimelineData> = dimension.timelines().iter().filter_map(|name| timeline(name)).collect();
        let extra: Vec<&'static TimelineData> = extra.iter().filter_map(|name| timeline(name)).collect();
        Environment::with_layers(dimension, own, can_have_weather, extra)
    }

    pub fn fixed(dimension: &'static DimensionType) -> Environment {
        Environment::with_layers(dimension, Vec::new(), false, Vec::new())
    }

    fn with_layers(dimension: &'static DimensionType, mut timelines: Vec<&'static TimelineData>, weather: bool, extra: Vec<&'static TimelineData>) -> Environment {
        let samplers = layers_by_attribute(dimension, &timelines, weather, &extra)
            .into_iter()
            .enumerate()
            .map(|(attribute, layers)| bake(attribute, layers))
            .collect();
        timelines.extend(extra);
        Environment {
            samplers,
            timeline_ticks: RefCell::new(vec![None; timelines.len()]),
            timelines,
            cache: RefCell::new(vec![None; environment_attributes().len()]),
            spawn_costs: OnceCell::new(),
            biome_spawns: OnceCell::new(),
        }
    }

    pub fn may_cost_spawn(&self, kind: usize) -> bool {
        let costs = self.spawn_costs.get_or_init(|| {
            let mut costed = vec![false; entity_types().len()];
            self.each_source(env_ids::NATURAL_MOB_SPAWNS, |value| mark_spawn_costs(value, &mut costed));
            costed
        });
        costs.get(kind).copied().unwrap_or(true)
    }

    pub fn biome_spawns(&self, biome: u32) -> Option<&Arc<SpawnSettings>> {
        self.biome_spawns.get_or_init(|| self.every_biome_spawns()).as_ref()?.get(biome as usize)
    }

    fn every_biome_spawns(&self) -> Option<Vec<Arc<SpawnSettings>>> {
        let biomes = 0..super::registry_entries(BIOMES)?.len() as u32;
        let Some(sampler) = &self.samplers[env_ids::NATURAL_MOB_SPAWNS] else {
            let everywhere = attribute_default(env_ids::NATURAL_MOB_SPAWNS).spawns();
            return Some(biomes.map(|_| Arc::clone(everywhere)).collect());
        };
        if !sampler.layers.iter().all(|layer| matches!(layer, Layer::Constant(_) | Layer::Biome)) {
            return None;
        }
        Some(biomes.map(|biome| Arc::clone(self.compute(sampler, &Weather::CLEAR, Some(([0.0; 3], &OnlyBiome(biome)))).spawns())).collect())
    }

    fn each_source(&self, attribute: usize, mut see: impl FnMut(&EnvValue)) {
        let Some(sampler) = &self.samplers[attribute] else {
            see(attribute_default(attribute));
            return;
        };
        see(&sampler.base);
        for layer in &sampler.layers {
            match layer {
                Layer::Constant(entry) => see(&entry.argument),
                Layer::Timeline { track, .. } => track.keyframes.iter().for_each(|(_, value)| see(value)),
                Layer::Weather { rain, thunder } => rain.iter().chain(thunder).for_each(|entry| see(&entry.argument)),
                Layer::Biome => every_biome_attribute().filter(|entry| entry.attribute == attribute).for_each(|entry| see(&entry.argument)),
            }
        }
    }

    pub fn invalidate(&self, clocks: &Clocks) {
        self.cache.borrow_mut().iter_mut().for_each(|value| *value = None);
        let mut ticks = self.timeline_ticks.borrow_mut();
        for (slot, timeline) in ticks.iter_mut().zip(&self.timelines) {
            *slot = clocks.id_of(timeline.clock).map(|clock| clocks.state(clock).total_ticks);
        }
    }

    fn timeline_value(&self, timeline: usize, track: &AttributeTrack) -> Option<EnvValue> {
        let ticks = self.timeline_ticks.borrow()[timeline]?;
        Some(sample_attribute_track(track, self.timelines[timeline].period_ticks, ticks))
    }

    fn compute(&self, sampler: &Sampler, weather: &Weather, position: Option<([f64; 3], &dyn AttributeBiomes)>) -> EnvValue {
        let mut result = sampler.base.clone();
        for layer in &sampler.layers {
            result = match layer {
                Layer::Constant(entry) => apply_modifier(entry.operation, &result, &entry.argument),
                Layer::Timeline { timeline, track } => match self.timeline_value(*timeline, track) {
                    Some(argument) => apply_modifier(track.operation, &result, &argument),
                    None => result,
                },
                Layer::Weather { rain, thunder } => {
                    let rained = weathered(result, weather.rain - weather.thunder, rain.as_ref());
                    weathered(rained, weather.thunder, thunder.as_ref())
                }
                Layer::Biome => match position {
                    Some((pos, biomes)) => reading::biome_layer(sampler.attribute, result, pos, biomes),
                    None => result,
                },
            };
        }
        sanitize_attribute(&environment_attributes()[sampler.attribute], result)
    }

    pub fn dimension_value(&self, attribute: usize, weather: &Weather) -> EnvValue {
        let Some(sampler) = &self.samplers[attribute] else {
            return attribute_default(attribute).clone();
        };
        if let Some(cached) = &self.cache.borrow()[attribute] {
            return cached.clone();
        }
        let value = self.compute(sampler, weather, None);
        self.cache.borrow_mut()[attribute] = Some(value.clone());
        value
    }

    pub fn value(&self, attribute: usize, pos: [f64; 3], weather: &Weather, biomes: &dyn AttributeBiomes) -> EnvValue {
        match &self.samplers[attribute] {
            None => attribute_default(attribute).clone(),
            Some(sampler) if !sampler.positional => self.dimension_value(attribute, weather),
            Some(sampler) => self.compute(sampler, weather, Some((pos, biomes))),
        }
    }
}
