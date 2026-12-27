#[path = "../creation_parity/launch.rs"]
mod launch;
#[path = "../../../datafix/tests/support/old_worlds.rs"]
mod old_worlds;
#[path = "../network_parity/regions.rs"]
mod regions;
#[path = "../network_parity/saved.rs"]
mod saved;
#[path = "../../../datafix/tests/support/scenes.rs"]
mod scenes;
#[allow(dead_code)]
#[path = "../creation_parity/startup.rs"]
mod startup;
mod broken_regions;
mod feature_order;
mod forced;
mod resume;
mod storage;
mod ticking_race;
mod timing;
mod upgrader;

use std::path::Path;
use std::process::Command;
use std::thread;

use calcite_parity::scratch_dir;

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const VANILLA_TWICE: &str = "CALCITE_VANILLA_TWICE";
const REGENERATED: [&str; 2] = ["1.16.5", "1.12.2"];
const FORCE_UPGRADE: &str = "--forceUpgrade";
const FLATTENED: [&str; 1] = ["1.12.2"];
const TICKING_RACE: [&str; 2] = ["1.16.5", "1.12.2"];
const PROPERTIES: &str = "online-mode=false\nserver-ip=127.0.0.1\nserver-port=0\nsync-chunk-writes=false\n";

fn copy_world(from: &Path, to: &Path) {
    let status = Command::new("cp").arg("-r").arg(from).arg(to.join("world")).status().expect("cp runs");
    assert!(status.success(), "cannot copy {}", from.display());
    let _ = std::fs::remove_file(to.join("world/session.lock"));
}

fn second(dir: &Path, args: &[&str]) -> Command {
    match std::env::var_os(VANILLA_TWICE) {
        Some(_) => launch::vanilla(dir, args),
        None => launch::ours(dir, args),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Forced {
    Nothing,
    Spawn,
    Sites,
}

struct Case {
    version: &'static str,
    args: &'static [&'static str],
    forced: Forced,
    prepare: Option<fn(&Path)>,
}

fn check(version: &'static str) {
    run(&Case { version, args: &["nogui"], forced: Forced::Spawn, prepare: None });
}

fn run(case: &Case) {
    let version = case.version;
    let world = match case.forced {
        Forced::Sites => old_worlds::sites_world(),
        _ => old_worlds::world(version),
    };
    let prepared = if case.prepare.is_some() { "-prepared" } else { "" };
    let sites = if case.forced == Forced::Sites { "-sites" } else { "" };
    let name = format!("{version}{}{prepared}{sites}", case.args.join(""));
    let vanilla_dir = scratch_dir(&format!("upgrade-{name}-vanilla"));
    let our_dir = scratch_dir(&format!("upgrade-{name}-ours"));
    let mut areas = Vec::new();
    for dir in [&vanilla_dir, &our_dir] {
        launch::prepare(dir, PROPERTIES);
        copy_world(&world, dir);
        match case.forced {
            Forced::Nothing => {}
            Forced::Spawn => areas = forced::force_chunks(&dir.join("world"), None),
            Forced::Sites => areas = forced::force_chunks(&dir.join("world"), Some(&scenes::SITES)),
        }
        forced::stop_random_ticks(&dir.join("world"));
        if let Some(prepare) = case.prepare {
            prepare(&dir.join("world"));
        }
    }
    let listed = thread::scope(|scope| {
        let vanilla = scope.spawn(|| launch::vanilla_start_and_stop(&vanilla_dir, case.args, true, || upgrader::last_listed(&vanilla_dir)));
        scope.spawn(|| launch::start_and_stop(second(&our_dir, case.args), &our_dir, "our server", true));
        vanilla.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    for dir in [&vanilla_dir, &our_dir] {
        timing::drop_throttled_progress(dir);
        upgrader::mask_console(dir);
        timing::settle_clocks(dir);
        if areas.is_empty() {
            continue;
        }
        timing::keep_full_chunks(dir, &areas);
        if TICKING_RACE.contains(&version) {
            ticking_race::mask(dir, &areas, FLATTENED.contains(&version));
        }
        if REGENERATED.contains(&version) {
            feature_order::mask(dir);
        }
        if case.forced == Forced::Sites {
            feature_order::mask_light_races(dir);
        }
    }
    if case.args.contains(&FORCE_UPGRADE) {
        upgrader::forget_last_written(&listed, &vanilla_dir, &our_dir);
    }
    let mut failures = startup::compare(&vanilla_dir, &our_dir, &upgrader::THREADS);
    failures.extend(storage::compare_layout(&vanilla_dir, &our_dir));
    failures.extend(saved::compare(&vanilla_dir, &our_dir));
    failures.extend(regions::compare(&vanilla_dir, &our_dir, regions::View::Saved, None, (None, None)));
    failures.extend(storage::compare_chunks(&vanilla_dir, &our_dir, "poi"));
    if case.forced == Forced::Nothing {
        failures.extend(storage::compare_chunks(&vanilla_dir, &our_dir, "entities"));
    }
    assert!(failures.is_empty(), "{name}: {} differences
{}", failures.len(), failures.join("
"));
}

#[test]
fn force_upgrade_1_20_4() {
    run(&Case { version: "1.20.4", args: &["nogui", "--forceUpgrade"], forced: Forced::Nothing, prepare: None });
}

#[test]
fn erase_cache_1_19_4() {
    run(&Case { version: "1.19.4", args: &["nogui", "--forceUpgrade", "--eraseCache"], forced: Forced::Nothing, prepare: None });
}

#[test]
fn recreate_region_files_1_21_4() {
    run(&Case { version: "1.21.4", args: &["nogui", "--recreateRegionFiles"], forced: Forced::Nothing, prepare: None });
}

#[test]
fn broken_regions_1_21_4() {
    run(&Case { version: "1.21.4", args: &["nogui", "--recreateRegionFiles"], forced: Forced::Nothing, prepare: Some(broken_regions::add) });
}

#[test]
fn resume_file_fix_1_21_4() {
    run(&Case { version: "1.21.4", args: &["nogui"], forced: Forced::Nothing, prepare: Some(resume::leave_mid_fix) });
}

#[test]
fn force_upgrade_1_12_2() {
    run(&Case { version: "1.12.2", args: &["nogui", "--forceUpgrade"], forced: Forced::Nothing, prepare: None });
}

#[test]
fn from_1_21_4() {
    check("1.21.4");
}

#[test]
fn from_1_20_4() {
    check("1.20.4");
}

#[test]
fn from_1_19_4() {
    check("1.19.4");
}

#[test]
fn from_1_16_5() {
    check("1.16.5");
}

#[test]
fn from_1_12_2() {
    check("1.12.2");
}

#[test]
fn surface_sites_1_16_5() {
    run(&Case { version: scenes::SITES_VERSION, args: &["nogui"], forced: Forced::Sites, prepare: None });
}
