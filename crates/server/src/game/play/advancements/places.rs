use calcite_advancements::{AdvancementSet, Key, Trigger};
use calcite_java::mth::floor;
use calcite_loot::{BlockSource, LootCondition, WornSlot, location_matches};

use super::player_condition::player_holds;
use super::{PlayerAdvancements, Rewards};

#[derive(Default)]
pub(super) struct Places {
    biomes: Vec<(u32, u16)>,
    spots: Vec<u16>,
    others: Vec<u16>,
}

fn condition(set: &AdvancementSet, key: Key) -> Option<&LootCondition> {
    match set.trigger(key) {
        Trigger::Location(condition) => condition.as_ref(),
        _ => None,
    }
}

impl Places {
    pub fn sort(set: &AdvancementSet, keys: &[Key]) -> Places {
        let mut places = Places::default();
        for (at, &key) in (0..).zip(keys) {
            let spot = condition(set, key).filter(|_| set.player(key).is_none()).and_then(LootCondition::sole_spot);
            match spot.map(|spot| spot.sole_biomes()) {
                Some(Some(biomes)) => places.biomes.extend(biomes.iter().map(|&biome| (biome, at))),
                Some(None) => places.spots.push(at),
                None => places.others.push(at),
            }
        }
        places.biomes.sort_unstable();
        places.biomes.dedup();
        places
    }

    fn in_biome(&self, biome: u32) -> impl Iterator<Item = u16> + '_ {
        let from = self.biomes.partition_point(|&(other, _)| other < biome);
        self.biomes[from..].iter().take_while(move |&&(other, _)| other == biome).map(|&(_, at)| at)
    }
}

impl PlayerAdvancements {
    pub fn listens_to_location(&self) -> bool {
        !self.registered.location.is_empty()
    }

    pub fn location_reads_player(&self, bare: impl Fn(WornSlot) -> bool) -> bool {
        self.registered.places.others.iter().map(|&at| self.registered.location[usize::from(at)]).any(|key| {
            let barred = condition(&self.set, key).and_then(LootCondition::required_gear).is_some_and(&bare);
            !barred && self.listening(key)
        })
    }

    pub fn location(&mut self, position: [f64; 3], rewards: &mut Rewards) {
        let here = rewards.here;
        let pos = position.map(floor);
        let (keys, places) = (&self.registered.location, &self.registered.places);
        let biome = if BlockSource::is_loaded(here, pos) { here.loaded_biome(pos) } else { None };
        let mut matched: Vec<u16> = biome.into_iter().flat_map(|biome| places.in_biome(biome)).filter(|&at| self.listening(keys[usize::from(at)])).collect();
        matched.extend(places.spots.iter().copied().filter(|&at| {
            let key = keys[usize::from(at)];
            self.listening(key) && condition(&self.set, key).and_then(LootCondition::sole_spot).is_some_and(|spot| location_matches(spot, here, position))
        }));
        if let Some(player) = rewards.player.as_ref() {
            matched.extend(places.others.iter().copied().filter(|&at| {
                let key = keys[usize::from(at)];
                self.listening(key) && condition(&self.set, key).is_none_or(|condition| player_holds(condition, player, rewards)) && self.player_matches(key, rewards)
            }));
        }
        matched.sort_unstable();
        let matched = matched.into_iter().map(|at| keys[usize::from(at)]).collect();
        self.award_all(matched, rewards);
    }
}
