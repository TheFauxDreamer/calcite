use std::sync::LazyLock;

use calcite_ai::brain::mobs::villager::{HideView, PoiKinds, PoiReleaser, VillagerFacts, VillagerView};
use calcite_ai::brain::poi_sensors::BedSeer;
use calcite_ai::brain::{BrainView, GlobalPos, MemoryKind, MemoryValue};
use calcite_data::entity_data_ids::{LIVING_ENTITY_SLEEPING_POS_ID, VILLAGER_DATA_VILLAGER_DATA};
use calcite_data::{poi_types, professions};
use calcite_protocol::play::EntityValue;
use calcite_world::Occupancy;

use super::view::{MobCtx, entity_glimpse};
use super::villager::VillagerData;
use super::{MobKind, state};
use crate::game::entities::tick::Effect;
use crate::physics::Aabb;

const UNEMPLOYED: &str = "minecraft:none";
const NITWIT: &str = "minecraft:nitwit";
const FARMER: &str = "minecraft:farmer";
const OCCUPIED: &str = "occupied";
const SLEEPABLE_BEDS: &str = "minecraft:villagers_can_sleep_on_bed";
const HOME: &str = "minecraft:home";
const MEETING: &str = "minecraft:meeting";

fn poi_named(name: &str) -> u16 {
    poi_types().iter().position(|kind| kind.name == name).expect("vanilla has the poi type") as u16
}

static HOME_POI: LazyLock<u16> = LazyLock::new(|| poi_named(HOME));
static MEETING_POI: LazyLock<u16> = LazyLock::new(|| poi_named(MEETING));

fn profession_named(name: &str) -> u32 {
    professions().iter().position(|profession| profession.name == name).expect("vanilla has the profession") as u32
}

static UNEMPLOYED_ID: LazyLock<u32> = LazyLock::new(|| profession_named(UNEMPLOYED));
static NITWIT_ID: LazyLock<u32> = LazyLock::new(|| profession_named(NITWIT));
static FARMER_ID: LazyLock<u32> = LazyLock::new(|| profession_named(FARMER));

const POI_TYPES: &str = "minecraft:point_of_interest_type";
const ACQUIRABLE_JOB_SITES: &str = "minecraft:acquirable_job_site";

/// A profession's `heldJobSite`: none where a mod's config turns the profession off.
pub fn held_job_sites(profession: u32) -> &'static [u16] {
    if super::friendsandfoes::beekeeper::job_sites_closed(profession) {
        return &[];
    }
    professions()[profession as usize].held_job_site
}

pub fn acquirable_job_sites(profession: u32) -> PoiKinds {
    let data = &professions()[profession as usize];
    if super::friendsandfoes::beekeeper::job_sites_closed(profession) {
        return PoiKinds(Vec::new());
    }
    if !data.acquires_any_job_site {
        return PoiKinds(data.acquirable_job_site.to_vec());
    }
    let tagged = calcite_data::tags().get(POI_TYPES, ACQUIRABLE_JOB_SITES).map(|kinds| kinds.iter().map(|&kind| kind as u16).collect()).unwrap_or_default();
    PoiKinds(tagged)
}

impl MobCtx<'_> {
    pub fn villager_data(&self) -> VillagerData {
        let synched = self.synched.iter().rev().find(|(slot, _)| *slot == VILLAGER_DATA_VILLAGER_DATA);
        match synched {
            Some((_, EntityValue::Villager(_, [kind, profession, level]))) => VillagerData { kind: *kind, profession: *profession, level: *level },
            _ => VillagerData::of(self.data, VILLAGER_DATA_VILLAGER_DATA),
        }
    }

    pub fn sleeping_pos(&self) -> Option<[i32; 3]> {
        let synched = self.synched.iter().rev().find(|(slot, _)| *slot == LIVING_ENTITY_SLEEPING_POS_ID).map(|(_, value)| value);
        match synched.unwrap_or_else(|| self.data.get(LIVING_ENTITY_SLEEPING_POS_ID)) {
            EntityValue::PresentBlockPos(_, packed) => Some(calcite_protocol::play::unpack_block_position(*packed)),
            _ => None,
        }
    }

    fn level_of(&self, dimension: &str) -> Option<usize> {
        self.me.world.level_index(dimension)
    }
}

impl VillagerView for MobCtx<'_> {
    fn sleeping(&self) -> bool {
        self.sleeping_pos().is_some()
    }

    fn facts(&self) -> VillagerFacts {
        let data = self.villager_data();
        VillagerFacts { profession: data.profession as u32, xp: self.villager.as_ref().map_or(0, |villager| villager.xp), level: data.level }
    }

    fn villager(&self, id: i32) -> Option<(VillagerFacts, bool)> {
        let entity = self.store.get(id)?;
        let MobKind::Villager(villager) = &state(entity)?.kind else {
            return None;
        };
        let data = VillagerData::of(&entity.data, VILLAGER_DATA_VILLAGER_DATA);
        Some((VillagerFacts { profession: data.profession as u32, xp: villager.xp, level: data.level }, entity_glimpse(entity).alive))
    }

    fn memory_of(&self, other: i32, kind: MemoryKind) -> Option<MemoryValue> {
        let thinker = state(self.store.get(other)?)?.thinker.as_deref()?;
        thinker.mind.memories.values().find(|(held, _, _)| *held == kind).map(|(_, value, _)| value.clone())
    }

    fn unemployed(&self, profession: u32) -> bool {
        profession == *UNEMPLOYED_ID
    }

    fn nitwit(&self, profession: u32) -> bool {
        profession == *NITWIT_ID
    }

    fn farmer(&self, profession: u32) -> bool {
        profession == *FARMER_ID
    }

    fn unemployed_profession(&self) -> u32 {
        *UNEMPLOYED_ID
    }

    fn holds_job_site(&self, profession: u32, kind: u16) -> bool {
        held_job_sites(profession).contains(&kind)
    }

    fn profession_holding(&self, kind: u16) -> Option<u32> {
        (0..professions().len() as u32).find(|&profession| held_job_sites(profession).contains(&kind))
    }

    fn set_profession(&mut self, profession: u32) {
        let mut data = self.villager_data();
        if data.profession != profession as i32
            && let Some(villager) = self.villager.as_deref_mut()
        {
            villager.offers = None;
        }
        data.profession = profession as i32;
        let serializer = i32::from(calcite_data::data_serializers::VILLAGER_DATA);
        self.synched.push((VILLAGER_DATA_VILLAGER_DATA, EntityValue::Villager(serializer, [data.kind, data.profession, data.level.max(1)])));
    }

    fn refresh_brain(&mut self) {
        self.refresh_brain = true;
    }

    fn pois_with_space(&mut self, kinds: &PoiKinds, center: [i32; 3], radius: i32) -> Vec<([i32; 3], u16)> {
        let level = &self.me.world.levels[self.me.level];
        let records = level.poi.borrow_mut().in_range(&|kind| kinds.test(kind), center, radius, Occupancy::HasSpace);
        records.into_iter().map(|record| (record.pos, record.kind)).collect()
    }

    fn poi_type(&mut self, at: &GlobalPos) -> Option<u16> {
        let level = self.level_of(&at.dimension)?;
        self.me.world.levels[level].poi.borrow_mut().type_at(at.pos)
    }

    fn take_poi(&mut self, kinds: &PoiKinds, pos: [i32; 3]) {
        let level = &self.me.world.levels[self.me.level];
        level.poi.borrow_mut().take(&|kind| kinds.test(kind), |_, found| found == pos, pos, 1);
    }

    fn release_poi(&mut self, at: &GlobalPos) {
        if let Some(level) = self.level_of(&at.dimension) {
            self.me.world.levels[level].poi.borrow_mut().release(at.pos);
        }
    }

    fn note_poi_update(&mut self, pos: [i32; 3]) {
        self.me.world.levels[self.me.level].note_poi_update(pos);
    }

    fn poi_type_hash(&self, kind: u16) -> i32 {
        i32::from(kind)
    }

    fn poi_valid_range(&self, kind: u16) -> i32 {
        poi_types()[usize::from(kind)].valid_range
    }

    fn path_to_any(&mut self, targets: &[[i32; 3]], reach: i32) -> Option<([i32; 3], bool)> {
        BedSeer::path_to_any(self, targets, reach)
    }

    fn path_reaches_for(&mut self, other: i32, target: [i32; 3], accuracy: i32) -> bool {
        self.path_for_other_reaches(other, target, accuracy)
    }

    fn bed_occupied(&self, pos: [i32; 3]) -> Option<bool> {
        let state = self.me.world.block_state(self.me.level, pos);
        crate::world::interaction::has_tag(state, SLEEPABLE_BEDS).then(|| crate::world::interaction::is_true(state, OCCUPIED))
    }

    fn villager_sleeping_in(&self, pos: [i32; 3]) -> bool {
        let block = Aabb::of_block(pos);
        self.store.search(&block).into_iter().filter_map(|id| self.store.get(id)).any(|entity| {
            matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Villager(_))) && super::villager::sleeping_pos_of(&entity.data).is_some()
        })
    }

    fn entity_event(&mut self, entity: i32, event: u8) {
        if entity == self.id {
            self.effects.push(Effect::ToTrackers(calcite_protocol::play::entity_event(entity, event)));
        } else {
            self.effects.push(Effect::EventOf(entity, event));
        }
    }
}

pub fn remembers_poi(memory: MemoryKind, kind: u16, profession: u32) -> bool {
    match memory {
        MemoryKind::Home => kind == *HOME_POI,
        MemoryKind::JobSite => held_job_sites(profession).contains(&kind),
        MemoryKind::PotentialJobSite => acquirable_job_sites(*UNEMPLOYED_ID).test(kind),
        MemoryKind::MeetingPoint => kind == *MEETING_POI,
        _ => false,
    }
}

impl PoiReleaser for MobCtx<'_> {
    fn release_poi_memory(&mut self, memory: MemoryKind) {
        let Some(MemoryValue::Global(at)) = self.memories().values().find(|(held, _, _)| *held == memory).map(|(_, value, _)| value.clone()) else {
            return;
        };
        let Some(level) = self.level_of(&at.dimension) else {
            return;
        };
        let kind = self.me.world.levels[level].poi.borrow_mut().type_at(at.pos);
        let profession = self.villager_data().profession as u32;
        if kind.is_some_and(|kind| remembers_poi(memory, kind, profession)) {
            self.me.world.levels[level].poi.borrow_mut().release(at.pos);
            self.me.world.levels[level].note_poi_update(at.pos);
        }
    }
}

impl HideView for MobCtx<'_> {
    fn first_home_within(&mut self, radius: i32) -> Option<[i32; 3]> {
        let center = self.me.body.block_position();
        let level = &self.me.world.levels[self.me.level];
        let homes = level.poi.borrow_mut().in_range(&|kind| kind == *HOME_POI, center, radius, Occupancy::Any);
        homes.first().map(|record| record.pos)
    }

    fn random_home_within(&mut self, radius: i32) -> Option<[i32; 3]> {
        let center = self.me.body.block_position();
        let level = &self.me.world.levels[self.me.level];
        let random = &mut *self.random;
        level.poi.borrow_mut().random(&|kind| kind == *HOME_POI, |_| true, Occupancy::Any, center, radius, random)
    }
}
