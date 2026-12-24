use std::net::SocketAddr;

use calcite_protocol::play;

use super::combat::{MEDIC, OPERATOR_STOPS, WATCHER_STOPS, command, creep};
use super::commands::suggest;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::short_view;

const ALONE: &[&str] = &[
    "waypoint list",
    "waypoint modify @s color red",
    "waypoint list",
    "waypoint modify @s color hex 3fa",
    "waypoint modify @s color hex 12AB9F",
    "waypoint modify @s color hex zz",
    "waypoint modify @s color hex 1234",
    "waypoint list",
    "waypoint modify @s color reset",
    "waypoint modify @s style set minecraft:bowtie",
    "waypoint modify @s style set default",
    "waypoint modify @s style set custom",
    "waypoint modify Nobody color red",
    "summon item ~ ~ ~ {Item:{id:\"minecraft:stone\"},PickupDelay:32767s,UUID:[I;0,0,0,9]}",
    "waypoint modify @e[type=item,limit=1] color red",
    "kill @e[type=item]",
];
const GAME_TESTS: &[&str] = &[
    "test runthese",
    "test runclosest 2",
    "test runthat 1 true",
    "test runfailed true 1 false 2 3",
    "test resetclosest",
    "test resetthat",
    "test clearthese",
    "test clearall 5",
    "test stop",
    "test pos",
    "test pos here",
    "execute as @e[type=!player] run test stop",
];
const SILENT: [&str; 2] = ["test stop", "execute as @e[type=!player] run test stop"];
const TOGETHER: &[&str] = &[
    "waypoint modify Medic color blue",
    "waypoint modify Medic style set minecraft:bowtie",
    "waypoint modify @s color hex FF0000",
    "waypoint modify Medic style reset",
    "attribute Medic minecraft:waypoint_transmit_range base set 0",
    "waypoint list",
];
const WAYPOINT_SUGGESTIONS: &[&str] = &["/waypoint ", "/waypoint modify @s ", "/waypoint modify @s color ", "/waypoint modify @s style "];

/// Teleports with the locator bar on: a teleport moves the player before the position packet goes out
/// (`teleportSetPosition`), so the waypoints they now see, and the one they show, come first. A spectator's waypoint is
/// dropped, and the next move of a player who saw it brings it back.
const TELEPORTS: &[&str] = &[
    "tp Medic ~48 ~ ~",
    "tp Medic ~ ~ ~",
    "gamemode spectator",
    "gamemode creative",
    "tp Medic ~48 ~ ~",
    "tp Medic ~20 ~ ~5",
    "teleport Medic ~ ~ ~-30",
    "tp @s Medic",
    // Last: a player coming back from this far is spawned again at the position last synced, which in vanilla
    // depends on whether a sync ran before tracking stopped.
    "tp Medic ~400 ~ ~",
];

pub fn compare_teleports(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "waypoint-teleports", teleports)
}

fn teleports(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.join(MEDIC);
    for line in TELEPORTS {
        command(party, OPERATOR, &[line]);
    }
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "waypoint", waypoints)
}

fn waypoints(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    party.step(OPERATOR, "shortens view", &[short_view()]);
    creep(party, OPERATOR, &OPERATOR_STOPS);
    for line in ALONE {
        command(party, OPERATOR, &[line]);
    }
    party.join(MEDIC);
    party.step(MEDIC, "shortens view", &[short_view()]);
    creep(party, MEDIC, &WATCHER_STOPS);
    for line in TOGETHER {
        command(party, OPERATOR, &[line]);
    }
    for line in GAME_TESTS {
        if SILENT.contains(line) {
            party.step(OPERATOR, &format!("/{line}"), &[play::chat_command(line)]);
            continue;
        }
        command(party, OPERATOR, &[line]);
    }
    suggest(party.session(OPERATOR), WAYPOINT_SUGGESTIONS);
}
