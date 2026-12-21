//! The mods' experience orb rules (`registrar.experience_orb_rules`), where the game merges, loads, saves and picks up
//! orbs. Without rules each function gives the game's own answer.

use calcite_mod_api::Orb;
use calcite_nbt::{Compound, Tag};

use super::host;
use crate::game::entities::orb::OrbState;

fn view(orb: &OrbState) -> Orb {
    Orb { value: orb.value, count: orb.count, age: orb.age, extra: orb.extra.clone() }
}

fn apply(orb: &mut OrbState, view: Orb) {
    orb.value = view.value;
    orb.count = view.count;
    orb.age = view.age;
    orb.extra = view.extra;
}

/// `readAdditionalSaveData`, after vanilla's fields.
pub(in crate::game) fn orb_loaded(orb: &mut OrbState, saved: &Compound) {
    let Some(rules) = host::content::orb_rules() else {
        return;
    };
    let mut changed = view(orb);
    if rules.call(|rules| rules.load(&mut changed, saved)).is_some() {
        apply(orb, changed);
    }
}

/// What the rules save on the orb, after vanilla's fields: the key and the data.
pub(in crate::game) fn orb_saved(orb: &OrbState) -> Option<(&'static str, Tag)> {
    let extra = orb.extra.clone()?;
    let key = host::content::orb_rules()?.call(|rules| rules.saved_key())?;
    Some((key, extra.into_java_order()))
}

/// The instance `canMerge`: whether `this`, scanning, takes in `other`, an orb still in the world.
pub(in crate::game) fn orb_can_merge(this: &OrbState, other: &OrbState, vanilla: bool) -> bool {
    host::content::orb_rules().and_then(|rules| rules.call(|rules| rules.can_merge(&view(this), &view(other), vanilla))).unwrap_or(vanilla)
}

/// `merge`: `this` takes in `other`. `false` when no rules apply, for the game's own merge.
pub(in crate::game) fn orb_merge(this: &mut OrbState, other: &OrbState) -> bool {
    let Some(rules) = host::content::orb_rules() else {
        return false;
    };
    let mut merged = view(this);
    if rules.call(|rules| rules.merge(&mut merged, &view(other))).is_none() {
        return false;
    }
    apply(this, merged);
    true
}

/// The static `canMerge`: whether a new orb of `value` joins `existing`, an orb still in the world.
pub(in crate::game) fn orb_can_join(existing: &OrbState, value: i32, vanilla: bool) -> bool {
    host::content::orb_rules().and_then(|rules| rules.call(|rules| rules.can_join(&view(existing), value, vanilla))).unwrap_or(vanilla)
}

/// `tryMergeToExisting` found `existing`. `false` when no rules apply, for the game's own.
pub(in crate::game) fn orb_join(existing: &mut OrbState, value: i32) -> bool {
    let Some(rules) = host::content::orb_rules() else {
        return false;
    };
    let mut joined = view(existing);
    if rules.call(|rules| rules.join(&mut joined, value)).is_none() {
        return false;
    }
    apply(existing, joined);
    true
}

/// `playerTouch`: the values to take at once, or `None` for the game's own pickup.
pub(in crate::game) fn orb_take(orb: &mut OrbState) -> Option<Vec<i32>> {
    let rules = host::content::orb_rules()?;
    let mut taken = view(orb);
    let values = rules.call(|rules| rules.take(&mut taken)).flatten()?;
    apply(orb, taken);
    Some(values)
}
