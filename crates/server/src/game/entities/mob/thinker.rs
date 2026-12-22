use calcite_ai::brain::{GlobalPos, MemoryCodec, MemoryKind, MemoryValue, Mind, PackedMemory, Positions};
use calcite_nbt::{Compound, Tag};
use calcite_random::LegacyRandom;

use calcite_data::attribute_ids::FOLLOW_RANGE;

use super::{MobBrain, MobKind};

pub struct Thinker {
    pub mind: Mind,
    pub brain: MobBrain,
}

pub fn remake_brain(mob: &mut super::MobState, data: &crate::game::entities::data::SynchedData, random: &mut LegacyRandom) {
    let packed = mob.thinker.as_ref().map(|thinker| thinker.mind.memories.pack()).unwrap_or_default();
    mob.thinker = make_brain(mob, data, packed, random);
}

pub fn make_brain(mob: &super::MobState, data: &crate::game::entities::data::SynchedData, packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Option<Box<Thinker>> {
    let thinker = match &mob.kind {
        MobKind::Villager(villager) => {
            let profession = super::villager::VillagerData::of(data, calcite_data::entity_data_ids::VILLAGER_DATA_VILLAGER_DATA).profession as u32;
            super::villager_brain::make_brain(packed, random, profession, villager.ageable.age < 0)
        }
        MobKind::Armadillo(_) => super::armadillo::make_brain(packed, random),
        MobKind::Crab(_) => super::friendsandfoes::crab_brain::make_brain(packed, random),
        MobKind::Goat(_) => super::goat::make_brain(packed, random),
        MobKind::Equine(equine) if equine.breed.camel() => super::equine::make_camel_brain(packed, random),
        MobKind::Frog(_) => super::frog::make_brain(packed, random),
        MobKind::Axolotl(_) => super::axolotl_brain::make_brain(packed, random),
        MobKind::Nautilus(nautilus) => super::nautilus::make_brain(nautilus.zombie, packed, random),
        MobKind::Sniffer(_) => super::sniffer_brain::make_brain(packed, random),
        MobKind::HappyGhast(_) => super::happy_ghast_brain::make_brain(packed, random),
        MobKind::Allay(_) => super::allay_brain::make_brain(packed, random),
        MobKind::Nether(super::nether::Nether::Hoglin(_)) => super::nether::make_hoglin_brain(packed, random),
        MobKind::Nether(super::nether::Nether::Zoglin(_)) => super::nether::make_zoglin_brain(packed, random),
        MobKind::Nether(super::nether::Nether::Piglin(_)) => super::nether::make_piglin_brain(packed, random),
        MobKind::Nether(super::nether::Nether::Brute(_)) => super::nether::make_brute_brain(packed, random),
        MobKind::Hostile(super::hostile::Hostile::Breeze(_)) => super::hostile::make_breeze_brain(packed, random),
        MobKind::Golem(super::golem::Golem::Copper(_)) => super::golem::make_copper_brain(packed, random),
        MobKind::Hostile(super::hostile::Hostile::Warden(_)) => super::hostile::make_warden_brain(packed, random, mob.living.attributes.value(FOLLOW_RANGE) as f32),
        MobKind::Hostile(super::hostile::Hostile::Creaking(_)) => super::hostile::make_creaking_brain(packed, random),
        kind if super::aquatic::is_tadpole(kind) => super::aquatic::tadpole_brain(packed, random),
        _ => return None,
    };
    Some(Box::new(thinker))
}

fn global_tag(pos: &GlobalPos) -> Tag {
    let mut tag = Compound::new();
    tag.insert("dimension".to_owned(), Tag::String(pos.dimension.clone()));
    tag.insert("pos".to_owned(), Tag::IntArray(pos.pos.to_vec()));
    Tag::Compound(tag)
}

fn global_of(tag: &Tag) -> Option<GlobalPos> {
    let Tag::Compound(pos) = tag else {
        return None;
    };
    let dimension = calcite_data::identifier::parse(pos.string("dimension")?)?;
    let pos: [i32; 3] = pos.int_array("pos")?.try_into().ok()?;
    Some(GlobalPos { dimension, pos })
}

fn memory_tag(memory: &PackedMemory) -> Option<Tag> {
    let value = match (&memory.value, memory.kind.codec()?) {
        (MemoryValue::Global(pos), MemoryCodec::GlobalPos) => global_tag(pos),
        (MemoryValue::Globals(Positions(positions)), MemoryCodec::GlobalPosList) => Tag::List(positions.iter().map(global_tag).collect()),
        (MemoryValue::Bool(value), MemoryCodec::Bool) => Tag::Byte(i8::from(*value)),
        (MemoryValue::Long(value), MemoryCodec::Long) => Tag::Long(*value),
        (MemoryValue::Int(value), MemoryCodec::Int) => Tag::Int(*value),
        (MemoryValue::Unit, MemoryCodec::Unit) => Tag::Compound(Compound::new()),
        (MemoryValue::Uuid(uuid), MemoryCodec::Uuid) => Tag::from_uuid(*uuid),
        (MemoryValue::Block(pos), MemoryCodec::BlockPos) => Tag::IntArray(pos.to_vec()),
        _ => return None,
    };
    let mut tag = Compound::new();
    tag.insert("value".to_owned(), value);
    if let Some(time_to_live) = memory.time_to_live {
        tag.insert("ttl".to_owned(), Tag::Long(time_to_live));
    }
    Some(Tag::Compound(tag))
}

fn memory_of(kind: MemoryKind, tag: &Compound) -> Option<PackedMemory> {
    let value = tag.get("value")?;
    let value = match kind.codec()? {
        MemoryCodec::GlobalPos => MemoryValue::Global(global_of(value)?),
        MemoryCodec::GlobalPosList => {
            let Tag::List(positions) = value else {
                return None;
            };
            MemoryValue::Globals(Positions(positions.iter().map(global_of).collect::<Option<Vec<_>>>()?))
        }
        MemoryCodec::Bool => MemoryValue::Bool(value.byte_value()? != 0),
        MemoryCodec::Long => MemoryValue::Long(value.long_value()?),
        MemoryCodec::Int => MemoryValue::Int(value.int_value()?),
        MemoryCodec::Unit => MemoryValue::Unit,
        MemoryCodec::Uuid => MemoryValue::Uuid(super::combat::uuid_of(Some(value))?),
        MemoryCodec::BlockPos => {
            let Tag::IntArray(pos) = value else {
                return None;
            };
            MemoryValue::Block(pos.as_slice().try_into().ok()?)
        }
    };
    let time_to_live = tag.get("ttl").and_then(Tag::long_value);
    Some(PackedMemory { kind, value, time_to_live })
}

pub fn save(thinker: Option<&Thinker>, put: &mut impl FnMut(&str, Tag)) {
    let mut memories = Compound::new();
    for memory in thinker.map(|thinker| thinker.mind.memories.pack()).unwrap_or_default() {
        if let Some(tag) = memory_tag(&memory) {
            memories.insert(memory.kind.id(), tag);
        }
    }
    let mut brain = Compound::new();
    brain.insert("memories".to_owned(), Tag::Compound(memories));
    put("Brain", Tag::Compound(brain));
}

pub fn packed(tag: &Compound) -> Option<Vec<PackedMemory>> {
    let brain = tag.compound("Brain")?;
    let Some(memories) = brain.compound("memories") else {
        return Some(Vec::new());
    };
    let packed = memories
        .iter()
        .filter_map(|(name, memory)| match (MemoryKind::named(name), memory) {
            (Some(kind), Tag::Compound(memory)) => memory_of(kind, memory),
            _ => None,
        })
        .collect();
    Some(packed)
}
