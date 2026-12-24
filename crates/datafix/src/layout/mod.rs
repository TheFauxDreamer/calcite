mod parse;
mod ty;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub use parse::{Choice, Hook, Options, Registry, Shape};
pub use ty::Ty;

use parse::{Change, parse};

pub struct Schema {
    pub key: u32,
    types: HashMap<Ty, Arc<Shape>>,
    entities: HashMap<String, Arc<Shape>>,
    block_entities: HashMap<String, Arc<Shape>>,
}

static ANY: Shape = Shape::Any;

impl Schema {
    pub fn ty(&self, ty: Ty) -> &Shape {
        self.types.get(&ty).map_or(&ANY, |shape| shape)
    }

    pub fn option(&self, registry: Registry, id: &str) -> Option<&Shape> {
        self.registry(registry).get(id).map(|shape| &**shape)
    }

    fn registry(&self, registry: Registry) -> &HashMap<String, Arc<Shape>> {
        match registry {
            Registry::Entities => &self.entities,
            Registry::BlockEntities => &self.block_entities,
        }
    }

    fn registry_mut(&mut self, registry: Registry) -> &mut HashMap<String, Arc<Shape>> {
        match registry {
            Registry::Entities => &mut self.entities,
            Registry::BlockEntities => &mut self.block_entities,
        }
    }
}

fn schemas() -> &'static [Schema] {
    static SCHEMAS: OnceLock<Vec<Schema>> = OnceLock::new();
    SCHEMAS.get_or_init(|| {
        crate::mods::ASSEMBLED.store(true, std::sync::atomic::Ordering::SeqCst);
        let deltas = parse(include_str!("../../data/schemas.txt")).expect("data/schemas.txt is checked by the build");
        let mut out: Vec<Schema> = Vec::with_capacity(deltas.len());
        for delta in deltas {
            let mut schema = match out.last() {
                Some(last) => Schema {
                    key: delta.key,
                    types: last.types.clone(),
                    entities: last.entities.clone(),
                    block_entities: last.block_entities.clone(),
                },
                None => Schema { key: delta.key, types: HashMap::new(), entities: HashMap::new(), block_entities: HashMap::new() },
            };
            for change in delta.changes {
                match change {
                    Change::Clear(registry) => schema.registry_mut(registry).clear(),
                    Change::Put(registry, id, shape) => {
                        schema.registry_mut(registry).insert(id, shape);
                    }
                    Change::Remove(registry, id) => {
                        schema.registry_mut(registry).remove(&id);
                    }
                    Change::Rename(registry, old, new) => {
                        let map = schema.registry_mut(registry);
                        if let Some(shape) = map.remove(&old) {
                            map.insert(new, shape);
                        }
                    }
                    Change::Type(ty, shape) => {
                        schema.types.insert(ty, shape);
                    }
                }
            }
            if schema.key == crate::mods::MOB_SCHEMA
                && let Some(mob) = schema.entities.get(crate::mods::plain_mob()).cloned()
            {
                for id in crate::mods::mob_ids() {
                    schema.entities.insert((*id).to_owned(), Arc::clone(&mob));
                }
            }
            out.push(schema);
        }
        out
    })
}

pub fn schema(key: u32) -> &'static Schema {
    let all = schemas();
    let index = all.partition_point(|schema| schema.key <= key);
    &all[index.saturating_sub(1)]
}
