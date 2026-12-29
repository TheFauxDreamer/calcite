//! `/be` (`CommandRegistry`): marks the closest eternal portal, and visits the biomes of the End one after the other.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use calcite_items::registry_tag;
use calcite_mod_api::{CommandSpec, Requirement};

use super::super::Game;
use super::super::play::{Arrival, Relatives, Transition};
use super::super::text::Text;
use super::arguments::resource_entries;
use super::locate::{BIOMES, show_located};
use super::message::{CommandError, failure};
use super::{Ctx, Executor};
use crate::clock::Moment;
use crate::log;
use crate::modded::betterend::present;
use crate::world::BiomeSearch;

const OWNERS: u8 = 4;
const PORTAL: &str = "betterend:eternal_portal";
const PORTAL_FRAME: &str = "betterend:eternal_portal_frame";
const IS_END: &str = "minecraft:is_end";
const SEARCH: BiomeSearch = BiomeSearch { radius: 12800, horizontal_step: 32, vertical_step: 64 };
/// Where the search for air above the biome starts again once it has reached the bottom.
const TOP: f64 = 127.0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("be locate_portal", |game, context| locate(game, context, PORTAL)),
    ("be locate_portal_frame", |game, context| locate(game, context, PORTAL_FRAME)),
    ("be tpnext", visit_next_biome),
];

static TREE: LazyLock<CommandSpec> = LazyLock::new(|| {
    let node = |name: &str, runs: bool, children| CommandSpec {
        name: name.to_owned(),
        argument: None,
        requirement: Some(Requirement::Level(OWNERS)),
        handler: runs.then_some(0),
        suggests: None,
        children,
    };
    node("be", false, vec![node("locate_portal", true, Vec::new()), node("locate_portal_frame", true, Vec::new()), node("tpnext", true, Vec::new())])
});

pub fn tree() -> Option<&'static CommandSpec> {
    present().then(|| &*TREE)
}

fn locate(game: &mut Game, context: &Ctx, kind: &str) -> Result<i32, CommandError> {
    game.player_or_error(&context.source)?;
    let level = context.source.level;
    let from = context.source.position.map(|axis| axis as i32);
    log::info(&format!("Searching POI: {kind}"));
    let found = game.shared.world.mark_closest_portal(level, from, kind);
    log::info(&format!("Found at: {found:?}"));
    game.send_level_events(level);
    Ok(1)
}

/// The mod names a biome by `Holder.toString`, whose last part is an address that differs on every start.
fn holder_text(name: &str, biome: u32) -> String {
    format!("Reference{{ResourceKey[{BIOMES} / {name}]=net.minecraft.world.level.biome.Biome@{biome:x}}}")
}

fn visit_next_biome(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let biomes = registry_tag(BIOMES, IS_END).unwrap_or_default();
    let Some(&biome) = biomes.get(NEXT.load(Ordering::Relaxed)) else {
        game.send_failure(&context.source, Text::literal("Failed to find the next Biome...").color("red").into_tag());
        return Ok(0);
    };
    NEXT.store((NEXT.load(Ordering::Relaxed) + 1) % biomes.len(), Ordering::Relaxed);
    let name = holder_text(resource_entries(BIOMES).unwrap_or_default()[biome as usize], biome);
    game.send_success(&context.source, || Text::literal(&format!("Locating Biome {name}")).color("dark_green").into_tag(), false);
    let from = context.source.position.map(|axis| axis as i32);
    let nearest = game.shared.world.levels[context.source.level].find_closest_biome_3d(|found| found == biome, from, &SEARCH);
    // The mod means to say that the biome was not found, but fails before it can.
    let (found, _) = nearest.ok_or_else(|| failure("command.failed", Vec::new()))?;
    let id = game.player_or_error(&context.source)?;
    let level = game.player(id).map(|player| player.level_index()).expect("the source is a player in the game");
    let (bottom, top) = (game.shared.world.levels[level].min_y(), game.shared.world.levels[level].max_y());
    let mut height = context.source.position[1];
    let mut wrapped = false;
    let target = loop {
        let target = [found[0], height as i32, found[2]];
        let clear = game.shared.world.block_state_loading(level, target).is_air();
        height -= 1.0;
        if height <= f64::from(bottom + 1) {
            if wrapped {
                break target;
            }
            height = TOP;
            wrapped = true;
        }
        if clear || height <= f64::from(bottom) || height >= f64::from(top) {
            break target;
        }
    };
    let position = [f64::from(target[0]) + 0.5, f64::from(target[1] - 1), f64::from(target[2]) + 0.5];
    let transition = Transition { level, position, rotation: [0.0; 2], relatives: Relatives::NONE, missing_respawn_block: false, delta: None, arrival: Arrival::Quiet };
    game.with_player(id, |player, commands, _| player.teleport_within_level(&transition, commands));
    // The time it reports is that of looking the biome up by its name, which takes none.
    let started = Moment::now();
    Ok(show_located(game, context, &name, (from, found), ("commands.locatebiome.success", false), started.elapsed().as_millis()))
}
