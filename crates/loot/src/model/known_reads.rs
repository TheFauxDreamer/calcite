use std::sync::atomic::{AtomicU32, Ordering};

use super::tables::LootReads;

const KNOWN: u32 = 1 << 31;
const DEPTH_SHIFT: u32 = 16;

static READS: AtomicU32 = AtomicU32::new(0);

pub(super) fn known() -> Option<LootReads> {
    let packed = READS.load(Ordering::Acquire);
    (packed & KNOWN != 0).then(|| unpacked(packed))
}

pub(super) fn learn(reads: LootReads) {
    READS.store(packed(reads) | KNOWN, Ordering::Release);
}

fn packed(reads: LootReads) -> u32 {
    let LootReads { entity_data, block_entity_data, passengers, targets, slots, player, lightning, looking_at, components, score_name, vehicle, tags, relation_depth } = reads;
    let flags = [entity_data, block_entity_data, passengers, targets, slots, player, lightning, looking_at, components, score_name, vehicle, tags];
    flags.into_iter().enumerate().fold(u32::from(relation_depth) << DEPTH_SHIFT, |packed, (at, flag)| packed | u32::from(flag) << at)
}

fn unpacked(packed: u32) -> LootReads {
    let flag = |at: u32| packed >> at & 1 != 0;
    LootReads {
        entity_data: flag(0),
        block_entity_data: flag(1),
        passengers: flag(2),
        targets: flag(3),
        slots: flag(4),
        player: flag(5),
        lightning: flag(6),
        looking_at: flag(7),
        components: flag(8),
        score_name: flag(9),
        vehicle: flag(10),
        tags: flag(11),
        relation_depth: (packed >> DEPTH_SHIFT) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::{LootReads, packed, unpacked};

    #[test]
    fn every_flag_survives_packing() {
        let depths = [LootReads::NONE, LootReads::ALL, LootReads { relation_depth: 255, looking_at: true, ..LootReads::NONE }, LootReads { relation_depth: 3, tags: false, ..LootReads::ALL }];
        for reads in depths {
            assert_eq!(format!("{:?}", unpacked(packed(reads))), format!("{reads:?}"));
        }
        for at in 0..12 {
            assert_eq!(packed(unpacked(1 << at)), 1 << at);
        }
    }
}
