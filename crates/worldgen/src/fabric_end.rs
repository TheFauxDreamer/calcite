//! Fabric API's biomes in vanilla's own End (`TheEndBiomeData`), with those that World Weaver gives it
//! (`BiomeSourceManagerImpl.didLoadBiomeData`): a world whose End is vanilla's has the mod's biomes among vanilla's.

use calcite_random::LegacyRandom;

use crate::biome::{Biome, EndBiomes, biome_name};
use crate::noise::GradientNoise;
use crate::wover_end::EndBiomeData;

const NOISE_SCALE: f64 = 64.0;
const LAND: [&str; 2] = ["wunder:is_end/land", "minecraft:is_end"];
const CENTER: &str = "wunder:is_end/center";
const HIGHLANDS: &str = "wunder:is_end/highland";
const MIDLANDS: &str = "wunder:is_end/midland";
const BARRENS: &str = "wunder:is_end/barrens";
const SMALL_ISLANDS: &str = "wunder:is_end/small_island";

/// The tag of the region World Weaver gives a biome to when it adds it to vanilla's End, by the place meant for it.
pub fn region(placement: &str, has_parent: bool) -> Option<&'static str> {
    match placement {
        place if LAND.contains(&place) => Some(HIGHLANDS),
        HIGHLANDS => Some(HIGHLANDS),
        CENTER => Some(CENTER),
        SMALL_ISLANDS => Some(SMALL_ISLANDS),
        MIDLANDS => Some(if has_parent { MIDLANDS } else { HIGHLANDS }),
        BARRENS => Some(if has_parent { BARRENS } else { HIGHLANDS }),
        _ => None,
    }
}

/// `WeightedPicker`.
struct Picker {
    replaced: Biome,
    entries: Vec<(Biome, f64)>,
    total: f64,
}

impl Picker {
    fn add(&mut self, biome: Biome, weight: f64) {
        self.total += weight;
        self.entries.push((biome, self.total));
    }

    fn pick(&self, value: f32) -> Biome {
        let target = f64::from(value.abs().clamp(0.0, 1.0)) * self.total;
        let index = self.entries.partition_point(|&(_, bound)| bound <= target);
        self.entries[index.min(self.entries.len() - 1)].0
    }
}

#[derive(Default)]
struct Pickers(Vec<Picker>);

impl Pickers {
    fn add(&mut self, replaced: Biome, biome: Biome, weight: f64) {
        let index = self.0.iter().position(|picker| picker.replaced == replaced).unwrap_or_else(|| {
            self.0.push(Picker { replaced, entries: Vec::new(), total: 0.0 });
            self.0.len() - 1
        });
        self.0[index].add(biome, weight);
    }
}

pub struct FabricEnd {
    noise: GradientNoise,
    highlands: Biome,
    /// By the biome vanilla has.
    regions: Pickers,
    /// By the highlands' biome next to them.
    midlands: Pickers,
    barrens: Pickers,
    added: Vec<Biome>,
}

impl FabricEnd {
    /// `data` is every entry of `wover:worldgen/biome_data`, in the registry's order.
    pub fn new(seed: i64, data: &[EndBiomeData]) -> FabricEnd {
        let end = EndBiomes::vanilla();
        let mut fabric = FabricEnd {
            noise: GradientNoise::new(&mut LegacyRandom::new(seed)),
            highlands: end.highlands,
            regions: Pickers::default(),
            midlands: Pickers::default(),
            barrens: Pickers::default(),
            added: Vec::new(),
        };
        for own in [end.center, end.highlands, end.islands] {
            fabric.regions.add(own, own, 1.0);
        }
        fabric.midlands.add(end.highlands, end.midlands, 1.0);
        fabric.barrens.add(end.highlands, end.barrens, 1.0);
        for entry in data.iter().filter(|entry| !biome_name(entry.biome).starts_with("minecraft:") && entry.gen_chance > 0.0) {
            fabric.add(entry, &end);
        }
        fabric
    }

    fn add(&mut self, entry: &EndBiomeData, end: &EndBiomes) {
        let Some(placement) = entry.intended_placement.as_deref() else {
            return;
        };
        let added = entry.biome;
        // `genChance`: a biome that is not the library's has a chance by its place.
        let chance = |other: f32| f64::from(if entry.terrain_height.is_some() { entry.gen_chance } else { other });
        let Some(region) = region(placement, entry.parent.is_some()) else {
            return;
        };
        match region {
            CENTER => self.regions.add(end.center, added, chance(1.0)),
            SMALL_ISLANDS => self.regions.add(end.islands, added, chance(1.0)),
            MIDLANDS => self.midlands.add(entry.parent.expect("a midland has a parent"), added, chance(1.0)),
            BARRENS => self.barrens.add(entry.parent.expect("a barren has a parent"), added, chance(1.0)),
            _ => {
                let share = match placement {
                    MIDLANDS => 0.5,
                    BARRENS => 0.33,
                    _ => 1.0,
                };
                self.regions.add(end.highlands, added, chance(share));
                if LAND.contains(&placement) {
                    self.midlands.add(added, added, chance(0.5));
                }
            }
        }
        self.added.push(added);
    }

    pub(crate) fn added(&self) -> &[Biome] {
        &self.added
    }

    /// `TheEndBiomeData.Overrides.pick`: what stands in a place where vanilla has `vanilla`.
    pub(crate) fn pick(&self, end: &EndBiomes, vanilla: Biome, [x, z]: [i32; 2]) -> Biome {
        let value = self.noise.perlin(f64::from(x) / NOISE_SCALE, 0.0, f64::from(z) / NOISE_SCALE);
        if vanilla != end.midlands && vanilla != end.barrens {
            return self.replaced(&self.regions, vanilla, vanilla, value);
        }
        let highlands = self.replaced(&self.regions, end.highlands, end.highlands, value);
        self.replaced(if vanilla == end.midlands { &self.midlands } else { &self.barrens }, highlands, vanilla, value)
    }

    fn replaced(&self, pickers: &Pickers, key: Biome, default: Biome, value: f32) -> Biome {
        match pickers.0.iter().find(|picker| picker.replaced == key) {
            Some(picker) if picker.entries.len() > 1 || key != self.highlands => picker.pick(value),
            _ => default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picker_gives_each_biome_its_share() {
        let mut picker = Picker { replaced: 0, entries: Vec::new(), total: 0.0 };
        picker.add(1, 1.0);
        picker.add(2, 3.0);
        assert_eq!([0.0, 0.2, 0.25, -0.5, 1.0].map(|value| picker.pick(value)), [1, 1, 2, 2, 2]);
    }

    #[test]
    fn vanillas_biomes_stay_without_others() {
        let end = EndBiomes::vanilla();
        let fabric = FabricEnd::new(5, &[]);
        for vanilla in end.all() {
            assert_eq!(fabric.pick(&end, vanilla, [900, -300]), vanilla);
        }
    }
}
