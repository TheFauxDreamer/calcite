//! A Fabric server as the reference, for groups that check a ported mod on a modpack build (`CALCITE_MODPACK`): the
//! modpack's own Fabric server, which `tools/modpack-extract.sh` set up with the mods, stands in for vanilla. Both sides
//! then speak Fabric's configuration handshake, and the client compares the configuration packets too, which vanilla
//! groups leave alone.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use super::{MANIFEST_DIR, aether, aether_bosses, aether_foes, aether_gear, aircraft, aircraft_cargo, aircraft_flying, aircraft_weapons, backpacks, betterend, betterend_end, betterend_growth, betterend_mobs, betterend_rituals, betterend_world, chunky, clumps, copper_rails, distant_horizons, friendsandfoes, no_chat_reports, passive_shield, shulker_box_tooltip, sit, voice_chat, xaero};

/// Groups that run against the modpack's Fabric server, each with the jar its mod comes in.
const FABRIC_GROUPS: [(&str, &str); 121] = [
    (copper_rails::GROUP, "copper_rails-"),
    (clumps::GROUP, "Clumps-"),
    (shulker_box_tooltip::GROUP, "shulkerboxtooltip-"),
    (shulker_box_tooltip::PASSIVE_GROUP, "shulkerboxtooltip-"),
    (shulker_box_tooltip::NONE_GROUP, "shulkerboxtooltip-"),
    (shulker_box_tooltip::OFF_GROUP, "shulkerboxtooltip-"),
    (xaero::GROUP, "xaerominimap-"),
    (xaero::TRACKING_GROUP, "xaerominimap-"),
    (chunky::GROUP, "Chunky-"),
    (friendsandfoes::BLOCKS_GROUP, "friendsandfoes-"),
    (friendsandfoes::WORLD_GROUP, "friendsandfoes-"),
    (friendsandfoes::STRUCTURES_GROUP, "friendsandfoes-"),
    (friendsandfoes::MOOBLOOMS_GROUP, "friendsandfoes-"),
    (friendsandfoes::CRABS_GROUP, "friendsandfoes-"),
    (friendsandfoes::PENGUINS_GROUP, "friendsandfoes-"),
    (friendsandfoes::RASCALS_GROUP, "friendsandfoes-"),
    (friendsandfoes::GLARES_GROUP, "friendsandfoes-"),
    (friendsandfoes::TUFF_GOLEMS_GROUP, "friendsandfoes-"),
    (friendsandfoes::BARNACLES_GROUP, "friendsandfoes-"),
    (friendsandfoes::ICEOLOGERS_GROUP, "friendsandfoes-"),
    (friendsandfoes::ILLUSIONERS_GROUP, "friendsandfoes-"),
    (friendsandfoes::MAULERS_GROUP, "friendsandfoes-"),
    (friendsandfoes::WILDFIRES_GROUP, "friendsandfoes-"),
    (friendsandfoes::TOTEMS_GROUP, "friendsandfoes-"),
    (friendsandfoes::ZOMBIE_HORSES_GROUP, "friendsandfoes-"),
    (friendsandfoes::BEEKEEPERS_GROUP, "friendsandfoes-"),
    (friendsandfoes::CONFIG_GROUP, "friendsandfoes-"),
    (friendsandfoes::ILLUSIONER_SWAP_GROUP, "friendsandfoes-"),
    (voice_chat::GROUP, "voicechat-"),
    (voice_chat::CONFIG_GROUP, "voicechat-"),
    (distant_horizons::GROUP, "DistantHorizons-"),
    (distant_horizons::LODS_GROUP, "DistantHorizons-"),
    (distant_horizons::UPDATES_GROUP, "DistantHorizons-"),
    (distant_horizons::SAVED_GROUP, "DistantHorizons-"),
    (distant_horizons::COMMANDS_GROUP, "DistantHorizons-"),
    (no_chat_reports::GROUP, "NoChatReports-"),
    (no_chat_reports::DEMAND_GROUP, "NoChatReports-"),
    (no_chat_reports::OFF_GROUP, "NoChatReports-"),
    (passive_shield::GROUP, "passiveshield-"),
    (passive_shield::RAISED_GROUP, "passiveshield-"),
    (passive_shield::CONFIG_GROUP, "passiveshield-"),
    (passive_shield::OFF_GROUP, "passiveshield-"),
    (backpacks::GROUP, "simplebackpacks-"),
    (backpacks::SIZES_GROUP, "simplebackpacks-"),
    (backpacks::ITEMS_GROUP, "simplebackpacks-"),
    (backpacks::RECIPES_GROUP, "simplebackpacks-"),
    (backpacks::KEEP_GROUP, "simplebackpacks-"),
    (backpacks::SPILL_GROUP, "simplebackpacks-"),
    (backpacks::CONFIG_GROUP, "simplebackpacks-"),
    (aircraft::GROUP, "immersive_aircraft-"),
    (aircraft::BREAK_GROUP, "immersive_aircraft-"),
    (aircraft::SEATS_GROUP, "immersive_aircraft-"),
    (aircraft::STEER_GROUP, "immersive_aircraft-"),
    (aircraft_flying::DRIFT_GROUP, "immersive_aircraft-"),
    (aircraft_flying::FUEL_GROUP, "immersive_aircraft-"),
    (aircraft_flying::DAMAGE_GROUP, "immersive_aircraft-"),
    (aircraft_flying::WINGS_GROUP, "immersive_aircraft-"),
    (aircraft_flying::SAVE_GROUP, "immersive_aircraft-"),
    (aircraft_cargo::MENU_GROUP, "immersive_aircraft-"),
    (aircraft_cargo::MORE_MENUS_GROUP, "immersive_aircraft-"),
    (aircraft_cargo::RECIPES_GROUP, "immersive_aircraft-"),
    (aircraft_cargo::CONFIG_GROUP, "immersive_aircraft-"),
    (aircraft_cargo::CLOSED_GROUP, "immersive_aircraft-"),
    (aircraft_weapons::WEAPONS_GROUP, "immersive_aircraft-"),
    (aircraft_weapons::SHOTS_GROUP, "immersive_aircraft-"),
    (aircraft_weapons::DESTRUCTIVE_GROUP, "immersive_aircraft-"),
    (aether::BLOCKS_GROUP, "aether-"),
    (aether::ITEMS_GROUP, "aether-"),
    (aether::WORLD_GROUP, "aether-"),
    (aether::START_GROUP, "aether-"),
    (aether::STRUCTURES_GROUP, "aether-"),
    (aether::DUNGEONS_GROUP, "aether-"),
    (aether::WINGED_GROUP, "aether-"),
    (aether::SHEEPUFF_GROUP, "aether-"),
    (aether::AERBUNNY_GROUP, "aether-"),
    (aether::MOA_GROUP, "aether-"),
    (aether::AERWHALE_GROUP, "aether-"),
    (aether::WEAPONS_GROUP, "aether-"),
    (aether_foes::MONSTERS_GROUP, "aether-"),
    (aether_foes::VALKYRIE_GROUP, "aether-"),
    (aether_bosses::SLIDER_GROUP, "aether-"),
    (aether_bosses::QUEEN_GROUP, "aether-"),
    (aether_bosses::SUN_SPIRIT_GROUP, "aether-"),
    (aether_gear::GEAR_GROUP, "aether-"),
    (aether_gear::WORN_GROUP, "aether-"),
    (aether_gear::WEARERS_GROUP, "aether-"),
    (betterend::PLACING_GROUP, "better-end-"),
    (betterend::PLACING_2_GROUP, "better-end-"),
    (betterend::PLACING_3_GROUP, "better-end-"),
    (betterend::BLOCKS_GROUP, "better-end-"),
    (betterend_growth::PLACED_GROUP, "better-end-"),
    (betterend_growth::GROWING_GROUP, "better-end-"),
    (betterend_end::GROUP, "better-end-"),
    (betterend_end::GROUP_2, "better-end-"),
    (betterend_end::ISLANDS_GROUP, "better-end-"),
    (betterend_end::VANILLA_GROUP, "better-end-"),
    (betterend_end::FEATURES_GROUP, "better-end-"),
    (betterend_end::STRUCTURES_GROUP, "better-end-"),
    (betterend_end::PLACE_GROUP, "better-end-"),
    (betterend_end::NEW_GROUP, "better-end-"),
    (betterend_mobs::SLIMES_GROUP, "better-end-"),
    (betterend_mobs::FLIERS_GROUP, "better-end-"),
    (betterend_mobs::WALKERS_GROUP, "better-end-"),
    (betterend_mobs::FISH_GROUP, "better-end-"),
    (betterend_mobs::DROPS_GROUP, "better-end-"),
    (betterend_rituals::INFUSION_GROUP, "better-end-"),
    (betterend_rituals::PORTAL_GROUP, "better-end-"),
    (betterend_rituals::STATIONS_GROUP, "better-end-"),
    (betterend_rituals::GEAR_GROUP, "better-end-"),
    (betterend_world::DRAGON_GROUP, "better-end-"),
    (betterend_world::GROUND_GROUP, "better-end-"),
    (betterend_world::SPAWN_GROUP, "better-end-"),
    (sit::GROUP, "sit-fabric-"),
    (sit::CONDITIONS_GROUP, "sit-fabric-"),
    (sit::STANDING_GROUP, "sit-fabric-"),
    (sit::BREAKING_GROUP, "sit-fabric-"),
    (sit::PAIR_GROUP, "sit-fabric-"),
    (sit::REJOIN_GROUP, "sit-fabric-"),
    (sit::CONFIG_GROUP, "sit-fabric-"),
    (sit::FAR_GROUP, "sit-fabric-"),
    (sit::ODD_GROUP, "sit-fabric-"),
];
pub const GROUPS: [&str; FABRIC_GROUPS.len()] = {
    let mut names = [""; FABRIC_GROUPS.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = FABRIC_GROUPS[index].0;
        index += 1;
    }
    names
};
/// Each ported mod, by the start of the jar's file name and the port's id.
/// XaeroLib comes nested in both of Xaero's map mods.
const PORTS: [(&str, &str); 12] = [
    ("copper_rails-", "copper_rails"),
    ("shulkerboxtooltip-", "shulkerboxtooltip"),
    ("Clumps-", "clumps"),
    ("xaerominimap-", "xaerolib"),
    ("xaeroworldmap-", "xaerolib"),
    ("xaerominimap-", "xaerominimap"),
    ("xaeroworldmap-", "xaeroworldmap"),
    ("Chunky-", "chunky"),
    ("voicechat-", "voicechat"),
    ("DistantHorizons-", "distanthorizons"),
    ("NoChatReports-", "nochatreports"),
    ("passiveshield-", "passiveshield"),
];
/// What the Fabric server needs from its folder, linked from the modpack's.
const LINKED: [&str; 6] = ["fabric-server-launch.jar", "server.jar", "libraries", "versions", ".fabric", "mods"];
const HEAP: &str = "-Xmx2G";
const AGENT: &str = "-javaagent:";
const SYSTEM_LIBRARIES: &str = "-Dfabric.systemLibraries=";
const CONFIGURATION_LOG: &str = "PARITY_CONFIGURATION_LOG";
pub const MODS_VARIABLE: &str = "CALCITE_MODS";
/// The jars the modpack was extracted with, which `tools/modpack-extract.sh` lists.
const MOD_LIST: &str = "mods.txt";

static SERVERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());

/// The jar file names in the modpack this build was made from.
fn jars() -> Vec<String> {
    let Some(modpack) = calcite_vanilla::modpack_dir() else {
        return Vec::new();
    };
    std::fs::read_to_string(modpack.join(MOD_LIST))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .collect()
}

/// Whether this build can run the group: a Fabric group needs a modpack build whose Fabric server has the mod.
pub fn runnable(group: &str) -> bool {
    match FABRIC_GROUPS.iter().find(|(name, _)| *name == group) {
        Some((_, jar)) => jars().iter().any(|name| name.starts_with(jar)),
        None => true,
    }
}

/// The ported mods our server loads for a Fabric group (`CALCITE_MODS`): the ports of the mods the Fabric server runs.
pub fn mods(group: &str) -> Option<String> {
    if !GROUPS.contains(&group) {
        return None;
    }
    let jars = jars();
    let mut ports: Vec<&str> = Vec::new();
    for (_, id) in PORTS.iter().filter(|(jar, _)| jars.iter().any(|name| name.starts_with(jar))) {
        if !ports.contains(id) {
            ports.push(id);
        }
    }
    Some(ports.join(","))
}

/// Files every Fabric group's servers get while the modpack has a mod, by its jar's prefix: what the mod would
/// otherwise choose at random, so that groups for other mods match too.
const MOD_FILES: [(&str, &[(&str, &str)]); 3] = [
    ("xaero", xaero::FILES),
    ("voicechat", voice_chat::FILES),
    ("DistantHorizons-", distant_horizons::FILES),
];

/// The files `MOD_FILES` gives a group, leaving out those its own settings write.
pub fn mod_files(group: &str, own: &[(&str, &str)]) -> Vec<(&'static str, &'static str)> {
    if !GROUPS.contains(&group) {
        return Vec::new();
    }
    let jars = jars();
    MOD_FILES
        .iter()
        .filter(|(jar, _)| jars.iter().any(|name| name.starts_with(jar)))
        .flat_map(|(_, files)| files.iter().copied())
        .filter(|(path, _)| !own.iter().any(|(written, _)| written == path))
        .collect()
}

/// The modpack's Fabric server folder, when the group runs against Fabric.
pub fn reference(group: &str) -> Option<PathBuf> {
    if !GROUPS.contains(&group) {
        return None;
    }
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build, with CALCITE_MODPACK set");
    Some(modpack.join("server"))
}

/// Starts the modpack's Fabric server in `dir`, which holds the world and settings as for vanilla.
pub fn server(server: &Path, dir: &Path, jvm_args: &[String]) -> Command {
    for name in LINKED {
        let target = server.join(name);
        assert!(target.exists(), "the modpack's Fabric server has no {}: run tools/modpack-extract.sh", target.display());
        std::os::unix::fs::symlink(&target, dir.join(name)).unwrap_or_else(|error| panic!("cannot link {}: {error}", target.display()));
    }
    let java = calcite_vanilla::Vanilla::locate(Path::new(MANIFEST_DIR)).java();
    let mut command = Command::new(java);
    command.arg(HEAP).args(jvm_args);
    // A Java agent's own classes, such as the harness's entity seeding, must be visible to the game under Fabric's loader.
    let agents: Vec<&str> = jvm_args.iter().filter_map(|arg| arg.strip_prefix(AGENT)).map(|agent| agent.split_once('=').map_or(agent, |(jar, _)| jar)).collect();
    if !agents.is_empty() {
        command.arg(format!("{SYSTEM_LIBRARIES}{}", agents.join(":")));
    }
    command.args(["-jar", "fabric-server-launch.jar", "nogui"]).current_dir(dir);
    command
}

/// The tag World Weaver adds the End's biomes to as the server starts, from an identity hash set.
const END_LAND_TAG: &str = "wunder:is_end/highland";

/// Whether a tag's entries come in an order that changes from run to run, so that both sides' are compared sorted: Fabric
/// API keeps those of a tag in one of the modpack's tag alias groups in an identity hash set.
pub fn unordered_tag(tag: &str) -> bool {
    tag == END_LAND_TAG || aliased_tag(tag)
}

fn aliased_tag(tag: &str) -> bool {
    static ALIASED: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ALIASED
        .get_or_init(|| {
            let mut tags = Vec::new();
            if let Some(modpack) = calcite_vanilla::modpack_dir() {
                collect_aliases(&modpack.join("packs"), &mut tags);
            }
            tags
        })
        .iter()
        .any(|known| known == tag)
}

fn collect_aliases(dir: &Path, tags: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_aliases(&path, tags);
        } else if path.to_string_lossy().contains("/fabric/tag_alias/") && path.extension().is_some_and(|extension| extension == "json") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let Some((_, list)) = text.split_once('[') else {
                continue;
            };
            let list = list.split(']').next().unwrap_or_default();
            tags.extend(list.split(',').map(|tag| tag.trim().trim_matches('"').to_owned()).filter(|tag| !tag.is_empty()));
        }
    }
}

/// Marks both servers of a Fabric group, so the client records their configuration packets.
pub fn mark(addresses: [SocketAddr; 2]) {
    SERVERS.lock().expect("no Fabric server lookup panicked").extend(addresses);
}

/// With `PARITY_CONFIGURATION_LOG` naming a folder, writes each configuration packet in full, one hex line per packet,
/// to `<folder>/<port>.txt`, since failures show long packets cut short.
pub fn log_configuration(address: SocketAddr, packet: &[u8]) {
    let Some(folder) = std::env::var_os(CONFIGURATION_LOG) else {
        return;
    };
    let line: String = packet.iter().map(|byte| format!("{byte:02x}")).collect();
    let file = Path::new(&folder).join(format!("{}.txt", address.port()));
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(&line);
    text.push('\n');
    std::fs::write(&file, text).unwrap_or_else(|error| panic!("cannot write {}: {error}", file.display()));
}

/// Compares files both servers wrote, such as settings a mod rewrites at startup.
pub fn compare_files(pair: &super::pair::Pair, files: &[&str]) -> Vec<String> {
    files
        .iter()
        .filter_map(|file| {
            let read = |dir: &Path| {
                let text = std::fs::read_to_string(dir.join(file)).unwrap_or_else(|_| "no file".to_owned());
                if *file == aircraft::CONFIG { aircraft::settings_shown(&text) } else { text }
            };
            let (fabric, ours) = (read(&pair.vanilla.dir), read(&pair.ours.dir));
            (fabric != ours).then(|| format!("{file} differs\n  fabric:\n{fabric}\n  ours:\n{ours}"))
        })
        .collect()
}

pub fn marked(address: SocketAddr) -> bool {
    SERVERS.lock().expect("no Fabric server lookup panicked").contains(&address)
}
