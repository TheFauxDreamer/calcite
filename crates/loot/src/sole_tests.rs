use crate::{EntityPart, EntityPredicate, EntityTarget, LocationTest, LootCondition, WornSlot};

const NO_ITEM: u32 = 0;

impl LootCondition {
    pub fn sole_spot(&self) -> Option<&LocationTest> {
        self.sole_entity().and_then(sole_location).filter(|location| location.reads_no_blocks())
    }

    pub fn required_gear(&self) -> Option<WornSlot> {
        self.sole_entity()?.parts.iter().find_map(|part| match part {
            EntityPart::Worn(slot, test) if test.items.as_ref().is_some_and(|items| !items.contains(&NO_ITEM)) => Some(*slot),
            _ => None,
        })
    }

    fn sole_entity(&self) -> Option<&EntityPredicate> {
        match self {
            LootCondition::AllOf(terms) => match &**terms {
                [term] => term.sole_entity(),
                _ => None,
            },
            LootCondition::Entity { target: EntityTarget::This, predicate } => Some(predicate),
            _ => None,
        }
    }
}

impl LocationTest {
    pub fn sole_biomes(&self) -> Option<&[u32]> {
        match self {
            LocationTest { position: None, biomes: Some(biomes), structures: None, dimension: None, .. } if self.reads_no_blocks() => Some(biomes),
            _ => None,
        }
    }

    fn reads_no_blocks(&self) -> bool {
        matches!(self, LocationTest { smokey: None, light: None, block: None, fluid: None, can_see_sky: None, .. })
    }
}

fn sole_location(predicate: &EntityPredicate) -> Option<&LocationTest> {
    let EntityPredicate { types: None, mainhand: None, head: None, distance: None, vehicle: None, sheep_sheared: None, cube_size: None, raider: None, fishing_hook: None, components, parts } = predicate else {
        return None;
    };
    match &**parts {
        [EntityPart::Location(location)] if components.is_empty() => Some(location),
        _ => None,
    }
}
