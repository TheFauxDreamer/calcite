use std::fs;
use std::path::Path;
use std::thread;

use calcite_parity::scratch_dir;

use super::corner_constraints::compare_full_chunks;
use super::{BASE_PROPERTIES, PACK_META, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=7\n";
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];
const PACK: &str = "world/datapacks/normal-canyons";
const LOADED_CHUNKS: usize = 16;
const CANYON: &str = r#"{"type":"minecraft:canyon","probability":0.15,"shape":{"distance_factor":{"type":"minecraft:uniform","min_inclusive":0.75,"max_exclusive":1.0},"horizontal_radius_factor":{"type":"minecraft:uniform","min_inclusive":0.75,"max_exclusive":1.0},"thickness":{"type":"minecraft:trapezoid","min":0.0,"max":6.0,"plateau":2.0},"vertical_radius_center_factor":0.0,"vertical_radius_default_factor":1.0,"width_smoothness":3,"y_scale":3.0},"vertical_rotation":{"type":"minecraft:clamped_normal","mean":0.0,"deviation":0.2,"min":-0.6,"max":0.6},"y":{"type":"minecraft:uniform","min_inclusive":{"absolute":10},"max_inclusive":{"absolute":67}}}"#;
const BIOME: &str = r##"{"attributes":{},"carvers":["minecraft:canyon"],"downfall":0.5,"effects":{"water_color":"#3f76e4"},"features":[],"has_precipitation":false,"temperature":0.5}"##;
const OVERWORLD: &str = r#"{"type":"minecraft:overworld","generator":{"type":"minecraft:noise","settings":"minecraft:overworld","biome_source":{"type":"minecraft:fixed","biome":"calcite:carved"}}}"#;
const SCENE: &str = "forceload add 0 0 63 63
stop
";

fn write_pack(dir: &Path) {
    let pack = dir.join(PACK);
    for (path, content) in [
        ("data/minecraft/worldgen/carver/canyon.json", CANYON),
        ("data/minecraft/dimension/overworld.json", OVERWORLD),
        ("data/calcite/worldgen/biome/carved.json", BIOME),
        ("pack.mcmeta", PACK_META),
    ] {
        let file = pack.join(path);
        fs::create_dir_all(file.parent().expect("the file sits in a folder")).expect("the scratch dir is writable");
        fs::write(file, content).expect("the scratch dir is writable");
    }
}

#[test]
fn canyons_share_the_spare_gaussian() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-normal-canyons-vanilla"), scratch_dir("creation-normal-canyons-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
        write_pack(dir);
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, SCENE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, SCENE));
    });
    let mut failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    failures.extend(compare_full_chunks(&dirs[0], &dirs[1], LOADED_CHUNKS));
    assert!(failures.is_empty(), "normal canyons: {} differences\n{}", failures.len(), failures.join("\n"));
}
