use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::status::{ChunkStatus, Pyramid};

const BUILT_IN: &str = include_str!("../../../data/chunks.toml");
pub(super) const TICKET_TYPES: &str = "minecraft:ticket_type";
/// Ticket types vanilla does not have: the one mods load chunks with.
const CALCITE_TICKET_TYPES: [&str; 1] = ["calcite:mod_loading"];

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct File {
    levels: Levels,
    view: View,
    cache: Cache,
    tickets: BTreeMap<String, TicketType>,
    statuses: BTreeMap<String, StatusFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Levels {
    pub entity_ticking: u8,
    pub block_ticking: u8,
    pub full: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct View {
    pub min_distance: i32,
    pub max_distance: i32,
    pub spawn_distance: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Cache {
    pub stored_structure_chunks: usize,
}

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TicketType {
    #[serde(default)]
    pub timeout: i64,
    #[serde(default)]
    pub loads: bool,
    #[serde(default)]
    pub simulates: bool,
    #[serde(default)]
    pub expires_unloaded: bool,
    #[serde(default)]
    pub persists: bool,
    #[serde(default)]
    pub keeps_active: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct StatusFile {
    #[serde(default)]
    generation: Vec<RequirementFile>,
    #[serde(default)]
    write_radius: Option<u8>,
    #[serde(default)]
    loading: Vec<RequirementFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct RequirementFile {
    status: String,
    radius: u8,
}

pub struct Requirement {
    pub status: ChunkStatus,
    pub radius: u8,
}

pub struct ChunkRules {
    pub levels: Levels,
    pub view: View,
    pub cache: Cache,
    tickets: Vec<(&'static str, TicketType)>,
    pub generation: Pyramid,
    pub loading: Pyramid,
    pub max_level: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TicketKind(u8);

pub struct Kinds {
    pub player_spawn: TicketKind,
    pub spawn_search: TicketKind,
    pub player_loading: TicketKind,
    pub player_simulation: TicketKind,
    pub forced: TicketKind,
    pub portal: TicketKind,
    pub unknown: TicketKind,
    pub ender_pearl: TicketKind,
    pub dragon: TicketKind,
    /// A mod's chunk load (`calcite:mod_loading`).
    #[cfg_attr(not(feature = "mods"), allow(dead_code))]
    pub mod_loading: TicketKind,
}

pub static KINDS: LazyLock<Kinds> = LazyLock::new(|| Kinds {
    player_spawn: RULES.ticket_kind("minecraft:player_spawn"),
    spawn_search: RULES.ticket_kind("minecraft:spawn_search"),
    player_loading: RULES.ticket_kind("minecraft:player_loading"),
    player_simulation: RULES.ticket_kind("minecraft:player_simulation"),
    forced: RULES.ticket_kind("minecraft:forced"),
    portal: RULES.ticket_kind("minecraft:portal"),
    unknown: RULES.ticket_kind("minecraft:unknown"),
    ender_pearl: RULES.ticket_kind("minecraft:ender_pearl"),
    dragon: RULES.ticket_kind("minecraft:dragon"),
    mod_loading: RULES.ticket_kind("calcite:mod_loading"),
});

pub static RULES: LazyLock<ChunkRules> =
    LazyLock::new(|| ChunkRules::parse(BUILT_IN).expect("the built-in chunk rules are checked at startup"));

impl ChunkRules {
    pub fn check() -> Result<(), String> {
        ChunkRules::parse(BUILT_IN).map(|_| ()).map_err(|error| format!("data/chunks.toml: {error}"))
    }

    fn parse(text: &str) -> Result<ChunkRules, String> {
        ChunkStatus::check_registry()?;
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        let levels = file.levels;
        if !(levels.entity_ticking < levels.block_ticking && levels.block_ticking < levels.full) {
            return Err("levels must rise from entity-ticking to block-ticking to full".to_owned());
        }
        if !(1..=file.view.max_distance).contains(&file.view.min_distance) {
            return Err("view distances need 1 <= min <= max".to_owned());
        }
        if file.cache.stored_structure_chunks == 0 {
            return Err("cache.stored-structure-chunks must be above 0".to_owned());
        }
        let registry = calcite_data::registry(TICKET_TYPES).ok_or("there is no ticket type registry")?;
        let mut tickets = Vec::new();
        for &name in registry.entries {
            let kind = file.tickets.get(name).ok_or_else(|| format!("ticket type {name} is missing"))?;
            if kind.timeout < 0 {
                return Err(format!("ticket type {name} has a negative timeout"));
            }
            tickets.push((name, *kind));
        }
        // Calcite's own ticket types come after vanilla's, which they leave numbered as they are.
        for name in CALCITE_TICKET_TYPES {
            let kind = file.tickets.get(name).ok_or_else(|| format!("ticket type {name} is missing"))?;
            tickets.push((name, *kind));
        }
        if let Some(unknown) = file.tickets.keys().find(|name| registry.id_of(name).is_none() && !CALCITE_TICKET_TYPES.contains(&name.as_str())) {
            return Err(format!("{unknown} is not a ticket type"));
        }
        let mut generation = BTreeMap::new();
        let mut write_radii = BTreeMap::new();
        let mut loading = BTreeMap::new();
        for (name, status) in &file.statuses {
            let named = ChunkStatus::named(name).ok_or_else(|| format!("{name} is not a chunk status"))?;
            generation.insert(named, requirements(named, &status.generation)?);
            if let Some(radius) = status.write_radius {
                write_radii.insert(named, radius);
            }
            loading.insert(named, requirements(named, &status.loading)?);
        }
        if let Some(missing) = ChunkStatus::ALL.into_iter().find(|status| !generation.contains_key(status)) {
            return Err(format!("chunk status {} is missing", missing.name()));
        }
        let generation = Pyramid::build(&generation, &write_radii);
        let loading = Pyramid::build(&loading, &BTreeMap::new());
        let radius_around_full = generation.step_to(ChunkStatus::Full).accumulated.radius();
        let radius_around_full = u8::try_from(radius_around_full).map_err(|_| "the full step reaches too far")?;
        let max_level = levels
            .full
            .checked_add(radius_around_full)
            .filter(|level| *level < u8::MAX - 1)
            .ok_or("the levels around a full chunk overflow")?;
        Ok(ChunkRules {
            levels,
            view: file.view,
            cache: file.cache,
            tickets,
            generation,
            loading,
            max_level,
        })
    }

    pub fn full_dependency(&self, distance: i32) -> Option<ChunkStatus> {
        self.dependency(ChunkStatus::Full, distance)
    }

    pub fn dependency(&self, status: ChunkStatus, distance: i32) -> Option<ChunkStatus> {
        match distance {
            0 => Some(status),
            _ => self.generation.step_to(status).accumulated.at(distance),
        }
    }

    pub fn level_of(&self, status: ChunkStatus) -> u8 {
        let radius = self.generation.step_to(ChunkStatus::Full).accumulated.radius_of(status);
        self.levels.full + u8::try_from(radius).expect("the full step's reach fits a ticket level")
    }

    pub fn ticket_kind(&self, name: &str) -> TicketKind {
        let index = self
            .tickets
            .iter()
            .position(|(candidate, _)| *candidate == name)
            .unwrap_or_else(|| panic!("{name} is a ticket type"));
        TicketKind(index as u8)
    }

    pub fn ticket_named(&self, name: &str) -> Option<TicketKind> {
        self.tickets.iter().position(|(candidate, _)| *candidate == name).map(|index| TicketKind(index as u8))
    }

    pub fn ticket_name(&self, kind: TicketKind) -> &'static str {
        self.tickets[usize::from(kind.0)].0
    }

    pub fn ticket_type(&self, kind: TicketKind) -> &TicketType {
        &self.tickets[usize::from(kind.0)].1
    }

    pub fn is_loaded(&self, level: u8) -> bool {
        level <= self.max_level
    }

    pub fn is_full(&self, level: u8) -> bool {
        level <= self.levels.full
    }

    pub fn is_block_ticking(&self, level: u8) -> bool {
        level <= self.levels.block_ticking
    }

    pub fn is_entity_ticking(&self, level: u8) -> bool {
        level <= self.levels.entity_ticking
    }

    pub fn clamp_view_distance(&self, distance: i32) -> i32 {
        distance.clamp(self.view.min_distance, self.view.max_distance)
    }
}

fn requirements(status: ChunkStatus, file: &[RequirementFile]) -> Result<Vec<Requirement>, String> {
    file.iter()
        .map(|requirement| {
            let needed = ChunkStatus::named(&requirement.status)
                .ok_or_else(|| format!("{} is not a chunk status", requirement.status))?;
            if needed >= status {
                return Err(format!("{} can't need {}", status.name(), needed.name()));
            }
            Ok(Requirement {
                status: needed,
                radius: requirement.radius,
            })
        })
        .collect()
}
