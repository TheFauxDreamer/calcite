use std::io;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Stored {
    pub offset: u64,
    pub length: u32,
    pub deflated: bool,
}

pub trait GameJar: Send + Sync {
    fn read(&self, stored: Stored) -> io::Result<Vec<u8>>;
}

#[derive(Debug)]
pub struct PackFile {
    pub namespace: &'static str,
    pub path: &'static str,
    pub stored: Stored,
}

impl PackFile {
    pub fn bytes(&self) -> io::Result<Vec<u8>> {
        game_files().jar.read(self.stored)
    }

    pub fn text(&self) -> io::Result<String> {
        self.bytes().map(|bytes| String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
    }
}

pub struct FeaturePack {
    pub name: &'static str,
    pub metadata: &'static str,
    pub files: Vec<PackFile>,
}

/// A data pack Fabric API makes from a mod's `data/` folder, built into a modpack build (`CALCITE_MODPACK`) from what
/// `tools/modpack-extract.sh` exported. A build without a modpack has none.
#[derive(Debug)]
pub struct ModPack {
    /// The mod id, which names the pack.
    pub id: &'static str,
    /// The mod's name, for the pack's title.
    pub name: &'static str,
    /// The mod's version, which clients see in the pack's known-pack entry.
    pub version: &'static str,
    /// The pack's description: the mod id from Fabric's stand-in `pack.mcmeta`, or what the mod's own gives.
    pub description: &'static str,
    /// Whether the description is a translation key.
    pub description_is_key: bool,
    /// Sorted by namespace, then path.
    pub files: &'static [ModFile],
}

/// A data pack a mod offers beside its own, which `/datapack` turns on and off like any other.
#[derive(Debug)]
pub struct ModBuiltInPack {
    pub id: &'static str,
    /// A translation key, or plain text for a pack registered through Fabric API.
    pub title: &'static str,
    /// A translation key.
    pub description: &'static str,
    /// Whether worlds that don't know the pack enable it.
    pub automatic: bool,
    /// The mod, for a pack registered through Fabric API (`ResourceLoader.registerBuiltinPack`).
    pub fabric: Option<FabricBuiltIn>,
    /// Sorted by namespace, then path.
    pub files: &'static [ModFile],
}

/// The mod behind a pack registered through Fabric API, which names it as the pack's source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FabricBuiltIn {
    pub mod_name: &'static str,
    /// The mod's version, which clients see in the pack's known-pack entry.
    pub version: &'static str,
}

#[derive(Debug)]
pub struct ModFile {
    pub namespace: &'static str,
    pub path: &'static str,
    pub bytes: &'static [u8],
}

pub fn mod_packs() -> &'static [ModPack] {
    crate::generated::MOD_PACKS
}

pub fn mod_built_in_packs() -> &'static [ModBuiltInPack] {
    crate::generated::MOD_BUILT_IN_PACKS
}

/// Whether a mod pack in this build defines a tag. Until the data packs load, the tag set holds only vanilla's
/// built-in tags, and a mod's items name its own tags, such as the ones that repair them.
pub fn mod_pack_defines_tag(registry: &str, tag: &str) -> bool {
    let folder = match registry.split_once(':') {
        Some(("minecraft", path)) => path.to_owned(),
        Some((namespace, path)) => format!("{namespace}/{path}"),
        None => return false,
    };
    let (namespace, path) = tag.split_once(':').unwrap_or(("minecraft", tag));
    let file = format!("tags/{folder}/{path}.json");
    mod_packs().iter().any(|pack| pack.files.iter().any(|known| known.namespace == namespace && known.path == file))
}

/// The mods' English text in a modpack build, which Fabric API adds to the server's language over vanilla's, as
/// `(key, text)` in the order it adds them: a later pair replaces an earlier one with the same key.
pub fn mod_translations() -> &'static [(&'static str, &'static str)] {
    crate::generated::MOD_TRANSLATIONS
}

/// Whether this is a modpack build (`CALCITE_MODPACK`), which stands in for a Fabric server running the modpack.
pub fn modpack_build() -> bool {
    crate::generated::MODPACK_BUILD
}

/// What a modpack build's Fabric configuration handshake needs from the Fabric server: the channels it receives on in
/// the configuration phase and in play, in its order, and the body of its mod protocol request. Empty otherwise.
pub fn fabric_channels() -> (&'static [&'static str], &'static [&'static str], &'static [u8]) {
    (crate::generated::FABRIC_CONFIGURATION_CHANNELS, crate::generated::FABRIC_PLAY_CHANNELS, crate::generated::FABRIC_MOD_PROTOCOL_REQUEST)
}

/// WunderLib's block and item definitions as the modpack's Fabric server lists them for its join check. `None` in a
/// build without WunderLib.
pub fn wunder_definitions() -> Option<&'static str> {
    crate::generated::WUNDER_DEFINITIONS
}

/// The registries Fabric API's registry sync sends a client, in the order it sends them: those marked synced, mods' own
/// included, that have modded entries. Empty without a modpack, or when the mods add none.
pub fn fabric_synced_registries() -> &'static [&'static str] {
    crate::generated::FABRIC_SYNCED_REGISTRIES
}

/// Fabric API's `data/fabric/registry_entries.dat` for the modpack's mods, as the Fabric server wrote it: the file each
/// world gets at startup, which lists its modded registry entries. `None` without a modpack, or when the mods add none.
pub fn fabric_registry_entries() -> Option<&'static [u8]> {
    crate::generated::FABRIC_REGISTRY_ENTRIES
}

pub struct GameFiles {
    pub vanilla: Vec<PackFile>,
    pub features: Vec<FeaturePack>,
    pub structures: Vec<(&'static str, Stored)>,
    pub translations: Vec<(&'static str, &'static str)>,
    pub jar: Box<dyn GameJar>,
}

static GAME_FILES: OnceLock<GameFiles> = OnceLock::new();

pub fn install_game_files(files: GameFiles) {
    let _ = GAME_FILES.set(files);
}

pub(crate) fn game_files() -> &'static GameFiles {
    GAME_FILES.get().expect("the vanilla game files are installed before anything reads them")
}

pub fn vanilla_pack_files() -> &'static [PackFile] {
    &game_files().vanilla
}

pub fn feature_packs() -> &'static [FeaturePack] {
    &game_files().features
}

pub fn vanilla_structure(id: &str) -> Option<io::Result<Vec<u8>>> {
    let files = game_files();
    let index = files.structures.binary_search_by(|(known, _)| (*known).cmp(id)).ok()?;
    Some(files.jar.read(files.structures[index].1))
}

pub fn vanilla_structure_names() -> impl Iterator<Item = &'static str> {
    game_files().structures.iter().map(|(id, _)| *id)
}
