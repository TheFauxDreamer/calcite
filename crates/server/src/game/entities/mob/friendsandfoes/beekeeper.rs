//! Friends & Foes' beekeeper villager: `FriendsAndFoesVillagerProfessions`, `VillagerTaskListProviderMixin` and
//! `BeekeeperWorkTask`. The profession, its job sites (beehives, which `PointOfInterestTypesMixin` gives one worker each),
//! trades and work sound come with the extracted data; what is code is here.

use std::sync::LazyLock;

use calcite_data::professions;

const BEEKEEPER: &str = "friendsandfoes:beekeeper";
const GIFT: &str = "friendsandfoes:gameplay/hero_of_the_village/beekeeper_gift";

fn beekeeper() -> Option<u32> {
    static ID: LazyLock<Option<u32>> = LazyLock::new(|| professions().iter().position(|profession| profession.name == BEEKEEPER).map(|id| id as u32));
    *ID
}

fn enabled() -> bool {
    crate::modded::friendsandfoes::config::config().enable_beekeeper_villager_profession
}

/// The beekeeper's work at its hive, `BeekeeperWorkTask`, where the config has the profession.
pub fn works_hives(profession: u32) -> bool {
    crate::modded::friendsandfoes::present() && beekeeper() == Some(profession) && enabled()
}

/// The profession's job-site predicates refuse every site where the config turns the beekeeper off.
pub fn job_sites_closed(profession: u32) -> bool {
    crate::modded::friendsandfoes::present() && beekeeper() == Some(profession) && !enabled()
}

/// `registerGifts`: a hero of the village gets the beekeeper's gift, whatever the config.
pub fn gift_table(profession: &str) -> Option<String> {
    (crate::modded::friendsandfoes::present() && profession == BEEKEEPER).then(|| GIFT.to_owned())
}
