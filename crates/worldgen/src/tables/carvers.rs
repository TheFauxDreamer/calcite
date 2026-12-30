use std::collections::HashMap;

use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::carvers::CARVER_DIRECT;
use calcite_registries::value::Value;

use crate::definition::{BiomeCarvers, BiomeDef, CanyonDef, CarverDef, CaveDef, EndRoundCaveDef, EndTunnelDef};
use crate::tables::leak;
use crate::tables::values::{float_def, height_def, int_def};

pub struct Carvers<'r> {
    ids: HashMap<&'r str, u16>,
    pub defs: Vec<CarverDef>,
}

impl<'r> Carvers<'r> {
    pub fn new(registry: &'r LoadedRegistry) -> Carvers<'r> {
        Carvers {
            ids: registry.entries.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index as u16)).collect(),
            defs: registry.entries.iter().map(|entry| carver(&entry.value)).collect(),
        }
    }

    pub fn biomes(&mut self, registry: &LoadedRegistry) -> Vec<BiomeDef> {
        registry.entries.iter().map(|entry| self.biome(&entry.id, &entry.value)).collect()
    }

    fn biome(&mut self, name: &str, value: &Value) -> BiomeDef {
        let climate = value.at(0);
        let carvers = match value.at(3).at(0) {
            Value::TagSet(tag) => BiomeCarvers::Tagged(leak::text(tag)),
            listed => BiomeCarvers::Listed(leak::slice(listed.items().iter().map(|carver| self.carver(carver)).collect())),
        };
        BiomeDef {
            name: leak::text(name),
            temperature: climate.at(1).float(),
            frozen: climate.at(2).text() == "frozen",
            carvers,
        }
    }

    fn carver(&mut self, value: &Value) -> u16 {
        match value {
            Value::Reference(id) => *self.ids.get(id.as_str()).unwrap_or_else(|| panic!("the carver {id} is bound")),
            Value::Inline(direct) => {
                self.defs.push(carver(direct));
                (self.defs.len() - 1) as u16
            }
            other => panic!("a carver is a reference or inline, not {other:?}"),
        }
    }
}

fn carver(value: &Value) -> CarverDef {
    let (index, body) = value.case();
    match CARVER_DIRECT.case_name(index) {
        "minecraft:cave" => CarverDef::Cave(CaveDef {
            probability: body.at(0).float(),
            y: height_def(body.at(1)),
            count: int_def(body.at(2)),
            thickness: float_def(body.at(3)),
            weird_thickness_bias: body.at(4).boolean(),
            room_vertical_radius_multiplier: float_def(body.at(5)),
            horizontal_radius_multiplier: float_def(body.at(6)),
            vertical_radius_multiplier: float_def(body.at(7)),
            start_vertical_radius_multiplier: float_def(body.at(8)),
            floor_level: float_def(body.at(9)),
        }),
        "betterend:end_round_cave" => CarverDef::EndRoundCave(EndRoundCaveDef {
            probability: body.at(0).float(),
            y: height_def(body.at(1)),
            radius: int_def(body.at(2)),
            vertical_squash: body.at(3).float(),
        }),
        "betterend:end_tunnel_cave" => CarverDef::EndTunnel(EndTunnelDef { probability: body.at(0).float(), threshold: body.at(1).float() }),
        _ => {
            let shape = body.at(3);
            CarverDef::Canyon(CanyonDef {
                probability: body.at(0).float(),
                y: height_def(body.at(1)),
                vertical_rotation: float_def(body.at(2)),
                distance_factor: float_def(shape.at(0)),
                thickness: float_def(shape.at(1)),
                width_smoothness: shape.at(2).int(),
                horizontal_radius_factor: float_def(shape.at(3)),
                vertical_radius_default_factor: shape.at(4).float(),
                vertical_radius_center_factor: shape.at(5).float(),
                y_scale: float_def(shape.at(6)),
            })
        }
    }
}
