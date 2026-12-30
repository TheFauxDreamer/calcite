mod bands;
mod column_memo;
mod context;
mod program;
mod rules;
pub mod wover;

pub(crate) use context::Context;

use calcite_data::{Block, BlockState};
use calcite_random::PositionalRandomFactory;

use crate::compile::{Compiler, Function};
use crate::definition::{
    ConditionDef, ConditionId, material_conditions, material_rules, ore_veins, RuleDef, RuleId, SettingsDef, noise_index,
};
use crate::noise::NoiseStack;
use crate::seeding::{Positional, Seeding};
use wover::{ROUGHNESS, Selector};
use program::Programs;

const CLAY_BANDS_RANDOM: &str = "minecraft:clay_bands";
const ORE_RANDOM: &str = "minecraft:ore";

struct OreVein {
    def: u16,
    ore: BlockState,
    raw_ore: BlockState,
    filler: BlockState,
    raw_ore_chance: f32,
    density: Function,
    richness: Function,
    filler_gap: Function,
}

pub(crate) struct ExtensionNoises {
    pub(crate) badlands_pillar: NoiseStack,
    pub(crate) badlands_pillar_roof: NoiseStack,
    pub(crate) badlands_surface: NoiseStack,
    pub(crate) iceberg_pillar: NoiseStack,
    pub(crate) iceberg_pillar_roof: NoiseStack,
    pub(crate) iceberg_surface: NoiseStack,
}

pub struct MaterialSystem {
    pub(crate) sea_level: i32,
    pub(crate) root: RuleId,
    preliminary_surface: Function,
    pub(crate) noise_random: Positional,
    clay_bands: [BlockState; bands::BAND_COUNT],
    clay_bands_offset: NoiseStack,
    surface: NoiseStack,
    surface_secondary: NoiseStack,
    pub(crate) extensions: ExtensionNoises,
    condition_noises: Vec<Option<NoiseStack>>,
    gradient_randoms: Vec<Option<Positional>>,
    /// Where World Weaver's rough noises take their roughness from, anew in each chunk.
    roughness_random: Option<Positional>,
    ore_random: Positional,
    ore_veins: Vec<OreVein>,
    programs: Programs,
}

pub fn state(name: &str) -> BlockState {
    Block::from_name(name)
        .unwrap_or_else(|| panic!("{name} is not a block"))
        .default_state()
}

fn named_noise(seeding: &Seeding, name: &str) -> NoiseStack {
    seeding.named_noise(noise_index(name).unwrap_or_else(|| panic!("the noise {name} is missing")))
}

impl MaterialSystem {
    pub(crate) fn new(
        seeding: &Seeding,
        compiler: &mut Compiler,
        settings: &SettingsDef,
        preliminary_surface: Function,
    ) -> MaterialSystem {
        let noise_random = seeding.positional();
        let mut system = MaterialSystem {
            sea_level: settings.sea_level,
            root: settings.material_rule,
            preliminary_surface,
            noise_random,
            clay_bands: bands::generate(&mut noise_random.from_hash_of(CLAY_BANDS_RANDOM)),
            clay_bands_offset: named_noise(seeding, "minecraft:clay_bands_offset"),
            surface: named_noise(seeding, "minecraft:surface"),
            surface_secondary: named_noise(seeding, "minecraft:surface_secondary"),
            extensions: ExtensionNoises {
                badlands_pillar: named_noise(seeding, "minecraft:badlands_pillar"),
                badlands_pillar_roof: named_noise(seeding, "minecraft:badlands_pillar_roof"),
                badlands_surface: named_noise(seeding, "minecraft:badlands_surface"),
                iceberg_pillar: named_noise(seeding, "minecraft:iceberg_pillar"),
                iceberg_pillar_roof: named_noise(seeding, "minecraft:iceberg_pillar_roof"),
                iceberg_surface: named_noise(seeding, "minecraft:iceberg_surface"),
            },
            condition_noises: Vec::new(),
            gradient_randoms: (0..material_conditions().len()).map(|_| None).collect(),
            roughness_random: None,
            ore_random: seeding.random_factory(ORE_RANDOM),
            ore_veins: Vec::new(),
            programs: Programs::default(),
        };
        system.prepare_rule(seeding, compiler, settings.material_rule);
        system
    }

    fn prepare_rule(&mut self, seeding: &Seeding, compiler: &mut Compiler, rule: RuleId) {
        match &material_rules()[usize::from(rule)] {
            RuleDef::Block(_) | RuleDef::Bandlands => {}
            RuleDef::Sequence(children) => {
                for &child in *children {
                    self.prepare_rule(seeding, compiler, child);
                }
            }
            RuleDef::Condition { if_true, then_run } => {
                self.prepare_condition(seeding, *if_true);
                self.prepare_rule(seeding, compiler, *then_run);
            }
            RuleDef::Switch { selector, rules } => {
                if let Selector::VerticalBand { noise, .. } = selector {
                    self.prepare_noise(seeding, *noise);
                }
                for &child in *rules {
                    self.prepare_rule(seeding, compiler, child);
                }
            }
            RuleDef::OreVein(def) => {
                if self.ore_veins.iter().any(|vein| vein.def == *def) {
                    return;
                }
                let vein = &ore_veins()[usize::from(*def)];
                self.ore_veins.push(OreVein {
                    def: *def,
                    ore: vein.ore,
                    raw_ore: vein.raw_ore,
                    filler: vein.filler,
                    raw_ore_chance: vein.raw_ore_chance,
                    density: compiler.compile(vein.density),
                    richness: compiler.compile(vein.richness),
                    filler_gap: compiler.compile(vein.filler_gap),
                });
            }
        }
    }

    fn prepare_condition(&mut self, seeding: &Seeding, condition: ConditionId) {
        match &material_conditions()[usize::from(condition)] {
            ConditionDef::NoiseThreshold { noise, .. } => self.prepare_noise(seeding, *noise),
            ConditionDef::RoughNoise { noise, .. } => {
                self.prepare_noise(seeding, *noise);
                self.roughness_random = Some(seeding.random_factory(ROUGHNESS));
            }
            ConditionDef::VerticalGradient { random, .. } => {
                self.gradient_randoms[usize::from(condition)] = Some(seeding.random_factory(random));
            }
            ConditionDef::Not(inner) => self.prepare_condition(seeding, *inner),
            _ => {}
        }
    }

    fn prepare_noise(&mut self, seeding: &Seeding, noise: u16) {
        let index = usize::from(noise);
        if self.condition_noises.len() <= index {
            self.condition_noises.resize_with(index + 1, || None);
        }
        if self.condition_noises[index].is_none() {
            self.condition_noises[index] = Some(seeding.named_noise(noise));
        }
    }

    fn condition_noise(&self, noise: u16) -> &NoiseStack {
        self.condition_noises[usize::from(noise)].as_ref().expect("every reachable noise is prepared")
    }

    pub(crate) fn vein_densities(&self) -> impl Iterator<Item = Function> {
        self.ore_veins.iter().map(|vein| vein.density)
    }

    fn ore_vein(&self, def: u16) -> usize {
        self.ore_veins
            .iter()
            .position(|vein| vein.def == def)
            .expect("every reachable ore vein is prepared")
    }

    fn surface_depth(&self, [x, z]: [i32; 2], surface: f32) -> i32 {
        let noise = f64::from(surface);
        let jitter = calcite_random::RandomSource::next_double(&mut self.noise_random.at(x, 0, z));
        (noise * 2.75 + 3.0 + jitter * 0.25) as i32
    }

    fn band(&self, x: i32, y: i32, z: i32) -> BlockState {
        bands::band(&self.clay_bands, &self.clay_bands_offset, x, y, z)
    }
}
