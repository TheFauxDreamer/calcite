//! What mods add to vanilla's DataFixers with mixins. The server switches on the mods its build has, before the first
//! upgrade: the schemas and the fixes are put together once, on first use.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fix::{Cx, FixFn, has_id};
use crate::fixes::shared::{namespaced_renamer, rename_blocks, rename_items};
use crate::layout::Ty;
use crate::tag::{number_bool, number_int, set, string};

/// The mods whose data fixes the server can switch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mod {
    /// Friends & Foes: `V1460Mixin` and `DataFixersMixin`.
    FriendsAndFoes,
}

static ENABLED: OnceLock<Vec<Mod>> = OnceLock::new();
/// Set once the schemas or the fixes are put together: switching mods on after that would change nothing.
pub(crate) static ASSEMBLED: AtomicBool = AtomicBool::new(false);

/// Switches on the fixes of these mods. Call it once, before anything is upgraded; `false` if it came too late or
/// twice.
pub fn enable(mods: Vec<Mod>) -> bool {
    !ASSEMBLED.load(Ordering::SeqCst) && ENABLED.set(mods).is_ok()
}

fn enabled(wanted: Mod) -> bool {
    ENABLED.get().is_some_and(|mods| mods.contains(&wanted))
}

/// The schema `V1460Mixin` adds to: version 1460.
pub(crate) const MOB_SCHEMA: u32 = 14600;
/// The vanilla mob whose layout `registerMob` gives every one of them.
const PLAIN_MOB: &str = "minecraft:cow";

/// `V1460Mixin.registerModdedEntities`: entity ids registered as plain mobs in schema 1460, after vanilla's, so the
/// fixes for every entity (attributes, equipment, names) reach them.
pub(crate) fn mob_ids() -> &'static [&'static str] {
    if enabled(Mod::FriendsAndFoes) { &FRIENDS_AND_FOES_MOBS } else { &[] }
}

pub(crate) fn plain_mob() -> &'static str {
    PLAIN_MOB
}

const FRIENDS_AND_FOES_MOBS: [&str; 13] = [
    "friendsandfoes:copper_golem",
    "friendsandfoes:barnacle",
    "friendsandfoes:crab",
    "friendsandfoes:glare",
    "friendsandfoes:iceologer",
    "friendsandfoes:illusioner",
    "friendsandfoes:ice_chunk",
    "friendsandfoes:mauler",
    "friendsandfoes:moobloom",
    "friendsandfoes:penguin",
    "friendsandfoes:rascal",
    "friendsandfoes:tuff_golem",
    "friendsandfoes:wildfire",
];

/// `DataFixersMixin.addCopperAgeVersionFixes`: F&F's lightning rods became vanilla's in 1.21.9.
const LIGHTNING_RODS: [(&str, &str); 7] = [
    ("friendsandfoes:exposed_lightning_rod", "minecraft:exposed_lightning_rod"),
    ("friendsandfoes:weathered_lightning_rod", "minecraft:weathered_lightning_rod"),
    ("friendsandfoes:oxidized_lightning_rod", "minecraft:oxidized_lightning_rod"),
    ("friendsandfoes:waxed_lightning_rod", "minecraft:waxed_lightning_rod"),
    ("friendsandfoes:waxed_exposed_lightning_rod", "minecraft:waxed_exposed_lightning_rod"),
    ("friendsandfoes:waxed_weathered_lightning_rod", "minecraft:waxed_weathered_lightning_rod"),
    ("friendsandfoes:waxed_oxidized_lightning_rod", "minecraft:waxed_oxidized_lightning_rod"),
];

/// The fixes mods add, pushed before vanilla's so that, the list being sorted by version and nothing else, they run
/// first among those of their version: `DataFixersMixin` adds its three right after `addSchema(4544, …)`, before
/// vanilla's fixes for 4544.
pub(crate) fn register(out: &mut Vec<(u32, FixFn)>) {
    if enabled(Mod::FriendsAndFoes) {
        out.push((45440, copper_golem));
        out.push((45440, |cx| rename_blocks(cx, namespaced_renamer(&LIGHTNING_RODS))));
        out.push((45440, |cx| rename_items(cx, namespaced_renamer(&LIGHTNING_RODS))));
    }
}

/// `CopperGolemFix`: F&F's copper golem becomes vanilla's, its oxidation level a weather state, and a waxed one never
/// weathers.
fn copper_golem(cx: &mut Cx) {
    cx.each(Ty::Entity, |entity| {
        if !has_id(entity, "friendsandfoes:copper_golem") {
            return;
        }
        let state = match number_int(crate::tag::get(entity, "OxidationLevel"), 0) {
            1 => "exposed",
            2 => "weathered",
            3 => "oxidized",
            _ => "unaffected",
        };
        let waxed = number_bool(crate::tag::get(entity, "IsWaxed"), false);
        set(entity, "next_weather_age", calcite_nbt::Tag::Int(if waxed { -2 } else { -1 }));
        set(entity, "weather_state", string(state));
        set(entity, "id", string("minecraft:copper_golem"));
    });
}
