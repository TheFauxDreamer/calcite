//! The files the libraries keep in a world's `data` folder (WunderLib's `WorldConfigImpl`).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use calcite_nbt::{Compound, Tag, write_named};
use flate2::Compression;
use flate2::write::GzEncoder;

use super::config::VERSION;

pub fn file(world_data: &Path, name: &str) -> PathBuf {
    world_data.join(format!("{name}.nbt"))
}

pub fn fresh() -> Compound {
    let mut root = Compound::new();
    for key in ["create_version", "modify_version"] {
        root.insert(key.to_owned(), Tag::String(VERSION.to_owned()));
    }
    root
}

pub fn write(world_data: &Path, name: &str, root: &Compound) -> io::Result<()> {
    let mut raw = Vec::new();
    write_named(&root.clone().into_java_order(), &mut raw);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    fs::create_dir_all(world_data)?;
    let path = file(world_data, name);
    let written = file(world_data, &format!("{name}_temp"));
    fs::write(&written, encoder.finish()?)?;
    if path.exists() {
        fs::rename(&path, file(world_data, &format!("{name}_old")))?;
    }
    fs::rename(written, path)
}
