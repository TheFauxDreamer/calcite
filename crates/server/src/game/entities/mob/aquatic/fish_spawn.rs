use calcite_random::RandomSource;

use super::super::spawn::{SpawnGroup, finalize_mob};
use super::super::{MobKind, mob_mut, state};
use super::Aquatic;
use super::fish::FishKind;
use super::fish_variants::{draw_salmon_size, draw_tropical_variant};
use crate::game::entities::entity::Entity;
use crate::game::spawning::betterend::biome_name;

const SULPHUR_SPRINGS: &str = "betterend:sulphur_springs";

fn kind_of(entity: &Entity) -> Option<FishKind> {
    match &state(entity)?.kind {
        MobKind::Aquatic(Aquatic::Fish(fish)) => Some(fish.kind),
        _ => None,
    }
}

pub fn finalize_fish(entity: &mut Entity, (random, biome): (&mut impl RandomSource, Option<u32>), group: &mut Option<SpawnGroup>) -> bool {
    let Some(kind) = kind_of(entity) else {
        return false;
    };
    if kind == FishKind::Salmon {
        let Entity { data, random: own, .. } = entity;
        draw_salmon_size(data, own);
    }
    finalize_mob(entity, random);
    if kind == FishKind::Pufferfish {
        return true;
    }
    let grouped = match group {
        Some(SpawnGroup::School { variant, leader }) => Some((*variant, *leader)),
        _ => None,
    };
    let id = entity.id;
    let Entity { data, behavior, .. } = entity;
    let MobKind::Aquatic(Aquatic::Fish(fish)) = &mut mob_mut(behavior).kind else {
        return true;
    };
    match grouped {
        Some((_, leader)) => fish.leader = Some(leader),
        None => *group = Some(SpawnGroup::School { variant: None, leader: id }),
    }
    if let FishKind::EndFish | FishKind::Cubozoa = kind {
        super::fish::finalize_end_fish(entity, kind, biome.is_some_and(|biome| biome_name(biome) == Some(SULPHUR_SPRINGS)));
        return true;
    }
    if kind != FishKind::TropicalFish {
        return true;
    }
    let known = grouped.and_then(|(variant, _)| variant);
    let drawn = draw_tropical_variant(fish, data, known, random);
    if let (None, Some(variant)) = (known, drawn) {
        *group = Some(SpawnGroup::School { variant: Some(variant), leader: id });
    }
    true
}

pub fn add_follower(leader: &mut Entity) {
    if let MobKind::Aquatic(Aquatic::Fish(fish)) = &mut mob_mut(&mut leader.behavior).kind {
        fish.school_size += 1;
    }
}
