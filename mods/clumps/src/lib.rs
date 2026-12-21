//! Clumps 26.4.1 (`clumps`), rewritten for Calcite: experience orbs clump together and a player takes them at once.
//!
//! The original is a Mixin on `ExperienceOrb` (`MixinExperienceOrb`):
//! - any two orbs merge, whatever their value and merge group, and an orb keeps how many orbs of each value it holds,
//!   saved as `ClumpsStoredValues` (or read from the older `clumpedMap`); its value is the sum,
//! - a player takes a whole orb at once and keeps no pickup delay: each value held repairs with Mending in turn, and
//!   what they leave is given as experience in one go.
//!
//! The original's quirks stay: a merge or a join sets the count from the orb's values before the new ones are added,
//! and an orb loaded with a vanilla count takes `value × count` as its value.
//!
//! Not ported: the `ClumpsEvents` value and repair events, an API for other mods, which none on the server use.

use calcite_mod_api::nbt::{Compound, Tag};
use calcite_mod_api::{ExperienceOrbRules, Mod, Orb, Registrar};

/// `ClumpsConstants.CLUMPS_STORED_VALUES_KEY`.
pub const STORED_VALUES: &str = "ClumpsStoredValues";
/// `ClumpsConstants.LEGACY_CLUMPS_STORED_VALUES_KEY`.
pub const LEGACY_STORED_VALUES: &str = "clumpedMap";

#[derive(Default)]
pub struct Clumps;

impl Mod for Clumps {
    fn id(&self) -> &'static str {
        "clumps"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        registrar.experience_orb_rules(ClumpRules);
    }
}

pub struct ClumpRules;

impl ExperienceOrbRules for ClumpRules {
    fn saved_key(&self) -> &'static str {
        STORED_VALUES
    }

    /// `readAdditionalSaveData`: the stored values, the legacy ones, or the orb's own value and count.
    fn load(&self, orb: &mut Orb, saved: &Compound) {
        let entries = stored(saved).or_else(|| legacy(saved)).unwrap_or_else(|| vec![(orb.value, orb.count)]);
        set(orb, entries);
    }

    /// The instance `canMerge`: any other orb still in the world.
    fn can_merge(&self, _: &Orb, _: &Orb, _: bool) -> bool {
        true
    }

    /// `merge`: the count from this orb's values alone, the younger age, then both orbs' values together.
    fn merge(&self, this: &mut Orb, other: &Orb) {
        let mine = clumped(this);
        let theirs = values_of(other);
        this.count = total(&mine);
        this.age = this.age.min(other.age);
        set(this, summed(&mine, &theirs));
    }

    /// The static `canMerge`: any orb still in the world.
    fn can_join(&self, _: &Orb, _: i32, _: bool) -> bool {
        true
    }

    /// `tryMergeToExisting`: one more orb of `value`, the count from the values before it, and a fresh age.
    fn join(&self, existing: &mut Orb, value: i32) {
        let mine = clumped(existing);
        set(existing, summed(&mine, &[(value, 1)]));
        existing.count = total(&mine);
        existing.age = 0;
    }

    /// `playerTouch`: each value held, as many times as orbs of it.
    fn take(&self, orb: &mut Orb) -> Option<Vec<i32>> {
        if orb.value == 0 && !resolve(orb) {
            return Some(Vec::new());
        }
        let entries = clumped(orb);
        Some(entries.iter().flat_map(|&(value, orbs)| std::iter::repeat_n(value, usize::try_from(orbs).unwrap_or(0))).collect())
    }
}

/// `clumps$getClumpedMap`: the orb's values, starting as one orb of its own value.
fn clumped(orb: &mut Orb) -> Vec<(i32, i32)> {
    if orb.extra.is_none() {
        orb.extra = Some(to_tag(&[(orb.value, 1)]));
    }
    orb.extra.as_ref().map(from_tag).unwrap_or_default()
}

/// The other orb's values, as `clumps$getClumpedMap` gives them; that orb goes, so it keeps nothing.
fn values_of(orb: &Orb) -> Vec<(i32, i32)> {
    orb.extra.as_ref().map_or_else(|| vec![(orb.value, 1)], from_tag)
}

/// `clumps$setClumpedMap`: keeps the values and makes the orb's value their sum.
fn set(orb: &mut Orb, entries: Vec<(i32, i32)>) {
    orb.extra = Some(to_tag(&entries));
    resolve(orb);
}

/// `clumps$resolve`: the value is the sum of each value times its orbs, or 1 for none. True when it is above zero.
fn resolve(orb: &mut Orb) -> bool {
    let entries = clumped(orb);
    orb.value = if entries.is_empty() { 1 } else { entries.iter().fold(0i32, |sum, &(value, orbs)| sum.wrapping_add(value.wrapping_mul(orbs))) };
    orb.value > 0
}

/// `values().stream().reduce(Integer::sum).orElse(1)`.
fn total(entries: &[(i32, i32)]) -> i32 {
    if entries.is_empty() { 1 } else { entries.iter().fold(0i32, |sum, &(_, orbs)| sum.wrapping_add(orbs)) }
}

/// `Collectors.toMap(..., Integer::sum)` over both maps' entries: a `HashMap`, so its own order.
fn summed(first: &[(i32, i32)], second: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut entries: Vec<(i32, i32)> = Vec::new();
    for &(value, orbs) in first.iter().chain(second) {
        match entries.iter_mut().find(|(known, _)| *known == value) {
            Some((_, sum)) => *sum = sum.wrapping_add(orbs),
            None => entries.push((value, orbs)),
        }
    }
    hash_map_order(entries)
}

/// A `HashMap<Integer, Integer>` iterates by bucket, an `Integer`'s hash being its value.
fn hash_map_order(entries: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    let hashes: Vec<i32> = entries.iter().map(|(value, _)| *value).collect();
    calcite_java::hash_map_order(&hashes).into_iter().map(|index| entries[index]).collect()
}

/// `ClumpsStoredValues`, read with `CLUMPED_MAP_CODEC` into a map in the compound's order. Nothing
/// when a key is not a number or a value not an int, as the codec fails then.
fn stored(saved: &Compound) -> Option<Vec<(i32, i32)>> {
    let Some(Tag::Compound(values)) = saved.get(STORED_VALUES) else {
        return None;
    };
    // The codec reads the compound as Java holds it: by its keys' hash buckets.
    values
        .clone()
        .into_java_order()
        .iter()
        .map(|(key, value)| match value {
            Tag::Int(orbs) => key.parse::<i32>().ok().map(|value| (value, *orbs)),
            _ => None,
        })
        .collect()
}

/// The older `clumpedMap`: a compound read into a `HashMap`, skipping what is not an int.
fn legacy(saved: &Compound) -> Option<Vec<(i32, i32)>> {
    let Some(Tag::Compound(values)) = saved.get(LEGACY_STORED_VALUES) else {
        return None;
    };
    let entries = values
        .iter()
        .filter_map(|(key, value)| match value {
            Tag::Int(orbs) => key.parse::<i32>().ok().map(|value| (value, *orbs)),
            _ => None,
        })
        .collect();
    Some(hash_map_order(entries))
}

/// The values as the orb keeps them: a compound by value, in the map's order. Saved in Java's key order.
fn to_tag(entries: &[(i32, i32)]) -> Tag {
    let mut compound = Compound::new();
    for &(value, orbs) in entries {
        compound.insert(value.to_string(), Tag::Int(orbs));
    }
    Tag::Compound(compound)
}

fn from_tag(tag: &Tag) -> Vec<(i32, i32)> {
    let Tag::Compound(compound) = tag else {
        return Vec::new();
    };
    compound.iter().filter_map(|(key, value)| Some((key.parse().ok()?, match value { Tag::Int(orbs) => *orbs, _ => return None }))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orb(value: i32) -> Orb {
        Orb { value, count: 1, age: 10, extra: None }
    }

    #[test]
    fn orbs_of_any_value_clump_and_sum() {
        let mut big = orb(7);
        let small = orb(3);
        ClumpRules.merge(&mut big, &small);
        assert_eq!(big.value, 10);
        assert_eq!(big.count, 1, "the count comes from the values before the merge");
        ClumpRules.join(&mut big, 7);
        assert_eq!(big.value, 17);
        assert_eq!(big.count, 2);
        assert_eq!(big.age, 0);
        let mut values = ClumpRules.take(&mut big).unwrap();
        values.sort();
        assert_eq!(values, vec![3, 7, 7]);
    }

    #[test]
    fn a_loaded_vanilla_stack_takes_value_times_count() {
        let mut loaded = Orb { value: 7, count: 3, age: 0, extra: None };
        ClumpRules.load(&mut loaded, &Compound::new());
        assert_eq!(loaded.value, 21);
        assert_eq!(ClumpRules.take(&mut loaded).unwrap(), vec![7, 7, 7]);
    }

    #[test]
    fn stored_values_load_and_save_as_a_compound() {
        let mut saved = Compound::new();
        saved.insert(STORED_VALUES.to_owned(), to_tag(&[(3, 2), (17, 1)]));
        let mut loaded = orb(0);
        ClumpRules.load(&mut loaded, &saved);
        assert_eq!(loaded.value, 23);
        let mut legacy_saved = Compound::new();
        legacy_saved.insert(LEGACY_STORED_VALUES.to_owned(), to_tag(&[(37, 1)]));
        let mut legacy_orb = orb(0);
        ClumpRules.load(&mut legacy_orb, &legacy_saved);
        assert_eq!(legacy_orb.value, 37);
    }

    #[test]
    fn hash_map_order_follows_buckets() {
        assert_eq!(summed(&[(17, 1)], &[(3, 1)]), vec![(17, 1), (3, 1)], "17 and 3 sit in buckets 1 and 3");
        assert_eq!(summed(&[(37, 1)], &[(3, 1)]), vec![(3, 1), (37, 1)], "37 sits in bucket 5");
    }
}
