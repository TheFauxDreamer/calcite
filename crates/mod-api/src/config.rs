//! Settings files, like the ones Fabric mods keep in the `config` folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The folder settings live in, beside `server.properties`.
pub const FOLDER: &str = "config";

/// Where a settings file lives: `config/<path>`.
pub fn path(relative: &str) -> PathBuf {
    Path::new(FOLDER).join(relative)
}

/// Reads JSON settings from `config/<relative>`. When the file does not exist it is written with the defaults, so the
/// server owner finds every setting there to change. Fields the file leaves out take their defaults when `T` says so
/// with `#[serde(default)]`.
pub fn load_or_create<T: Serialize + DeserializeOwned + Default>(relative: &str) -> Result<T, String> {
    let path = path(relative);
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| format!("{} is not valid: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let defaults = T::default();
            let text = serde_json::to_string_pretty(&defaults).map_err(|error| error.to_string())?;
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder).map_err(|error| format!("cannot create {}: {error}", folder.display()))?;
            }
            fs::write(&path, text + "\n").map_err(|error| format!("cannot write {}: {error}", path.display()))?;
            Ok(defaults)
        }
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}
