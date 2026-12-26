use calcite_data::BlockState;
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource};
use crate::feature::defs::RuleTestDef;

pub enum PosTest {
    Always,
    Linear { min_chance: f32, max_chance: f32, min_dist: i32, max_dist: i32 },
    AxisAligned { min_chance: f32, max_chance: f32, min_dist: i32, max_dist: i32, axis: usize },
    /// The Aether's `BorderBoxPosTest`: the template's own outer blocks, wherever and however it's placed.
    BorderBox { min: [i32; 3], max: [i32; 3] },
}

pub enum Modifier {
    Passthrough,
    Clear,
    AppendStatic(Compound),
    AppendLoot(&'static str),
}

pub struct Rule {
    pub input: RuleTestDef,
    pub location: RuleTestDef,
    pub position: PosTest,
    pub output: BlockState,
    pub modifier: Modifier,
}

impl Modifier {
    pub fn apply(&self, existing: Option<Compound>, random: &mut LegacyRandom) -> Option<Compound> {
        match self {
            Modifier::Passthrough => existing,
            Modifier::Clear => Some(Compound::new()),
            Modifier::AppendStatic(tag) => Some(match existing {
                Some(mut existing) => {
                    existing.merge(tag);
                    existing
                }
                None => tag.clone(),
            }),
            Modifier::AppendLoot(table) => Some(append_loot(table, existing, random)),
        }
    }
}

fn clamped_lerp(factor: f32, min: f32, max: f32) -> f32 {
    if factor < 0.0 {
        min
    } else if factor > 1.0 {
        max
    } else {
        min + factor * (max - min)
    }
}

impl PosTest {
    pub fn test(&self, relative: [i32; 3], world: [i32; 3], reference: [i32; 3], random: &mut LegacyRandom) -> bool {
        match *self {
            PosTest::Always => true,
            PosTest::BorderBox { min, max } => (0..3).any(|axis| relative[axis] == min[axis] || relative[axis] == max[axis]),
            PosTest::Linear { min_chance, max_chance, min_dist, max_dist } => {
                let dist: i32 = (0..3).map(|axis| (world[axis] - reference[axis]).abs()).sum();
                let chance = random.next_float();
                let factor = (dist as f32 - min_dist as f32) / (max_dist as f32 - min_dist as f32);
                chance <= clamped_lerp(factor, min_chance, max_chance)
            }
            PosTest::AxisAligned { min_chance, max_chance, min_dist, max_dist, axis } => {
                let dist = (world[axis] - reference[axis]).abs();
                let chance = random.next_float();
                let factor = (dist as f32 - min_dist as f32) / (max_dist as f32 - min_dist as f32);
                chance <= clamped_lerp(factor, min_chance, max_chance)
            }
        }
    }
}

pub fn append_loot(table: &'static str, existing: Option<Compound>, random: &mut LegacyRandom) -> Compound {
    let mut tag = existing.unwrap_or_default();
    tag.insert("LootTable".to_owned(), Tag::String(table.to_owned()));
    tag.insert("LootTableSeed".to_owned(), Tag::Long(random.next_long()));
    tag
}
