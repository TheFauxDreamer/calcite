//! `WoverBiomePicker`: which biome a cell of a map gets, by chance.

use calcite_random::{LegacyRandom, RandomSource};

use super::EndBiomeData;
use crate::biome::{Biome, biome_name};

/// `WoverBiomePicker.PickableBiome`. The others it speaks of are places in its picker's list.
#[derive(Clone, Debug)]
pub struct Pick {
    pub biome: Biome,
    pub has_caves: bool,
    pub edge: Option<usize>,
    pub parent: Option<usize>,
    pub edge_size: i32,
    made_up: bool,
    gen_chance: f32,
    /// What the biome's cells turn into, the biome itself included, with their weights.
    parts: Vec<(usize, f64)>,
}

#[derive(Clone, Debug)]
pub struct Picker {
    picks: Vec<Pick>,
    /// The pick each biome stands for now, in the order the biomes first came.
    registered: Vec<(Biome, usize)>,
    biomes: Vec<usize>,
    fallback: usize,
    /// The biomes to choose from, with their weights added up, from the first to each.
    choices: Vec<(usize, f32)>,
    total: f32,
}

impl Picker {
    pub fn new(fallback: Biome) -> Picker {
        let mut picker = Picker { picks: Vec::new(), registered: Vec::new(), biomes: Vec::new(), fallback: 0, choices: Vec::new(), total: 0.0 };
        picker.fallback = picker.create(&EndBiomeData::made_up(fallback), &[]);
        picker
    }

    pub fn pick(&self, index: usize) -> &Pick {
        &self.picks[index]
    }

    pub fn is_empty(&self) -> bool {
        self.biomes.is_empty()
    }

    fn create(&mut self, entry: &EndBiomeData, data: &[EndBiomeData]) -> usize {
        let place = self.registered.iter().position(|(biome, _)| *biome == entry.biome);
        if let Some(place) = place
            && let index = self.registered[place].1
            && (entry.made_up || !self.picks[index].made_up)
        {
            return index;
        }
        let index = self.picks.len();
        match place {
            Some(place) => self.registered[place].1 = index,
            None => self.registered.push((entry.biome, index)),
        }
        let own = if entry.made_up { 1.0 } else { f64::from(entry.gen_chance) };
        self.picks.push(Pick {
            biome: entry.biome,
            has_caves: entry.has_caves,
            edge: None,
            parent: None,
            edge_size: entry.edge_size,
            made_up: entry.made_up,
            gen_chance: entry.gen_chance,
            parts: if own > 0.0 { vec![(index, own)] } else { Vec::new() },
        });
        let known = |biome: Option<Biome>| biome.and_then(|biome| data.iter().find(|entry| entry.biome == biome));
        if let Some(edge) = known(entry.edge).filter(|edge| edge.gen_chance > 0.0) {
            self.picks[index].edge = Some(self.create(edge, data));
        }
        if let Some(parent) = known(entry.parent) {
            self.picks[index].parent = Some(self.create(parent, data));
        }
        index
    }

    pub fn add(&mut self, entry: &EndBiomeData, data: &[EndBiomeData]) {
        if entry.gen_chance <= 0.0 {
            return;
        }
        let index = self.create(entry, data);
        if !self.biomes.iter().any(|&known| self.picks[known].biome == entry.biome) {
            self.biomes.push(index);
        }
    }

    pub fn rebuild(&mut self, data: &[EndBiomeData]) {
        let mut chosen = self.biomes.clone();
        chosen.sort_by_key(|&index| biome_name(self.picks[index].biome));
        let mut weights: Vec<(usize, f64)> = chosen.into_iter().map(|index| (index, f64::from(self.picks[index].gen_chance))).collect();
        if weights.is_empty() {
            weights.push((self.fallback, 1.0));
        }
        for (biome, index) in self.registered.clone() {
            let mut parts: Vec<&EndBiomeData> = data.iter().filter(|entry| entry.parent == Some(biome) && entry.gen_chance > 0.0).collect();
            parts.sort_by_key(|entry| biome_name(entry.biome));
            for part in parts {
                let created = self.create(part, data);
                self.picks[index].parts.push((created, f64::from(part.gen_chance)));
            }
        }
        let mut sum = 0.0;
        let mut total = 0.0;
        self.choices = weights
            .into_iter()
            .map(|(index, weight)| {
                sum += weight as f32;
                total += weight;
                (index, sum)
            })
            .collect();
        self.total = total as f32;
    }

    /// `getBiome(random)`, whose search tree finds the first biome the value stays below.
    pub fn choose(&self, random: &mut LegacyRandom) -> usize {
        let value = random.next_float() * self.total;
        let last = self.choices.len() - 1;
        self.choices[..last].iter().find(|(_, end)| value < *end).unwrap_or(&self.choices[last]).0
    }

    /// `getSubBiome(random)`.
    pub fn part_of(&self, index: usize, random: &mut LegacyRandom) -> usize {
        let parts = &self.picks[index].parts;
        let total: f64 = parts.iter().fold(0.0, |total, (_, weight)| total + weight);
        let value = random.next_double() * total;
        let mut sum = 0.0;
        for (part, weight) in parts {
            sum += weight;
            if value < sum {
                return *part;
            }
        }
        parts.last().expect("a biome that is picked is a part of itself").0
    }

    /// The edge that a map draws around the biome, and how wide: its own, or its parent's.
    pub fn edge_of(&self, index: usize) -> Option<(usize, i32)> {
        let pick = &self.picks[index];
        match (pick.edge, pick.parent) {
            (Some(edge), _) => Some((edge, pick.edge_size)),
            (None, Some(parent)) => self.picks[parent].edge.map(|edge| (edge, self.picks[parent].edge_size)),
            (None, None) => None,
        }
    }

    pub fn is_same(&self, left: usize, right: usize) -> bool {
        self.picks[left].biome == self.picks[right].biome
    }
}
