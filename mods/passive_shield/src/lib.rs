//! Passive Shield 4.1 (`passiveshield`) by Serilum, its server side rewritten for Calcite: a shield in either hand takes
//! part of the damage its player would, raised or not.
//!
//! The original hooks Collective's `ON_LIVING_DAMAGE_CALC`, which runs in `Player.actuallyHurt` once armour, Resistance
//! and Protection are counted and before absorption hearts (`ServerEvent.onEntityDamageTaken`). So, as there:
//! - every kind of damage is reduced, falls and starvation included, and what gets past a raised shield too,
//! - a hit of 3 or more, as counted there, wears the shield by the part it takes, unless the shield is raised or the
//!   damage bypasses shields.
//!
//! Its settings are the original's, in `config/serilum/passiveshield.json` (see [`settings`]). Hiding the shield is the
//! client's half of the mod. Of Collective, the library the original needs, only this mod's settings file is here: not
//! its list of disabled mods (`config/serilum/collective.json`), its config commands or its update check.

pub mod settings;

use std::path::PathBuf;

use calcite_mod_api::{DamageAnswer, Hand, HeldItem, LogLevel, Mod, PlayerDamage, Registrar, config};

pub use settings::Settings;

/// `ConventionalItemTags.SHIELD_TOOLS`.
const SHIELDS: &str = "c:tools/shield";
const BYPASSES_SHIELD: &str = "minecraft:bypasses_shield";
/// `Util.damageShield`: hits below this leave the shield alone.
const WEARING_HIT: f32 = 3.0;

pub struct PassiveShield {
    /// The settings file, or `None` to use `settings` as they are.
    path: Option<PathBuf>,
    settings: Settings,
}

impl Default for PassiveShield {
    fn default() -> PassiveShield {
        PassiveShield { path: Some(config::path(settings::FILE)), settings: Settings::default() }
    }
}

impl PassiveShield {
    /// The mod with these settings, without a file.
    pub fn with(settings: Settings) -> PassiveShield {
        PassiveShield { path: None, settings }
    }
}

/// `ToolFunctionsHelper.isShield`.
fn is_shield(item: &HeldItem<'_>) -> bool {
    item.blocks_attacks || item.is_in(SHIELDS)
}

/// `Util.getShieldHand`: the off hand first.
fn shield_hand(damage: &PlayerDamage<'_>) -> Option<Hand> {
    if is_shield(&damage.off_hand) {
        Some(Hand::Off)
    } else {
        is_shield(&damage.main_hand).then_some(Hand::Main)
    }
}

/// `ServerEvent.onEntityDamageTaken`.
pub fn shielded(settings: &Settings, damage: &PlayerDamage<'_>) -> DamageAnswer {
    let Some(hand) = shield_hand(damage) else {
        return DamageAnswer { amount: damage.amount, wear: None };
    };
    let taken = f64::from(damage.amount) * (1.0 - settings.damage_negated);
    let wears = settings.takes_durability && !damage.blocking && !damage.source_is(BYPASSES_SHIELD) && damage.amount >= WEARING_HIT;
    let wear = wears.then(|| (hand, (f64::from(damage.amount) * settings.damage_negated).ceil() as i32));
    DamageAnswer { amount: taken as f32, wear }
}

impl Mod for PassiveShield {
    fn id(&self) -> &'static str {
        "passiveshield"
    }

    fn init(&mut self, registrar: &mut Registrar<PassiveShield>) {
        if let Some(path) = &self.path {
            let (settings, problem) = settings::load(path);
            self.settings = settings;
            if let Some(problem) = problem {
                registrar.log(LogLevel::Warn, problem);
            }
        }
        if !self.settings.enabled {
            return;
        }
        let settings = self.settings.clone();
        registrar.player_damage(move |damage| shielded(&settings, damage));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIELD: &str = "minecraft:shield";

    fn hit(settings: &Settings, amount: f32, (main, off): (&str, &str), (blocking, bypasses): (bool, bool)) -> DamageAnswer {
        let tagged = |_: &str| false;
        let source = |tag: &str| bypasses && tag == BYPASSES_SHIELD;
        let hands = (HeldItem::new(main, main == SHIELD, &tagged), HeldItem::new(off, off == SHIELD, &tagged));
        shielded(settings, &PlayerDamage::new(1, amount, blocking, hands, &source))
    }

    const AIR: &str = "minecraft:air";
    const LOWERED: (bool, bool) = (false, false);

    #[test]
    fn without_a_shield_nothing_changes() {
        assert_eq!(hit(&Settings::default(), 7.5, (AIR, "minecraft:torch"), LOWERED), DamageAnswer { amount: 7.5, wear: None });
    }

    #[test]
    fn a_shield_takes_a_third_and_wears_by_it() {
        let expected = (9.0f64 * (1.0 - 0.3333)) as f32;
        assert_eq!(hit(&Settings::default(), 9.0, (AIR, SHIELD), LOWERED), DamageAnswer { amount: expected, wear: Some((Hand::Off, 3)) });
        assert_eq!(hit(&Settings::default(), 9.0, (SHIELD, AIR), LOWERED).wear, Some((Hand::Main, 3)));
        assert_eq!(hit(&Settings::default(), 9.0, (SHIELD, SHIELD), LOWERED).wear, Some((Hand::Off, 3)));
    }

    #[test]
    fn wear_starts_at_three() {
        assert_eq!(hit(&Settings::default(), 2.9, (AIR, SHIELD), LOWERED).wear, None);
        assert_eq!(hit(&Settings::default(), 3.0, (AIR, SHIELD), LOWERED).wear, Some((Hand::Off, 1)));
    }

    #[test]
    fn a_raised_or_bypassed_shield_reduces_without_wear() {
        for state in [(true, false), (false, true)] {
            let answer = hit(&Settings::default(), 9.0, (AIR, SHIELD), state);
            assert!(answer.amount < 9.0);
            assert_eq!(answer.wear, None);
        }
    }

    #[test]
    fn settings_apply() {
        let all = Settings { damage_negated: 1.0, ..Settings::default() };
        assert_eq!(hit(&all, 9.0, (AIR, SHIELD), LOWERED), DamageAnswer { amount: 0.0, wear: Some((Hand::Off, 9)) });
        let sturdy = Settings { takes_durability: false, ..Settings::default() };
        assert_eq!(hit(&sturdy, 9.0, (AIR, SHIELD), LOWERED).wear, None);
    }

    #[test]
    fn a_tagged_item_is_a_shield() {
        let tagged = |tag: &str| tag == SHIELDS;
        assert!(is_shield(&HeldItem::new("other:buckler", false, &tagged)));
    }
}
