use std::sync::{Arc, PoisonError, RwLock};

use calcite_data::BlockState;

use crate::biome::Biome;
use crate::definition::{ConditionDef, ConditionId, RuleDef, RuleId, material_conditions, material_rules};
use crate::key_hasher::FastMap;
use crate::material::MaterialSystem;

#[derive(Clone, Copy)]
pub(super) enum Op {
    Block(BlockState),
    Bandlands,
    OreVein(u16),
    Test { condition: ConditionId, wanted: bool, otherwise: u32 },
    Jump(u32),
    /// World Weaver's switch: as many jumps follow as it has rules, and the chosen one is taken.
    Switch { rule: RuleId, len: u32 },
}

pub(super) type Program = Arc<[Op]>;

struct KnownProgram {
    empty_veins: Box<[bool]>,
    program: Program,
}

#[derive(Default)]
struct Known {
    tags: u64,
    programs: FastMap<Biome, Vec<KnownProgram>>,
}

#[derive(Default)]
pub(super) struct Programs(RwLock<Known>);

impl Programs {
    pub(super) fn of(&self, system: &MaterialSystem, biome: Biome, empty_veins: &[bool]) -> Program {
        let tags = calcite_data::tag_generation();
        {
            let known = self.0.read().unwrap_or_else(PoisonError::into_inner);
            if known.tags == tags
                && let Some(programs) = known.programs.get(&biome)
                && let Some(known) = programs.iter().find(|known| *known.empty_veins == *empty_veins)
            {
                return Arc::clone(&known.program);
            }
        }
        let mut writer = Writer { system, biome, empty_veins, ops: Vec::new() };
        writer.rule(system.root);
        let program: Program = writer.ops.into();
        let mut known = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if known.tags != tags {
            *known = Known { tags, programs: FastMap::default() };
        }
        known.programs.entry(biome).or_default().push(KnownProgram { empty_veins: empty_veins.into(), program: Arc::clone(&program) });
        program
    }
}

struct Writer<'w> {
    system: &'w MaterialSystem,
    biome: Biome,
    empty_veins: &'w [bool],
    ops: Vec<Op>,
}

impl Writer<'_> {
    fn rule(&mut self, rule: RuleId) -> bool {
        match &material_rules()[usize::from(rule)] {
            RuleDef::Block(state) => {
                self.ops.push(Op::Block(*state));
                true
            }
            RuleDef::Bandlands => {
                self.ops.push(Op::Bandlands);
                true
            }
            RuleDef::OreVein(def) => {
                if !self.empty_veins[self.system.ore_vein(*def)] {
                    self.ops.push(Op::OreVein(*def));
                }
                false
            }
            RuleDef::Sequence(children) => children.iter().any(|&child| self.rule(child)),
            RuleDef::Condition { if_true, then_run } => self.condition(*if_true, true, *then_run),
            RuleDef::Switch { rules, .. } => {
                self.switch(rule, rules);
                false
            }
        }
    }

    fn switch(&mut self, rule: RuleId, children: &[RuleId]) {
        let switch = self.ops.len();
        self.ops.push(Op::Switch { rule, len: children.len() as u32 });
        let table = self.ops.len();
        self.ops.extend(children.iter().map(|_| Op::Jump(0)));
        let mut ends = Vec::with_capacity(children.len());
        let mut gives_any = false;
        for (at, &child) in children.iter().enumerate() {
            let start = self.ops.len();
            self.ops[table + at] = Op::Jump(start as u32);
            self.rule(child);
            gives_any |= self.ops.len() > start;
            ends.push(self.ops.len());
            self.ops.push(Op::Jump(0));
        }
        if !gives_any {
            self.ops.truncate(switch);
            return;
        }
        let end = self.ops.len() as u32;
        for at in ends {
            self.ops[at] = Op::Jump(end);
        }
    }

    fn condition(&mut self, condition: ConditionId, wanted: bool, then_run: RuleId) -> bool {
        match &material_conditions()[usize::from(condition)] {
            ConditionDef::Not(inner) => self.condition(*inner, !wanted, then_run),
            ConditionDef::Biome(biomes) => biomes.members().contains(&self.biome) == wanted && self.rule(then_run),
            _ => {
                let test = self.ops.len();
                self.ops.push(Op::Test { condition, wanted, otherwise: 0 });
                self.rule(then_run);
                if self.ops.len() == test + 1 {
                    self.ops.pop();
                } else {
                    self.ops[test] = Op::Test { condition, wanted, otherwise: self.ops.len() as u32 };
                }
                false
            }
        }
    }
}
