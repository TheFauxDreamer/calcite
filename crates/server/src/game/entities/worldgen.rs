use calcite_data::entity_type_id;
use calcite_nbt::{Compound, Tag};
use calcite_world::effective_difficulty;
use calcite_worldgen::seeding::AnyRandom;
use calcite_random::RandomSource;
use calcite_worldgen::template::{Bystanders, Conditions, Site, SpawnedEntity, draw_finalize};

use super::create_entity;
use super::entity::{Behavior, Entity};
use super::mob::{Circumstances, Hazard, Jockey, SpawnGroup, SpawnHost, SpawnReason, Spot, finalize_spawn_in};
use crate::physics::Aabb;

const UNSET_ID: i32 = 0;
pub const NO_INHABITED_TIME: i64 = 0;
const PASSENGERS: &str = "Passengers";

struct PlacedHost<'a> {
    generating: bool,
    bystanders: &'a dyn Bystanders,
    mounted: Option<Compound>,
    jockey: Option<Jockey>,
}

pub struct Placed {
    pub kind: &'static str,
    pub tag: Compound,
    pub vehicle: Option<i32>,
    pub rider_first: bool,
    /// The data slots the finalized entity has yet to send.
    pub unsent: Vec<u8>,
}

impl SpawnHost for PlacedHost<'_> {
    fn unridden(&self, kind: usize, area: &Aabb) -> Option<i32> {
        self.bystanders.unridden(kind, [area.min, area.max])
    }

    fn create(&mut self, kind: usize) -> Option<Entity> {
        create_entity(kind, UNSET_ID)
    }

    fn mount(&mut self, jockey: Jockey) {
        self.jockey = Some(jockey);
    }

    fn dismount(&mut self) -> Option<Jockey> {
        self.jockey.take()
    }

    fn witness(&mut self, rider: &Entity) {
        if self.generating {
            self.mounted = rider.save_alone();
        }
    }
}

pub fn create_structure_entity(spawned: &mut SpawnedEntity) {
    let Some(mut entity) = entity_type_id(spawned.kind).and_then(|kind| create_entity(kind, UNSET_ID)) else {
        return;
    };
    // `EndCityPieces` only moves its sentries into place, so they keep the yaw every living entity is created with.
    if spawned.kind == "minecraft:shulker" && spawned.tag.get("Rotation").is_none() {
        let rotation = entity.body.rotation.map(Tag::Float).to_vec();
        spawned.tag.insert("Rotation".to_owned(), Tag::List(rotation));
    }
    entity.load(&spawned.tag);
    super::hanging::keep_placed_yaw(&mut entity, &spawned.tag);
    let riders = spawned.tag.remove(PASSENGERS);
    if let Some(saved) = entity.save_alone() {
        spawned.tag = saved;
    }
    if let Some(riders) = riders {
        spawned.tag.insert(PASSENGERS.to_owned(), riders);
    }
}

pub fn finalize_placed(
    mut entity: Entity,
    spawn: &Circumstances,
    random: &mut impl RandomSource,
    group: &mut Option<SpawnGroup>,
    (generating, bystanders): (bool, &dyn Bystanders),
) -> Option<Placed> {
    let mut host = PlacedHost { generating, bystanders, mounted: None, jockey: None };
    finalize_spawn_in(&mut entity, spawn, random, group, &mut host);
    let jockey = host.jockey.take();
    let vehicle = match jockey {
        Some(Jockey::Existing(vehicle)) => Some(vehicle),
        _ => None,
    };
    let rider_first = matches!(jockey, Some(Jockey::New(_)));
    let (root, riders) = match jockey {
        Some(Jockey::New(mount)) => (*mount, vec![host.mounted.take().or_else(|| entity.save_alone())]),
        Some(Jockey::Rider { rider, .. }) => (entity, vec![rider.save_alone()]),
        Some(Jockey::Caravan { mount, behind, .. }) => (*mount, vec![entity.save_alone(), behind.save_alone()]),
        Some(Jockey::Existing(_)) | None => (entity, Vec::new()),
    };
    let unsent = root.data.unsent_slots();
    let mut saved = root.save_alone()?;
    let riders: Vec<Tag> = riders.into_iter().flatten().map(Tag::Compound).collect();
    if !riders.is_empty() {
        saved.insert(PASSENGERS.to_owned(), Tag::List(riders));
    }
    Some(Placed { kind: root.definition().name, tag: saved, vehicle, rider_first, unsent })
}

pub fn placed_circumstances(conditions: &Conditions, (biome, inhabited_time): (Option<u32>, i64), reason: SpawnReason, structures: &[usize]) -> Circumstances<'static> {
    let effective = effective_difficulty(conditions.difficulty, conditions.clock_time, inhabited_time, conditions.moon_brightness);
    Circumstances { biome, reason, hazard: Hazard { difficulty: conditions.difficulty, effective }, spot: Spot::placed(conditions, structures) }
}

pub fn finalize_structure_entity(spawned: &mut SpawnedEntity, site: &Site, random: &mut AnyRandom, bystanders: &dyn Bystanders) {
    let entity = entity_type_id(spawned.kind).and_then(|kind| create_entity(kind, UNSET_ID));
    let Some(mut entity) = entity.filter(|entity| matches!(entity.behavior, Behavior::Mob(_))) else {
        draw_finalize(spawned, site, random, bystanders);
        return;
    };
    entity.load(&spawned.tag);
    super::hanging::keep_placed_yaw(&mut entity, &spawned.tag);
    if spawned.placed {
        super::hanging::turn_placed_mob(&mut entity);
    }
    let spawn = placed_circumstances(&site.conditions, (Some(u32::from(site.biome)), site.inhabited_time), SpawnReason::Structure, &site.structures);
    if super::mob::friendsandfoes::illusioner_swap::replaces(entity.kind)
        && let Some(swap) = super::mob::friendsandfoes::illusioner_swap::replacement(&mut entity, UNSET_ID)
        && let Some(placed) = finalize_placed(swap, &spawn, random, &mut None, (site.generating, bystanders))
    {
        // F&F's `StructureTemplateEntitySpawnMixin`: its illusioner goes in first, and the vanilla one still goes in,
        // its `finalizeSpawn` skipped and its gear given away.
        let mut before = SpawnedEntity::new(placed.kind, spawned.position, None);
        before.tag = placed.tag;
        before.vehicle = placed.vehicle;
        before.rider_first = placed.rider_first;
        before.unsent = placed.unsent;
        spawned.before.push(before);
        spawned.unsent = entity.data.unsent_slots();
        if let Some(saved) = entity.save_alone() {
            spawned.tag = saved;
        }
        return;
    }
    if let Some(placed) = finalize_placed(entity, &spawn, random, &mut None, (site.generating, bystanders)) {
        spawned.kind = placed.kind;
        spawned.tag = placed.tag;
        spawned.vehicle = placed.vehicle;
        spawned.rider_first = placed.rider_first;
        spawned.unsent = placed.unsent;
    }
}
