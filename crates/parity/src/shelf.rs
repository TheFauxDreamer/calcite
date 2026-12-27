use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use calcite_vanilla::Vanilla;

pub const COMPLETE: &str = "complete";
pub const FILES: &str = "files";
const TAPES: &str = "calcite-tapes";
const HOME: &str = "HOME";
const MODE_VARIABLE: &str = "PARITY_JAVA";
const LIVE: &str = "live";
const RECORD: &str = "record";
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Replay,
    Live,
    Record,
}

pub fn mode() -> Mode {
    match env::var(MODE_VARIABLE).unwrap_or_default().as_str() {
        LIVE => Mode::Live,
        RECORD => Mode::Record,
        _ => Mode::Replay,
    }
}

pub fn shelf(vanilla: &Vanilla, name: &str) -> PathBuf {
    let home = env::var_os(HOME).expect("HOME is set");
    Path::new(&home).join(TAPES).join(&vanilla.version).join(name)
}

/// What a tape depends on besides its own inputs. The JDK's folder tells its version, and whether it is the x86-64 one.
pub fn toolchain(vanilla: &Vanilla, java: &Path) -> u64 {
    let jdk = java.parent().and_then(Path::parent).map(file_name).unwrap_or_default();
    [vanilla.version.as_str(), vanilla.game_sha256.as_str(), jdk.as_str()].into_iter().fold(FNV_OFFSET, |hash, part| part_hash(hash, part.as_bytes()))
}

pub fn part_hash(hash: u64, part: &[u8]) -> u64 {
    part.iter().copied().chain([0]).fold(hash, fold)
}

pub fn complete(tape: &Path) -> bool {
    tape.join(COMPLETE).is_file()
}

pub fn touch(tape: &Path) {
    let marker = tape.join(COMPLETE);
    if let Err(error) = fs::File::options().write(true).open(&marker).and_then(|file| file.set_modified(SystemTime::now())) {
        eprintln!("the tape marker {} can't be touched: {error}", marker.display());
    }
}

pub fn record(tape: &Path, fill: impl FnOnce(&Path)) {
    static RECORDINGS: AtomicUsize = AtomicUsize::new(0);
    let recording = tape.with_extension(format!("recording-{}-{}", process::id(), RECORDINGS.fetch_add(1, Ordering::Relaxed)));
    remove(&recording);
    fs::create_dir_all(&recording).unwrap_or_else(|error| panic!("the tape {} can't be created: {error}", recording.display()));
    fill(&recording);
    write(&recording.join(COMPLETE), &[]);
    if mode() == Mode::Record {
        remove(tape);
    }
    if fs::rename(&recording, tape).is_err() {
        remove(&recording);
    }
}

pub fn contents(path: &Path, hash: u64) -> u64 {
    if path.is_dir() {
        return entries(path).iter().fold(hash, |hash, entry| contents(entry, file_name(entry).bytes().chain([0]).fold(hash, fold)));
    }
    read(path).into_iter().chain([0]).fold(hash, fold)
}

pub fn restore(taped: &Path, target: &Path) {
    if target.is_dir() {
        remove(target);
    }
    if taped.exists() {
        copy(taped, target);
    }
}

pub fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap_or_else(|error| panic!("{} can't be created: {error}", to.display()));
        for entry in entries(from) {
            copy(&entry, &to.join(entry.file_name().expect("a listed file has a name")));
        }
    } else if from.is_file() {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|error| panic!("{} can't be created: {error}", parent.display()));
        }
        fs::copy(from, to).unwrap_or_else(|error| panic!("{} can't be copied to {}: {error}", from.display(), to.display()));
    }
}

pub fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{} can't be listed: {error}", dir.display()))
        .map(|entry| entry.unwrap_or_else(|error| panic!("{} can't be listed: {error}", dir.display())).path())
        .collect();
    paths.sort();
    paths
}

pub fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("{} can't be read: {error}", path.display()))
}

pub fn write(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap_or_else(|error| panic!("{} can't be written: {error}", path.display()));
}

pub fn remove(path: &Path) {
    let removed = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    if let Err(error) = removed
        && error.kind() != ErrorKind::NotFound
    {
        panic!("{} can't be removed: {error}", path.display());
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn replaced(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with(from) {
            out.extend_from_slice(to);
            at += from.len();
        } else {
            out.push(text[at]);
            at += 1;
        }
    }
    out
}

fn fold(hash: u64, byte: u8) -> u64 {
    (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
}
