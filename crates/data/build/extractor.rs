use std::env;
use std::path::Path;
use std::process::Command;

use calcite_vanilla::Vanilla;

use crate::inputs;

const LAUNCHER: &str = "build/Extractors.java";

pub struct Extraction {
    pub source: &'static str,
    pub outputs: &'static [&'static str],
}

pub fn run(manifest_dir: &Path, vanilla: &Vanilla, out_dir: &Path, extractions: &[&Extraction]) {
    let jobs: Vec<_> = extractions
        .iter()
        .map(|extraction| (manifest_dir.join(extraction.source), extraction.outputs.iter().map(|output| out_dir.join(output)).collect()))
        .collect();
    if vanilla.from_modpack(&jobs) {
        return;
    }
    let classpath =
        env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
    let launcher = manifest_dir.join(LAUNCHER);
    let mut command = Command::new(vanilla.java());
    command.arg("-cp").arg(classpath).arg(&launcher);
    for extraction in extractions {
        command.arg(manifest_dir.join(extraction.source));
        command.arg(extraction.outputs.len().to_string());
        for output in extraction.outputs {
            command.arg(out_dir.join(output));
        }
    }
    let status = command
        .current_dir(out_dir)
        .status()
        .unwrap_or_else(|error| panic!("cannot start java for {LAUNCHER}: {error}"));
    assert!(status.success(), "{LAUNCHER} failed with {status}");
    inputs::watch(&launcher);
    for extraction in extractions {
        inputs::watch(&manifest_dir.join(extraction.source));
    }
}
