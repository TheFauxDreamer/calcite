mod config;
mod discover;
mod features;
mod filter;
mod format;
mod metadata;
mod loot_tags;
mod registry_load;
mod registry_tags;
mod reload;
mod resources;
mod selection;
mod startup;
mod tags;
mod world_registries;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use calcite_data::{FabricBuiltIn, ModFile, ModPack, PackFile};
use calcite_nbt::Tag;

use super::text::Text;
use crate::world::validation::DirectoryValidator;

pub use config::PACKS;
pub use features::{Features, hash_set_order};
pub use resources::Resources;
pub use selection::Packs;
pub use reload::{LoadedResources, load_startup_resources};
pub use startup::{LOAD_FAILED, StartupPacks, WorldOrigin, failure_with, load_startup_registries, select_startup_packs};
pub use tags::{build_tags, load_tags, tags_dir};

const NAME_AND_SOURCE: &str = "pack.nameAndSource";
const SQUARE_BRACKETS: &str = "chat.square_brackets";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackSource {
    BuiltIn,
    Feature,
    World,
    /// A pack Fabric API makes from a mod's data (`ModResourcePackCreator.RESOURCE_PACK_SOURCE`), built into a modpack
    /// build. Fabric hides these from `/datapack` and enables each right after vanilla.
    Mod,
    /// A pack a mod offers beside its own, built into a modpack build.
    ModBuiltIn { automatic: bool },
    /// The same, registered through Fabric API, which names the mod as the source (`BuiltinModPackSource`).
    FabricBuiltIn { automatic: bool, fabric: FabricBuiltIn },
}

impl PackSource {
    fn decoration(self) -> Tag {
        let (key, arguments) = match self {
            PackSource::BuiltIn | PackSource::ModBuiltIn { .. } => ("pack.source.builtin", Vec::new()),
            PackSource::Feature => ("pack.source.feature", Vec::new()),
            PackSource::World => ("pack.source.world", Vec::new()),
            PackSource::Mod => ("pack.source.fabricmod", Vec::new()),
            PackSource::FabricBuiltIn { fabric, .. } => ("pack.source.builtinMod", vec![Tag::String(fabric.mod_name.to_owned())]),
        };
        Text::translatable(key, arguments).into_tag()
    }

    pub fn adds_automatically(self) -> bool {
        match self {
            PackSource::Feature => false,
            PackSource::ModBuiltIn { automatic } | PackSource::FabricBuiltIn { automatic, .. } => automatic,
            PackSource::BuiltIn | PackSource::World | PackSource::Mod => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
}

impl Position {
    pub fn insert(self, selected: &mut Vec<String>, id: String) {
        match self {
            Position::Top => selected.push(id),
            Position::Bottom => selected.insert(0, id),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Contents {
    BuiltIn(&'static [PackFile]),
    Mod(&'static ModPack),
    ModBuiltIn(&'static [ModFile]),
    Folder { root: PathBuf, overlays: Vec<String> },
    Zip { file: PathBuf, overlays: Vec<String> },
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub id: String,
    title: Tag,
    description: Tag,
    pub source: PackSource,
    pub compatible: bool,
    pub features: Features,
    pub position: Position,
    pub contents: Contents,
}

impl Pack {
    /// Fabric API's hidden packs (`FabricPack.fabric$isHidden`): its mod packs, which follow vanilla in and out and
    /// cannot be enabled or disabled by hand.
    pub fn hidden(&self) -> bool {
        self.source == PackSource::Mod
    }

    pub fn listed(&self) -> String {
        if self.compatible {
            return self.id.clone();
        }
        format!("{} (incompatible)", self.id)
    }

    pub fn chat_link(&self, enabled: bool) -> Tag {
        let decorated = Text::translatable(
            NAME_AND_SOURCE,
            vec![
                Tag::String(self.id.clone()),
                self.source.decoration(),
            ],
        );
        // Fabric's mod pack source decorates without vanilla's gray.
        let decorated = if self.source == PackSource::Mod { decorated } else { decorated.color("gray") }.into_tag();
        let hover = Text::empty()
            .append(self.title.clone())
            .append(Tag::String("\n".to_owned()))
            .append(self.description.clone())
            .into_tag();
        Text::translatable(SQUARE_BRACKETS, vec![decorated])
            .color(if enabled { "green" } else { "red" })
            .insertion(&escape_if_required(&self.id))
            .hover_text(hover)
            .into_tag()
    }
}

pub fn escape_if_required(text: &str) -> String {
    let unquoted = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'));
    if unquoted {
        return text.to_owned();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        if c == '\\' || c == '"' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

pub struct PackRepository {
    folder: PathBuf,
    validator: DirectoryValidator,
    available: BTreeMap<String, Pack>,
    selected: Vec<String>,
}

impl PackRepository {
    pub fn new(world_dir: &Path, validator: DirectoryValidator) -> PackRepository {
        PackRepository {
            folder: world_dir.join(&PACKS.folder),
            validator,
            available: BTreeMap::new(),
            selected: Vec::new(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn reload(&mut self) {
        let current = std::mem::take(&mut self.selected);
        self.available = discover::discover(&self.folder, &self.validator);
        self.set_selected(&current);
    }

    pub fn set_selected(&mut self, ids: &[String]) {
        self.selected = ids.iter().filter(|id| self.available.contains_key(*id)).cloned().collect();
        self.place_hidden();
    }

    /// Fabric API's `ModPackResourcesUtil.refreshAutoEnabledPacks`, run whenever the selection is rebuilt: hidden packs
    /// are taken out, then all of them go right after vanilla, in id order, if vanilla is selected. Without hidden packs
    /// the selection is unchanged.
    fn place_hidden(&mut self) {
        let hidden: Vec<String> = self.available.values().filter(|pack| pack.hidden()).map(|pack| pack.id.clone()).collect();
        if hidden.is_empty() {
            return;
        }
        self.selected.retain(|id| !hidden.contains(id));
        if let Some(vanilla) = self.selected.iter().position(|id| *id == PACKS.vanilla_id) {
            self.selected.splice(vanilla + 1..vanilla + 1, hidden);
        }
    }

    pub fn available(&self) -> impl Iterator<Item = &Pack> {
        self.available.values()
    }

    pub fn available_ids(&self) -> impl Iterator<Item = &str> {
        self.available.keys().map(String::as_str)
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.available.get(id)
    }

    pub fn selected_ids(&self) -> &[String] {
        &self.selected
    }

    pub fn selected(&self) -> Vec<&Pack> {
        self.selected.iter().filter_map(|id| self.available.get(id)).collect()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|known| known == id)
    }

    pub fn requested_features(&self) -> Features {
        self.selected().iter().fold(Features::default(), |features, pack| features.join(pack.features))
    }

    pub fn disabled_ids(&self) -> Vec<String> {
        self.available.keys().filter(|id| !self.is_selected(id)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str, source: PackSource) -> Pack {
        Pack {
            id: id.to_owned(),
            title: Tag::String(id.to_owned()),
            description: Tag::String(String::new()),
            source,
            compatible: true,
            features: Features::default(),
            position: Position::Top,
            contents: Contents::BuiltIn(&[]),
        }
    }

    fn repository(packs: &[(&str, PackSource)]) -> PackRepository {
        let mut repository = PackRepository::new(Path::new("world"), DirectoryValidator::read(Path::new(".")));
        repository.available = packs.iter().map(|(id, source)| ((*id).to_owned(), pack(id, *source))).collect();
        repository
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn mod_packs_follow_vanilla_in_id_order() {
        let mut repository = repository(&[
            ("vanilla", PackSource::BuiltIn),
            ("fabric-convention-tags-v2", PackSource::Mod),
            ("copper_rails", PackSource::Mod),
            ("file/extra", PackSource::World),
        ]);
        repository.set_selected(&ids(&["file/extra", "fabric-convention-tags-v2", "vanilla"]));
        assert_eq!(repository.selected_ids(), ids(&["file/extra", "vanilla", "copper_rails", "fabric-convention-tags-v2"]));
        repository.set_selected(&ids(&["file/extra"]));
        assert_eq!(repository.selected_ids(), ids(&["file/extra"]), "without vanilla, no mod pack");
    }

    #[test]
    fn a_pack_registered_through_fabric_names_its_mod() {
        let fabric = FabricBuiltIn { mod_name: "Better End", version: "26.401.4" };
        let source = PackSource::FabricBuiltIn { automatic: false, fabric };
        let expected = Text::translatable("pack.source.builtinMod", vec![Tag::String("Better End".to_owned())]).into_tag();
        assert_eq!(source.decoration(), expected);
        assert!(!source.adds_automatically());
        assert!(!pack("betterend:nourish_extensions", source).hidden(), "players can turn it on");
    }

    #[test]
    fn without_mod_packs_the_selection_is_kept() {
        let mut repository = repository(&[("vanilla", PackSource::BuiltIn), ("file/extra", PackSource::World)]);
        repository.set_selected(&ids(&["file/extra", "vanilla"]));
        assert_eq!(repository.selected_ids(), ids(&["file/extra", "vanilla"]));
    }
}
