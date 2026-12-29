//! What Fabric API loads from a modpack's mod jars, built into a modpack build. `tools/modpack-extract.sh` exports it
//! from the Fabric server:
//! - the mods' data packs, to `<modpack>/packs/`: `index.tsv` lists each pack as id, mod name, mod version and
//!   description (then `key` when that is a translation key), in the order of Fabric's default `initial-enabled-packs`, and `<id>/data/` holds its files,
//! - the packs a mod offers beside its own, listed in `<modpack>/packs/builtin.tsv` as id, title key, description key
//!   and whether new worlds enable them, with their files in `<id>/data/` too; those registered through Fabric API have
//!   the mod's name and version after that, and plain text for a title,
//! - the mods' English text, to `<modpack>/language/en_us.json`, as `[key, text]` pairs in the order Fabric adds them to
//!   the server's language,
//! - `<modpack>/fabric/registry_entries.dat`, the file Fabric writes into each world listing its modded registry
//!   entries, when the mods add any,
//! - `<modpack>/fabric/configuration_channels.txt` and `play_channels.txt`, the channels the Fabric server receives on,
//!   and `mod_protocol_request.bin`, the body of its mod protocol request, for Fabric's configuration handshake,
//! - `<modpack>/fabric/wunder_definitions.txt`, what WunderLib's join check compares, in packs with WunderLib,
//! - `<modpack>/fabric/synced_registries.txt`, the registries Fabric's registry sync sends, in its order.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

pub fn generate(out: &mut String) {
    out.push_str("pub static MOD_PACKS: &[crate::ModPack] = &[\n");
    if let Some(dir) = calcite_vanilla::modpack_dir() {
        let root = dir.join("packs");
        let index = root.join("index.tsv");
        let text = fs::read_to_string(&index).unwrap_or_else(|error| {
            panic!("the modpack in {} has no {}: run tools/modpack-extract.sh again ({error})", dir.display(), index.display())
        });
        for line in text.lines().filter(|line| !line.is_empty()) {
            let fields: Vec<&str> = line.split('\t').collect();
            let (id, name, version, description, description_is_key) = match fields[..] {
                [id, name, version, description] => (id, name, version, description, false),
                [id, name, version, description, "key"] => (id, name, version, description, true),
                _ => panic!("{} has a line that isn't a pack: {line:?}", index.display()),
            };
            writeln!(out, "    crate::ModPack {{ id: {id:?}, name: {name:?}, version: {version:?}, description: {description:?}, description_is_key: {description_is_key}, files: &[").unwrap();
            pack_files(out, &root.join(id).join("data"));
            out.push_str("    ] },\n");
        }
    }
    out.push_str("];\n");
    out.push_str("pub static MOD_BUILT_IN_PACKS: &[crate::ModBuiltInPack] = &[\n");
    if let Some(dir) = calcite_vanilla::modpack_dir() {
        let root = dir.join("packs");
        let index = root.join("builtin.tsv");
        // Modpacks extracted before any mod offered such packs have no list.
        let text = if index.exists() { fs::read_to_string(&index).unwrap_or_else(|error| panic!("{}: {error}", index.display())) } else { String::new() };
        for line in text.lines().filter(|line| !line.is_empty()) {
            let fields: Vec<&str> = line.split('\t').collect();
            let (id, title, description, automatic, fabric) = match fields[..] {
                [id, title, description, automatic @ ("true" | "false")] => (id, title, description, automatic, None),
                [id, title, description, automatic @ ("true" | "false"), name, version] => (id, title, description, automatic, Some((name, version))),
                _ => panic!("{} has a line that isn't a pack: {line:?}", index.display()),
            };
            let fabric = match fabric {
                Some((name, version)) => format!("Some(crate::FabricBuiltIn {{ mod_name: {name:?}, version: {version:?} }})"),
                None => "None".to_owned(),
            };
            writeln!(out, "    crate::ModBuiltInPack {{ id: {id:?}, title: {title:?}, description: {description:?}, automatic: {automatic}, fabric: {fabric}, files: &[").unwrap();
            pack_files(out, &root.join(id).join("data"));
            out.push_str("    ] },\n");
        }
    }
    out.push_str("];\n");
    out.push_str("pub static MOD_TRANSLATIONS: &[(&str, &str)] = &[\n");
    if let Some(dir) = calcite_vanilla::modpack_dir() {
        let path = dir.join("language/en_us.json");
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("the modpack in {} has no {}: run tools/modpack-extract.sh again ({error})", dir.display(), path.display()));
        let pairs: Vec<(String, String)> = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        for (key, text) in pairs {
            writeln!(out, "    ({key:?}, {text:?}),").unwrap();
        }
    }
    out.push_str("];\n");
    let modpack = calcite_vanilla::modpack_dir();
    writeln!(out, "pub static MODPACK_BUILD: bool = {};", modpack.is_some()).unwrap();
    for (name, file) in [
        ("FABRIC_CONFIGURATION_CHANNELS", "configuration_channels.txt"),
        ("FABRIC_PLAY_CHANNELS", "play_channels.txt"),
        ("FABRIC_SYNCED_REGISTRIES", "synced_registries.txt"),
    ] {
        writeln!(out, "pub static {name}: &[&str] = &[").unwrap();
        if let Some(dir) = &modpack {
            let path = dir.join("fabric").join(file);
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("the modpack in {} has no {}: run tools/modpack-extract.sh again ({error})", dir.display(), path.display()));
            for channel in text.lines().filter(|line| !line.is_empty()) {
                writeln!(out, "    {channel:?},").unwrap();
            }
        }
        out.push_str("];\n");
    }
    match &modpack {
        Some(dir) => {
            let path = dir.join("fabric/mod_protocol_request.bin");
            assert!(path.is_file(), "the modpack in {} has no {}: run tools/modpack-extract.sh again", dir.display(), path.display());
            writeln!(out, "pub static FABRIC_MOD_PROTOCOL_REQUEST: &[u8] = include_bytes!({:?});", path.display().to_string()).unwrap();
        }
        None => out.push_str("pub static FABRIC_MOD_PROTOCOL_REQUEST: &[u8] = &[];\n"),
    }
    // Only packs with WunderLib have it.
    let definitions = modpack.as_ref().map(|dir| dir.join("fabric/wunder_definitions.txt")).filter(|file| file.is_file());
    match definitions {
        Some(file) => writeln!(out, "pub static WUNDER_DEFINITIONS: Option<&str> = Some(include_str!({:?}));", file.display().to_string()).unwrap(),
        None => out.push_str("pub static WUNDER_DEFINITIONS: Option<&str> = None;\n"),
    }
    let entries = modpack.map(|dir| dir.join("fabric/registry_entries.dat")).filter(|file| file.is_file());
    match entries {
        Some(file) => writeln!(out, "pub static FABRIC_REGISTRY_ENTRIES: Option<&[u8]> = Some(include_bytes!({:?}));", file.display().to_string()).unwrap(),
        None => out.push_str("pub static FABRIC_REGISTRY_ENTRIES: Option<&[u8]> = None;\n"),
    }
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("readable modpack folder").path();
        if path.is_dir() {
            walk(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// A pack's data files as `ModFile`s, sorted by namespace, then path.
fn pack_files(out: &mut String, data: &Path) {
    let mut files = Vec::new();
    walk(data, &mut files);
    let mut entries: Vec<(String, String, PathBuf)> = files
        .into_iter()
        .map(|file| {
            let relative = file.strip_prefix(data).expect("walked below data").to_string_lossy().replace('\\', "/");
            let (namespace, path) = relative.split_once('/').unwrap_or_else(|| panic!("{} sits outside a namespace", file.display()));
            (namespace.to_owned(), path.to_owned(), file)
        })
        .collect();
    entries.sort();
    for (namespace, path, file) in entries {
        writeln!(out, "        crate::ModFile {{ namespace: {namespace:?}, path: {path:?}, bytes: include_bytes!({:?}) }},", file.display().to_string()).unwrap();
    }
}
