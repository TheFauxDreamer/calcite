#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KnownPack {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

pub struct File {
    pub id: String,
    pub pack: String,
    pub known: Option<KnownPack>,
    pub text: Result<String, String>,
}

pub trait Source {
    fn files(&self, folder: &str) -> Vec<File>;
    fn tag_exists(&self, registry: &str, tag: &str) -> bool;
    fn tag_elements(&self, _registry: &str) -> Vec<String> {
        Vec::new()
    }
    fn tag_values(&self, _registry: &str, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn log_error(&self, _message: &str) {}
}

/// The folder a registry's files are in: Fabric puts a mod's registry under its own namespace.
pub fn registry_folder(registry: &str) -> String {
    // World Weaver's registries have its name in their paths already.
    if let Some(path) = registry.strip_prefix("wover:").filter(|path| path.starts_with("wover/")) {
        return path.to_owned();
    }
    registry.strip_prefix("minecraft:").map_or_else(|| registry.replacen(':', "/", 1), str::to_owned)
}
