//! Friends & Foes' settings, `config/friendsandfoes.json` (`FriendsAndFoesConfig`, `FriendsAndFoesConfigSerializer`):
//! read once at startup over the defaults, then written back with every field, as Gson pretty-prints the class.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

const FILE: &str = "config/friendsandfoes.json";

static CONFIG: OnceLock<Config> = OnceLock::new();

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub enable_beekeeper_villager_profession: bool,
    pub generate_beekeeper_area_structure_in_villages: bool,
    pub beekeeper_area_structure_weight: i32,
    pub enable_barnacle: bool,
    pub enable_barnacle_spawn: bool,
    pub barnacle_spawn_weight: i32,
    pub barnacle_spawn_min_group_size: i32,
    pub barnacle_spawn_max_group_size: i32,
    pub enable_crab: bool,
    pub enable_crab_spawn: bool,
    pub crab_spawn_weight: i32,
    pub crab_spawn_min_group_size: i32,
    pub crab_spawn_max_group_size: i32,
    pub crab_potion_of_reaching_duration: i32,
    pub reaching_status_effect_modifier: i32,
    pub enable_glare: bool,
    pub enable_glare_spawn: bool,
    pub enable_glare_griefing: bool,
    pub glare_spawn_weight: i32,
    pub glare_spawn_min_group_size: i32,
    pub glare_spawn_max_group_size: i32,
    pub enable_iceologer: bool,
    pub enable_iceologer_spawn: bool,
    pub enable_iceologer_in_raids: bool,
    pub flee_away_from_iron_golems: bool,
    pub generate_iceologer_cabin_structure: bool,
    pub enable_illusioner: bool,
    pub enable_illusioner_spawn: bool,
    pub enable_illusioner_in_raids: bool,
    pub replace_vanilla_illusioner: bool,
    pub use_vanilla_illusioner_texture: bool,
    pub generate_illusioner_shack_structure: bool,
    pub generate_illusioner_training_grounds_structure: bool,
    pub illusioner_max_illusions_count: i32,
    pub illusioner_illusion_lifetime_ticks: i32,
    pub illusioner_invisibility_ticks: i32,
    pub enable_mauler: bool,
    pub enable_mauler_spawn: bool,
    pub enable_mauler_spawn_in_desert: bool,
    pub mauler_desert_spawn_weight: i32,
    pub mauler_desert_spawn_min_group_size: i32,
    pub mauler_desert_spawn_max_group_size: i32,
    pub enable_mauler_spawn_in_badlands: bool,
    pub mauler_badlands_spawn_weight: i32,
    pub mauler_badlands_spawn_min_group_size: i32,
    pub mauler_badlands_spawn_max_group_size: i32,
    pub enable_mauler_spawn_in_savanna: bool,
    pub mauler_savanna_spawn_weight: i32,
    pub mauler_savanna_spawn_min_group_size: i32,
    pub mauler_savanna_spawn_max_group_size: i32,
    pub enable_moobloom: bool,
    pub enable_moobloom_spawn: bool,
    pub moobloom_spawn_weight: i32,
    pub moobloom_spawn_min_group_size: i32,
    pub moobloom_spawn_max_group_size: i32,
    pub enable_penguin: bool,
    pub enable_penguin_spawn: bool,
    pub penguin_spawn_weight: i32,
    pub penguin_spawn_min_group_size: i32,
    pub penguin_spawn_max_group_size: i32,
    pub penguins_glide_status_effect_modifier: f32,
    pub penguin_potion_of_gliding_duration: i32,
    pub enable_rascal: bool,
    pub enable_rascal_spawn: bool,
    pub rascal_spawn_weight: i32,
    pub rascal_spawn_min_group_size: i32,
    pub rascal_spawn_max_group_size: i32,
    pub rascal_give_reward_in_bundle: bool,
    pub enable_tuff_golem: bool,
    pub generate_tuff_golem_in_stronghold: bool,
    pub enable_wildfire: bool,
    pub generate_citadel_structure: bool,
    pub enable_zombie_horse_trap: bool,
    pub enable_acacia_beehive: bool,
    pub enable_bamboo_beehive: bool,
    pub enable_birch_beehive: bool,
    pub enable_cherry_beehive: bool,
    pub enable_crimson_beehive: bool,
    pub enable_dark_oak_beehive: bool,
    pub enable_jungle_beehive: bool,
    pub enable_mangrove_beehive: bool,
    pub enable_spruce_beehive: bool,
    pub enable_pale_oak_beehive: bool,
    pub enable_poplar_beehive: bool,
    pub enable_warped_beehive: bool,
    pub enable_copper_buttons: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            enable_beekeeper_villager_profession: true,
            generate_beekeeper_area_structure_in_villages: true,
            beekeeper_area_structure_weight: 2,
            enable_barnacle: true,
            enable_barnacle_spawn: true,
            barnacle_spawn_weight: 4,
            barnacle_spawn_min_group_size: 1,
            barnacle_spawn_max_group_size: 1,
            enable_crab: true,
            enable_crab_spawn: true,
            crab_spawn_weight: 14,
            crab_spawn_min_group_size: 2,
            crab_spawn_max_group_size: 4,
            crab_potion_of_reaching_duration: 180,
            reaching_status_effect_modifier: 1,
            enable_glare: true,
            enable_glare_spawn: true,
            enable_glare_griefing: true,
            glare_spawn_weight: 4,
            glare_spawn_min_group_size: 1,
            glare_spawn_max_group_size: 1,
            enable_iceologer: true,
            enable_iceologer_spawn: true,
            enable_iceologer_in_raids: true,
            flee_away_from_iron_golems: true,
            generate_iceologer_cabin_structure: true,
            enable_illusioner: true,
            enable_illusioner_spawn: true,
            enable_illusioner_in_raids: true,
            replace_vanilla_illusioner: true,
            use_vanilla_illusioner_texture: false,
            generate_illusioner_shack_structure: true,
            generate_illusioner_training_grounds_structure: true,
            illusioner_max_illusions_count: 9,
            illusioner_illusion_lifetime_ticks: 600,
            illusioner_invisibility_ticks: 60,
            enable_mauler: true,
            enable_mauler_spawn: true,
            enable_mauler_spawn_in_desert: true,
            mauler_desert_spawn_weight: 8,
            mauler_desert_spawn_min_group_size: 1,
            mauler_desert_spawn_max_group_size: 1,
            enable_mauler_spawn_in_badlands: true,
            mauler_badlands_spawn_weight: 16,
            mauler_badlands_spawn_min_group_size: 1,
            mauler_badlands_spawn_max_group_size: 1,
            enable_mauler_spawn_in_savanna: true,
            mauler_savanna_spawn_weight: 32,
            mauler_savanna_spawn_min_group_size: 1,
            mauler_savanna_spawn_max_group_size: 1,
            enable_moobloom: true,
            enable_moobloom_spawn: true,
            moobloom_spawn_weight: 4,
            moobloom_spawn_min_group_size: 2,
            moobloom_spawn_max_group_size: 4,
            enable_penguin: true,
            enable_penguin_spawn: true,
            penguin_spawn_weight: 4,
            penguin_spawn_min_group_size: 4,
            penguin_spawn_max_group_size: 8,
            penguins_glide_status_effect_modifier: 0.5,
            penguin_potion_of_gliding_duration: 180,
            enable_rascal: true,
            enable_rascal_spawn: true,
            rascal_spawn_weight: 4,
            rascal_spawn_min_group_size: 1,
            rascal_spawn_max_group_size: 1,
            rascal_give_reward_in_bundle: true,
            enable_tuff_golem: true,
            generate_tuff_golem_in_stronghold: true,
            enable_wildfire: true,
            generate_citadel_structure: true,
            enable_zombie_horse_trap: true,
            enable_acacia_beehive: true,
            enable_bamboo_beehive: true,
            enable_birch_beehive: true,
            enable_cherry_beehive: true,
            enable_crimson_beehive: true,
            enable_dark_oak_beehive: true,
            enable_jungle_beehive: true,
            enable_mangrove_beehive: true,
            enable_spruce_beehive: true,
            enable_pale_oak_beehive: true,
            enable_poplar_beehive: true,
            enable_warped_beehive: true,
            enable_copper_buttons: true,
        }
    }
}

/// Each field's JSON name, in declaration order.
const NAMES: [&str; 86] = [
    "enableBeekeeperVillagerProfession",
    "generateBeekeeperAreaStructureInVillages",
    "beekeeperAreaStructureWeight",
    "enableBarnacle",
    "enableBarnacleSpawn",
    "barnacleSpawnWeight",
    "barnacleSpawnMinGroupSize",
    "barnacleSpawnMaxGroupSize",
    "enableCrab",
    "enableCrabSpawn",
    "crabSpawnWeight",
    "crabSpawnMinGroupSize",
    "crabSpawnMaxGroupSize",
    "crabPotionOfReachingDuration",
    "reachingStatusEffectModifier",
    "enableGlare",
    "enableGlareSpawn",
    "enableGlareGriefing",
    "glareSpawnWeight",
    "glareSpawnMinGroupSize",
    "glareSpawnMaxGroupSize",
    "enableIceologer",
    "enableIceologerSpawn",
    "enableIceologerInRaids",
    "fleeAwayFromIronGolems",
    "generateIceologerCabinStructure",
    "enableIllusioner",
    "enableIllusionerSpawn",
    "enableIllusionerInRaids",
    "replaceVanillaIllusioner",
    "useVanillaIllusionerTexture",
    "generateIllusionerShackStructure",
    "generateIllusionerTrainingGroundsStructure",
    "illusionerMaxIllusionsCount",
    "illusionerIllusionLifetimeTicks",
    "illusionerInvisibilityTicks",
    "enableMauler",
    "enableMaulerSpawn",
    "enableMaulerSpawnInDesert",
    "maulerDesertSpawnWeight",
    "maulerDesertSpawnMinGroupSize",
    "maulerDesertSpawnMaxGroupSize",
    "enableMaulerSpawnInBadlands",
    "maulerBadlandsSpawnWeight",
    "maulerBadlandsSpawnMinGroupSize",
    "maulerBadlandsSpawnMaxGroupSize",
    "enableMaulerSpawnInSavanna",
    "maulerSavannaSpawnWeight",
    "maulerSavannaSpawnMinGroupSize",
    "maulerSavannaSpawnMaxGroupSize",
    "enableMoobloom",
    "enableMoobloomSpawn",
    "moobloomSpawnWeight",
    "moobloomSpawnMinGroupSize",
    "moobloomSpawnMaxGroupSize",
    "enablePenguin",
    "enablePenguinSpawn",
    "penguinSpawnWeight",
    "penguinSpawnMinGroupSize",
    "penguinSpawnMaxGroupSize",
    "penguinsGlideStatusEffectModifier",
    "penguinPotionOfGlidingDuration",
    "enableRascal",
    "enableRascalSpawn",
    "rascalSpawnWeight",
    "rascalSpawnMinGroupSize",
    "rascalSpawnMaxGroupSize",
    "rascalGiveRewardInBundle",
    "enableTuffGolem",
    "generateTuffGolemInStronghold",
    "enableWildfire",
    "generateCitadelStructure",
    "enableZombieHorseTrap",
    "enableAcaciaBeehive",
    "enableBambooBeehive",
    "enableBirchBeehive",
    "enableCherryBeehive",
    "enableCrimsonBeehive",
    "enableDarkOakBeehive",
    "enableJungleBeehive",
    "enableMangroveBeehive",
    "enableSpruceBeehive",
    "enablePaleOakBeehive",
    "enablePoplarBeehive",
    "enableWarpedBeehive",
    "enableCopperButtons",
];

impl Config {
    /// `GSON.fromJson` over the defaults: fields the file has replace them, the rest keep them.
    fn read(text: &str) -> Result<Config, String> {
        let json: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let Value::Object(members) = json else {
            return Err("the settings are not a JSON object".to_owned());
        };
        let mut config = Config::default();
        for (name, value) in members {
            match name.as_str() {
                "enableBeekeeperVillagerProfession" => config.enable_beekeeper_villager_profession = boolean(&value)?,
                "generateBeekeeperAreaStructureInVillages" => config.generate_beekeeper_area_structure_in_villages = boolean(&value)?,
                "beekeeperAreaStructureWeight" => config.beekeeper_area_structure_weight = int(&value)?,
                "enableBarnacle" => config.enable_barnacle = boolean(&value)?,
                "enableBarnacleSpawn" => config.enable_barnacle_spawn = boolean(&value)?,
                "barnacleSpawnWeight" => config.barnacle_spawn_weight = int(&value)?,
                "barnacleSpawnMinGroupSize" => config.barnacle_spawn_min_group_size = int(&value)?,
                "barnacleSpawnMaxGroupSize" => config.barnacle_spawn_max_group_size = int(&value)?,
                "enableCrab" => config.enable_crab = boolean(&value)?,
                "enableCrabSpawn" => config.enable_crab_spawn = boolean(&value)?,
                "crabSpawnWeight" => config.crab_spawn_weight = int(&value)?,
                "crabSpawnMinGroupSize" => config.crab_spawn_min_group_size = int(&value)?,
                "crabSpawnMaxGroupSize" => config.crab_spawn_max_group_size = int(&value)?,
                "crabPotionOfReachingDuration" => config.crab_potion_of_reaching_duration = int(&value)?,
                "reachingStatusEffectModifier" => config.reaching_status_effect_modifier = int(&value)?,
                "enableGlare" => config.enable_glare = boolean(&value)?,
                "enableGlareSpawn" => config.enable_glare_spawn = boolean(&value)?,
                "enableGlareGriefing" => config.enable_glare_griefing = boolean(&value)?,
                "glareSpawnWeight" => config.glare_spawn_weight = int(&value)?,
                "glareSpawnMinGroupSize" => config.glare_spawn_min_group_size = int(&value)?,
                "glareSpawnMaxGroupSize" => config.glare_spawn_max_group_size = int(&value)?,
                "enableIceologer" => config.enable_iceologer = boolean(&value)?,
                "enableIceologerSpawn" => config.enable_iceologer_spawn = boolean(&value)?,
                "enableIceologerInRaids" => config.enable_iceologer_in_raids = boolean(&value)?,
                "fleeAwayFromIronGolems" => config.flee_away_from_iron_golems = boolean(&value)?,
                "generateIceologerCabinStructure" => config.generate_iceologer_cabin_structure = boolean(&value)?,
                "enableIllusioner" => config.enable_illusioner = boolean(&value)?,
                "enableIllusionerSpawn" => config.enable_illusioner_spawn = boolean(&value)?,
                "enableIllusionerInRaids" => config.enable_illusioner_in_raids = boolean(&value)?,
                "replaceVanillaIllusioner" => config.replace_vanilla_illusioner = boolean(&value)?,
                "useVanillaIllusionerTexture" => config.use_vanilla_illusioner_texture = boolean(&value)?,
                "generateIllusionerShackStructure" => config.generate_illusioner_shack_structure = boolean(&value)?,
                "generateIllusionerTrainingGroundsStructure" => config.generate_illusioner_training_grounds_structure = boolean(&value)?,
                "illusionerMaxIllusionsCount" => config.illusioner_max_illusions_count = int(&value)?,
                "illusionerIllusionLifetimeTicks" => config.illusioner_illusion_lifetime_ticks = int(&value)?,
                "illusionerInvisibilityTicks" => config.illusioner_invisibility_ticks = int(&value)?,
                "enableMauler" => config.enable_mauler = boolean(&value)?,
                "enableMaulerSpawn" => config.enable_mauler_spawn = boolean(&value)?,
                "enableMaulerSpawnInDesert" => config.enable_mauler_spawn_in_desert = boolean(&value)?,
                "maulerDesertSpawnWeight" => config.mauler_desert_spawn_weight = int(&value)?,
                "maulerDesertSpawnMinGroupSize" => config.mauler_desert_spawn_min_group_size = int(&value)?,
                "maulerDesertSpawnMaxGroupSize" => config.mauler_desert_spawn_max_group_size = int(&value)?,
                "enableMaulerSpawnInBadlands" => config.enable_mauler_spawn_in_badlands = boolean(&value)?,
                "maulerBadlandsSpawnWeight" => config.mauler_badlands_spawn_weight = int(&value)?,
                "maulerBadlandsSpawnMinGroupSize" => config.mauler_badlands_spawn_min_group_size = int(&value)?,
                "maulerBadlandsSpawnMaxGroupSize" => config.mauler_badlands_spawn_max_group_size = int(&value)?,
                "enableMaulerSpawnInSavanna" => config.enable_mauler_spawn_in_savanna = boolean(&value)?,
                "maulerSavannaSpawnWeight" => config.mauler_savanna_spawn_weight = int(&value)?,
                "maulerSavannaSpawnMinGroupSize" => config.mauler_savanna_spawn_min_group_size = int(&value)?,
                "maulerSavannaSpawnMaxGroupSize" => config.mauler_savanna_spawn_max_group_size = int(&value)?,
                "enableMoobloom" => config.enable_moobloom = boolean(&value)?,
                "enableMoobloomSpawn" => config.enable_moobloom_spawn = boolean(&value)?,
                "moobloomSpawnWeight" => config.moobloom_spawn_weight = int(&value)?,
                "moobloomSpawnMinGroupSize" => config.moobloom_spawn_min_group_size = int(&value)?,
                "moobloomSpawnMaxGroupSize" => config.moobloom_spawn_max_group_size = int(&value)?,
                "enablePenguin" => config.enable_penguin = boolean(&value)?,
                "enablePenguinSpawn" => config.enable_penguin_spawn = boolean(&value)?,
                "penguinSpawnWeight" => config.penguin_spawn_weight = int(&value)?,
                "penguinSpawnMinGroupSize" => config.penguin_spawn_min_group_size = int(&value)?,
                "penguinSpawnMaxGroupSize" => config.penguin_spawn_max_group_size = int(&value)?,
                "penguinsGlideStatusEffectModifier" => config.penguins_glide_status_effect_modifier = float(&value)?,
                "penguinPotionOfGlidingDuration" => config.penguin_potion_of_gliding_duration = int(&value)?,
                "enableRascal" => config.enable_rascal = boolean(&value)?,
                "enableRascalSpawn" => config.enable_rascal_spawn = boolean(&value)?,
                "rascalSpawnWeight" => config.rascal_spawn_weight = int(&value)?,
                "rascalSpawnMinGroupSize" => config.rascal_spawn_min_group_size = int(&value)?,
                "rascalSpawnMaxGroupSize" => config.rascal_spawn_max_group_size = int(&value)?,
                "rascalGiveRewardInBundle" => config.rascal_give_reward_in_bundle = boolean(&value)?,
                "enableTuffGolem" => config.enable_tuff_golem = boolean(&value)?,
                "generateTuffGolemInStronghold" => config.generate_tuff_golem_in_stronghold = boolean(&value)?,
                "enableWildfire" => config.enable_wildfire = boolean(&value)?,
                "generateCitadelStructure" => config.generate_citadel_structure = boolean(&value)?,
                "enableZombieHorseTrap" => config.enable_zombie_horse_trap = boolean(&value)?,
                "enableAcaciaBeehive" => config.enable_acacia_beehive = boolean(&value)?,
                "enableBambooBeehive" => config.enable_bamboo_beehive = boolean(&value)?,
                "enableBirchBeehive" => config.enable_birch_beehive = boolean(&value)?,
                "enableCherryBeehive" => config.enable_cherry_beehive = boolean(&value)?,
                "enableCrimsonBeehive" => config.enable_crimson_beehive = boolean(&value)?,
                "enableDarkOakBeehive" => config.enable_dark_oak_beehive = boolean(&value)?,
                "enableJungleBeehive" => config.enable_jungle_beehive = boolean(&value)?,
                "enableMangroveBeehive" => config.enable_mangrove_beehive = boolean(&value)?,
                "enableSpruceBeehive" => config.enable_spruce_beehive = boolean(&value)?,
                "enablePaleOakBeehive" => config.enable_pale_oak_beehive = boolean(&value)?,
                "enablePoplarBeehive" => config.enable_poplar_beehive = boolean(&value)?,
                "enableWarpedBeehive" => config.enable_warped_beehive = boolean(&value)?,
                "enableCopperButtons" => config.enable_copper_buttons = boolean(&value)?,
                _ => {}
            }
        }
        Ok(config)
    }

    /// `GSON.toJson` with pretty printing: two-space indents, no newline at the end.
    fn written(&self) -> String {
        let values: Vec<String> = vec![
            self.enable_beekeeper_villager_profession.to_string(),
            self.generate_beekeeper_area_structure_in_villages.to_string(),
            self.beekeeper_area_structure_weight.to_string(),
            self.enable_barnacle.to_string(),
            self.enable_barnacle_spawn.to_string(),
            self.barnacle_spawn_weight.to_string(),
            self.barnacle_spawn_min_group_size.to_string(),
            self.barnacle_spawn_max_group_size.to_string(),
            self.enable_crab.to_string(),
            self.enable_crab_spawn.to_string(),
            self.crab_spawn_weight.to_string(),
            self.crab_spawn_min_group_size.to_string(),
            self.crab_spawn_max_group_size.to_string(),
            self.crab_potion_of_reaching_duration.to_string(),
            self.reaching_status_effect_modifier.to_string(),
            self.enable_glare.to_string(),
            self.enable_glare_spawn.to_string(),
            self.enable_glare_griefing.to_string(),
            self.glare_spawn_weight.to_string(),
            self.glare_spawn_min_group_size.to_string(),
            self.glare_spawn_max_group_size.to_string(),
            self.enable_iceologer.to_string(),
            self.enable_iceologer_spawn.to_string(),
            self.enable_iceologer_in_raids.to_string(),
            self.flee_away_from_iron_golems.to_string(),
            self.generate_iceologer_cabin_structure.to_string(),
            self.enable_illusioner.to_string(),
            self.enable_illusioner_spawn.to_string(),
            self.enable_illusioner_in_raids.to_string(),
            self.replace_vanilla_illusioner.to_string(),
            self.use_vanilla_illusioner_texture.to_string(),
            self.generate_illusioner_shack_structure.to_string(),
            self.generate_illusioner_training_grounds_structure.to_string(),
            self.illusioner_max_illusions_count.to_string(),
            self.illusioner_illusion_lifetime_ticks.to_string(),
            self.illusioner_invisibility_ticks.to_string(),
            self.enable_mauler.to_string(),
            self.enable_mauler_spawn.to_string(),
            self.enable_mauler_spawn_in_desert.to_string(),
            self.mauler_desert_spawn_weight.to_string(),
            self.mauler_desert_spawn_min_group_size.to_string(),
            self.mauler_desert_spawn_max_group_size.to_string(),
            self.enable_mauler_spawn_in_badlands.to_string(),
            self.mauler_badlands_spawn_weight.to_string(),
            self.mauler_badlands_spawn_min_group_size.to_string(),
            self.mauler_badlands_spawn_max_group_size.to_string(),
            self.enable_mauler_spawn_in_savanna.to_string(),
            self.mauler_savanna_spawn_weight.to_string(),
            self.mauler_savanna_spawn_min_group_size.to_string(),
            self.mauler_savanna_spawn_max_group_size.to_string(),
            self.enable_moobloom.to_string(),
            self.enable_moobloom_spawn.to_string(),
            self.moobloom_spawn_weight.to_string(),
            self.moobloom_spawn_min_group_size.to_string(),
            self.moobloom_spawn_max_group_size.to_string(),
            self.enable_penguin.to_string(),
            self.enable_penguin_spawn.to_string(),
            self.penguin_spawn_weight.to_string(),
            self.penguin_spawn_min_group_size.to_string(),
            self.penguin_spawn_max_group_size.to_string(),
            calcite_java::float_to_string(self.penguins_glide_status_effect_modifier),
            self.penguin_potion_of_gliding_duration.to_string(),
            self.enable_rascal.to_string(),
            self.enable_rascal_spawn.to_string(),
            self.rascal_spawn_weight.to_string(),
            self.rascal_spawn_min_group_size.to_string(),
            self.rascal_spawn_max_group_size.to_string(),
            self.rascal_give_reward_in_bundle.to_string(),
            self.enable_tuff_golem.to_string(),
            self.generate_tuff_golem_in_stronghold.to_string(),
            self.enable_wildfire.to_string(),
            self.generate_citadel_structure.to_string(),
            self.enable_zombie_horse_trap.to_string(),
            self.enable_acacia_beehive.to_string(),
            self.enable_bamboo_beehive.to_string(),
            self.enable_birch_beehive.to_string(),
            self.enable_cherry_beehive.to_string(),
            self.enable_crimson_beehive.to_string(),
            self.enable_dark_oak_beehive.to_string(),
            self.enable_jungle_beehive.to_string(),
            self.enable_mangrove_beehive.to_string(),
            self.enable_spruce_beehive.to_string(),
            self.enable_pale_oak_beehive.to_string(),
            self.enable_poplar_beehive.to_string(),
            self.enable_warped_beehive.to_string(),
            self.enable_copper_buttons.to_string(),
        ];
        let mut text = String::from("{\n");
        for (index, (name, value)) in NAMES.iter().zip(values).enumerate() {
            let comma = if index + 1 < NAMES.len() { "," } else { "" };
            let _ = writeln!(text, "  \"{name}\": {value}{comma}");
        }
        text.push('}');
        text
    }
}
/// Gson's boolean: a JSON boolean, or a string `Boolean.parseBoolean` reads.
fn boolean(value: &Value) -> Result<bool, String> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::String(text) => Ok(text.eq_ignore_ascii_case("true")),
        other => Err(format!("Expected a boolean but was {other}")),
    }
}

/// Gson's int: a whole number, or a string holding one.
fn int(value: &Value) -> Result<i32, String> {
    let number = match value {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().filter(|float| float.fract() == 0.0).map(|float| float as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    number.and_then(|number| i32::try_from(number).ok()).ok_or_else(|| format!("Expected an int but was {value}"))
}

/// Gson's float: any number, or a string holding one.
fn float(value: &Value) -> Result<f32, String> {
    let number = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    number.map(|number| number as f32).ok_or_else(|| format!("Expected a float but was {value}"))
}

/// `FriendsAndFoesConfigSerializer.load`, at startup under the server folder: the file's settings over the defaults,
/// then the whole file written back. A file that does not read keeps the defaults and is left as it is.
pub fn load(root: &Path) {
    let path = root.join(FILE);
    let config = match std::fs::read_to_string(&path) {
        Ok(text) => match Config::read(&text) {
            Ok(config) => config,
            Err(problem) => {
                crate::log::error(&format!("Failed to save config.\ncom.google.gson.JsonSyntaxException: {problem}"));
                let _ = CONFIG.set(Config::default());
                return;
            }
        },
        Err(_) => Config::default(),
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(error) = std::fs::write(&path, config.written()) {
        crate::log::error(&format!("Failed to save config.\n{error}"));
    }
    let _ = CONFIG.set(config);
}

/// The settings `load` read, or the defaults before it has.
pub fn config() -> &'static Config {
    CONFIG.get_or_init(Config::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_over_the_defaults_and_write_as_gson_does() {
        let config = Config::read(r#"{"crabSpawnWeight": "20", "enableCrab": false, "penguinsGlideStatusEffectModifier": 0.25, "unknown": 1}"#).expect("the file reads");
        assert_eq!((config.crab_spawn_weight, config.enable_crab, config.penguins_glide_status_effect_modifier), (20, false, 0.25));
        assert_eq!(config.moobloom_spawn_weight, Config::default().moobloom_spawn_weight);
        let written = Config::default().written();
        assert!(written.starts_with("{\n  \"enableBeekeeperVillagerProfession\": true,\n"));
        assert!(written.contains("\n  \"penguinsGlideStatusEffectModifier\": 0.5,\n"));
        assert!(written.ends_with("\"enableCopperButtons\": true\n}"));
        assert!(Config::read(r#"{"crabSpawnWeight": 1.5}"#).is_err());
    }
}
