//! Builds against a modpack instead of plain vanilla.
//!
//! With `CALCITE_MODPACK` naming a directory, the generated data comes from a Fabric server running that modpack:
//! `tools/modpack-extract.sh` runs vanilla's reports and Calcite's extractors there and writes
//! `<dir>/reports/` and `<dir>/extracted/`, and exports the mods' data packs to `<dir>/packs/` and their English text to
//! `<dir>/language/`. Without the variable nothing here changes the build.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Vanilla;

pub const VARIABLE: &str = "CALCITE_MODPACK";
/// Set by `tools/modpack-extract.sh` while it lets the build list its extractors: stale jobs are written down and the
/// build carries on with vanilla's, so every build script reaches all of its extractors.
const LISTING: &str = "CALCITE_MODPACK_LISTING";

/// Has a build script rerun when the modpack, or what was extracted from it, changes.
pub(crate) fn watch() {
    println!("cargo::rerun-if-env-changed={VARIABLE}");
    println!("cargo::rerun-if-env-changed={LISTING}");
    if let Some(dir) = modpack_dir() {
        println!("cargo::rerun-if-changed={}", dir.join("extracted").display());
        println!("cargo::rerun-if-changed={}", dir.join("reports").display());
        println!("cargo::rerun-if-changed={}", dir.join("packs").display());
        println!("cargo::rerun-if-changed={}", dir.join("language").display());
        println!("cargo::rerun-if-changed={}", dir.join("fabric").display());
    }
}

/// The modpack directory the build uses, if any.
pub fn modpack_dir() -> Option<PathBuf> {
    env::var_os(VARIABLE).filter(|value| !value.is_empty()).map(PathBuf::from)
}

impl Vanilla {
    /// For extractors run as `java <source> <outputs...>`: with a modpack, copies the outputs the modded server wrote
    /// into place and returns true, so the caller skips Java. Without one it returns false. When the modpack has no
    /// fresh output for a source, it writes the job to `<dir>/jobs/` for `tools/modpack-extract.sh` and stops the build.
    /// An output that is a directory stands for every file the extractor writes into it.
    pub fn from_modpack(&self, jobs: &[(PathBuf, Vec<PathBuf>)]) -> bool {
        let Some(dir) = modpack_dir() else {
            return false;
        };
        let extracted = dir.join("extracted");
        let stale: Vec<&(PathBuf, Vec<PathBuf>)> = jobs.iter().filter(|(source, outputs)| !fresh(&extracted, source, outputs)).collect();
        if !stale.is_empty() {
            let jobs_dir = dir.join("jobs");
            fs::create_dir_all(&jobs_dir).unwrap_or_else(|error| panic!("cannot create {}: {error}", jobs_dir.display()));
            for (source, outputs) in &stale {
                let mut lines = vec![source.display().to_string()];
                lines.extend(outputs.iter().map(|output| job_output(source, output)));
                let job = jobs_dir.join(format!("{}.txt", file_name(source)));
                fs::write(&job, lines.join("\n") + "\n").unwrap_or_else(|error| panic!("cannot write {}: {error}", job.display()));
            }
            if env::var_os(LISTING).is_some() {
                return false;
            }
            let names: Vec<&str> = stale.iter().map(|(source, _)| file_name(source)).collect();
            panic!(
                "the modpack in {} has no fresh output from {}: run tools/modpack-extract.sh {} <mod jars>",
                dir.display(),
                names.join(", "),
                dir.display()
            );
        }
        for (source, outputs) in jobs {
            println!("cargo::rerun-if-changed={}", source.display());
            for output in outputs {
                let from = extracted.join(extracted_name(source, output));
                if output.is_dir() {
                    copy_files(&from, output);
                } else {
                    fs::copy(&from, output).unwrap_or_else(|error| panic!("cannot copy {}: {error}", from.display()));
                }
                println!("cargo::rerun-if-changed={}", from.display());
            }
        }
        true
    }
}

/// An output is fresh when the modded server wrote it from the same extractor source the build has now.
fn fresh(extracted: &Path, source: &Path, outputs: &[PathBuf]) -> bool {
    let used = extracted.join("sources").join(file_name(source));
    let same_source = match (fs::read(source), fs::read(&used)) {
        (Ok(now), Ok(then)) => now == then,
        _ => false,
    };
    same_source && outputs.iter().all(|output| extracted.join(extracted_name(source, output)).exists())
}

/// Where the modded server writes an output: a file by its name, a directory as `<source>.dir`.
fn extracted_name(source: &Path, output: &Path) -> String {
    if output.is_dir() { format!("{}.dir", file_name(source)) } else { file_name(output).to_owned() }
}

/// How a job file names an output for the extract mod: `dir:` marks a directory it creates.
fn job_output(source: &Path, output: &Path) -> String {
    if output.is_dir() { format!("dir:{}", extracted_name(source, output)) } else { extracted_name(source, output) }
}

fn copy_files(from: &Path, to: &Path) {
    let entries = fs::read_dir(from).unwrap_or_else(|error| panic!("cannot list {}: {error}", from.display()));
    for entry in entries {
        let path = entry.unwrap_or_else(|error| panic!("cannot list {}: {error}", from.display())).path();
        let target = to.join(path.file_name().expect("a listed entry has a name"));
        if path.is_dir() {
            fs::create_dir_all(&target).unwrap_or_else(|error| panic!("cannot create {}: {error}", target.display()));
            copy_files(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap_or_else(|error| panic!("cannot copy {}: {error}", path.display()));
        }
    }
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|name| name.to_str()).unwrap_or_else(|| panic!("{} has no file name", path.display()))
}

pub(crate) fn reports(vanilla_reports: PathBuf) -> PathBuf {
    modpack_dir().map_or(vanilla_reports, |dir| dir.join("reports"))
}
