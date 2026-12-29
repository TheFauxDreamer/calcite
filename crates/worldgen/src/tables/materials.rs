use std::collections::HashMap;

use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::block_states::state;
use calcite_registries::codecs::materials::{MATERIAL_CONDITION_DIRECT, MATERIAL_RULE_DIRECT};
use calcite_registries::codecs::betterend::NUMERIC_PROVIDER;
use calcite_registries::value::Value;

use crate::biome::Biome;
use crate::definition::{Anchor, ConditionDef, ConditionId, OreVeinDef, RuleDef, RuleId};
use crate::material::wover::{Selector, Threshold};
use crate::noise::OpenSimplexNoise;
use crate::tables::density::Density;
use crate::tables::leak;
use crate::tables::values::float_def;
use crate::tags::IdSet;

const BIOMES: &str = "minecraft:worldgen/biome";

pub struct Materials<'r> {
    rule_ids: HashMap<&'r str, RuleId>,
    condition_ids: HashMap<&'r str, ConditionId>,
    pub rules: Vec<Option<RuleDef>>,
    pub conditions: Vec<Option<ConditionDef>>,
    pub ore_veins: Vec<OreVeinDef>,
}

impl<'r> Materials<'r> {
    pub fn new(rules: &'r LoadedRegistry, conditions: &'r LoadedRegistry, density: &mut Density) -> Materials<'r> {
        let ids = |registry: &'r LoadedRegistry| registry.entries.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index as u16)).collect();
        let mut materials = Materials {
            rule_ids: ids(rules),
            condition_ids: ids(conditions),
            rules: rules.entries.iter().map(|_| None).collect(),
            conditions: conditions.entries.iter().map(|_| None).collect(),
            ore_veins: Vec::new(),
        };
        for (index, entry) in conditions.entries.iter().enumerate() {
            materials.conditions[index] = Some(materials.condition_body(&entry.value, density));
        }
        for (index, entry) in rules.entries.iter().enumerate() {
            materials.rules[index] = Some(materials.rule_body(&entry.value, density));
        }
        materials
    }

    pub fn rule(&mut self, value: &Value, density: &mut Density) -> RuleId {
        match value {
            Value::Reference(id) => *self.rule_ids.get(id.as_str()).unwrap_or_else(|| panic!("the material rule {id} is bound")),
            Value::Inline(direct) => {
                let rule = self.rule_body(direct, density);
                self.rules.push(Some(rule));
                (self.rules.len() - 1) as RuleId
            }
            other => panic!("a material rule is a reference or inline, not {other:?}"),
        }
    }

    /// Puts what covers the ground of each biome before the rest of a rule (`SurfaceRuleUtil`).
    pub fn with_biome_rules(&mut self, rule: RuleId, biome_rules: &[RuleId]) -> RuleId {
        if biome_rules.is_empty() {
            return rule;
        }
        self.push(RuleDef::Sequence(leak::slice([biome_rules, &[rule]].concat())))
    }

    /// The rules of `wover:worldgen/surface_rules`, one for each biome that has any.
    pub fn biome_rules(&mut self, registry: Option<&LoadedRegistry>, density: &mut Density) -> Vec<RuleId> {
        let mut found: Vec<(&str, Vec<(i32, RuleId)>)> = Vec::new();
        for entry in registry.into_iter().flat_map(|registry| &registry.entries) {
            let (name, priority) = (entry.value.at(1).text(), entry.value.at(2).int());
            let rule = self.rule(entry.value.at(0), density);
            match found.iter_mut().find(|(known, _)| *known == name) {
                Some((_, rules)) => rules.push((priority, rule)),
                None => found.push((name, vec![(priority, rule)])),
            }
        }
        found.retain(|(name, _)| crate::biome::biome_names().contains(name));
        found
            .into_iter()
            .map(|(name, mut rules)| {
                rules.sort_by_key(|&(priority, _)| std::cmp::Reverse(priority));
                let then_run = self.push(RuleDef::Sequence(leak::slice(rules.into_iter().map(|(_, rule)| rule).collect())));
                self.conditions.push(Some(ConditionDef::Biome(IdSet::Listed(leak::slice(vec![crate::biome::biome(name)])))));
                let if_true = (self.conditions.len() - 1) as ConditionId;
                self.push(RuleDef::Condition { if_true, then_run })
            })
            .collect()
    }

    fn push(&mut self, rule: RuleDef) -> RuleId {
        self.rules.push(Some(rule));
        (self.rules.len() - 1) as RuleId
    }

    fn condition(&mut self, value: &Value, density: &mut Density) -> ConditionId {
        match value {
            Value::Reference(id) => *self.condition_ids.get(id.as_str()).unwrap_or_else(|| panic!("the material condition {id} is bound")),
            Value::Inline(direct) => {
                let condition = self.condition_body(direct, density);
                self.conditions.push(Some(condition));
                (self.conditions.len() - 1) as ConditionId
            }
            other => panic!("a material condition is a reference or inline, not {other:?}"),
        }
    }

    fn rule_body(&mut self, value: &Value, density: &mut Density) -> RuleDef {
        let (index, body) = value.case();
        match MATERIAL_RULE_DIRECT.case_name(index) {
            "minecraft:block" => RuleDef::Block(state(body.at(0))),
            "minecraft:bandlands" => RuleDef::Bandlands,
            "minecraft:sequence" => RuleDef::Sequence(leak::slice(body.at(0).items().iter().map(|rule| self.rule(rule, density)).collect())),
            "minecraft:condition" => RuleDef::Condition { if_true: self.condition(body.at(0), density), then_run: self.rule(body.at(1), density) },
            "wover:switch_rule" => {
                let rules = body.at(1).items().iter().map(|rule| self.rule(rule, density)).collect();
                RuleDef::Switch { selector: selector(body.at(0), density), rules: leak::slice(rules) }
            }
            _ => {
                self.ore_veins.push(OreVeinDef {
                    ore: state(body.at(0)),
                    raw_ore: state(body.at(1)),
                    filler: state(body.at(2)),
                    raw_ore_chance: body.at(3).float(),
                    density: density.function(body.at(4)),
                    richness: density.function(body.at(5)),
                    filler_gap: density.function(body.at(6)),
                });
                RuleDef::OreVein((self.ore_veins.len() - 1) as u16)
            }
        }
    }

    fn condition_body(&mut self, value: &Value, density: &mut Density) -> ConditionDef {
        let (index, body) = value.case();
        match MATERIAL_CONDITION_DIRECT.case_name(index) {
            "minecraft:biome" => ConditionDef::Biome(biome_set(body.at(0))),
            "minecraft:noise_threshold" => ConditionDef::NoiseThreshold {
                noise: density.noise(&Value::Reference(body.at(0).text().to_owned())),
                min: body.at(1).double(),
                max: body.at(2).double(),
                is_3d: body.at(3).boolean(),
            },
            "minecraft:vertical_gradient" => ConditionDef::VerticalGradient {
                random: leak::text(body.at(0).text()),
                true_at_and_below: anchor(body.at(1)),
                false_at_and_above: anchor(body.at(2)),
            },
            "minecraft:y_above" => ConditionDef::YAbove {
                anchor: anchor(body.at(0)),
                surface_depth_multiplier: body.at(1).int(),
                add_stone_depth: body.at(2).boolean(),
            },
            "minecraft:water" => ConditionDef::Water {
                offset: body.at(0).int(),
                surface_depth_multiplier: body.at(1).int(),
                add_stone_depth: body.at(2).boolean(),
            },
            "minecraft:temperature" => ConditionDef::Temperature,
            "minecraft:not" => ConditionDef::Not(self.condition(body.at(0), density)),
            "minecraft:hole" => ConditionDef::Hole,
            "minecraft:steep" => ConditionDef::Steep,
            "minecraft:above_preliminary_surface" => ConditionDef::AbovePreliminarySurface,
            "wover:threshold_condition" => threshold(body, false),
            "wover:volume_threshold_condition" => threshold(body, true),
            "wover:rough_noise_condition" => ConditionDef::RoughNoise {
                noise: density.noise(&Value::Reference(body.at(0).text().to_owned())),
                min: body.at(1).double(),
                max: body.at(2).double(),
                roughness: float_def(body.at(3)),
            },
            _ => ConditionDef::StoneDepth {
                offset: body.at(0).int(),
                add_surface_depth: body.at(1).boolean(),
                secondary_depth_range: body.at(2).int(),
                ceiling: body.at(3).text() == "ceiling",
            },
        }
    }
}

fn threshold(body: &Value, is_3d: bool) -> ConditionDef {
    let seed = body.at(0).long();
    let scale = |index: usize| body.at(index).double();
    ConditionDef::Threshold(Box::new(Threshold {
        noise: OpenSimplexNoise::new(seed),
        // `Long.hashCode`.
        seed: (seed ^ ((seed as u64) >> 32) as i64) as i32,
        threshold: body.at(1).double(),
        roughness: float_def(body.at(2)),
        scale: if is_3d { [scale(3), scale(4), scale(5)] } else { [scale(3), 0.0, scale(4)] },
        is_3d,
    }))
}

fn selector(value: &Value, density: &mut Density) -> Selector {
    let (index, body) = value.case();
    match NUMERIC_PROVIDER.case_name(index) {
        "wover:rnd_int" => Selector::random(body.at(0).int()),
        "wover:nether_noise" => Selector::nether_noise(),
        "betterend:sulphuric_surf" => Selector::sulphuric(),
        "betterend:split_noise" => Selector::split(),
        "betterend:umbra_srf" => Selector::umbra(),
        _ => Selector::VerticalBand {
            noise: density.noise(&Value::Reference(body.at(0).text().to_owned())),
            offset_scale: body.at(1).double(),
            band_scale: body.at(2).double(),
            xz_scale: body.at(3).double(),
            y_scale: body.at(4).double(),
        },
    }
}

pub fn anchor(value: &Value) -> Anchor {
    let (kind, body) = value.case();
    let offset = body.at(0).int();
    match kind {
        0 => Anchor::Absolute(offset),
        1 => Anchor::AboveBottom(offset),
        2 => Anchor::BelowTop(offset),
        _ => Anchor::RelativeToSeaLevel(offset),
    }
}

pub fn biome_set(value: &Value) -> IdSet<Biome> {
    match value {
        Value::TagSet(tag) => IdSet::tagged(BIOMES, tag, |id| id as Biome),
        Value::Direct(items) | Value::List(items) => IdSet::Listed(leak::slice(items.iter().map(|item| crate::biome::biome(item.text())).collect())),
        other => panic!("a biome set is a tag or a list, not {other:?}"),
    }
}

