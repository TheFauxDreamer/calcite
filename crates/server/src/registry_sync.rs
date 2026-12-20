use std::collections::HashSet;

use calcite_protocol::EncodeError;
use calcite_protocol::configuration::{self, KnownPack};
use calcite_registries::{LoadedRegistry, pack_registries};

use crate::config::Configuration;

pub struct RegistrySync {
    pub start: Vec<Vec<u8>>,
    pub known_packs: Vec<KnownPack>,
    pub registries: Vec<Vec<u8>>,
    pub unknown_client: Vec<Vec<u8>>,
}

impl RegistrySync {
    pub fn build(settings: &Configuration, bug_report_link: Option<&str>, world: &[LoadedRegistry], offered: &[calcite_registries::KnownPack]) -> Result<RegistrySync, EncodeError> {
        let known_packs: Vec<KnownPack> = offered
            .iter()
            .map(|pack| KnownPack { namespace: pack.namespace.clone(), id: pack.id.clone(), version: pack.version.clone() })
            .collect();
        let features: Vec<&str> = settings.enabled_features.iter().map(String::as_str).collect();
        let mut start = vec![configuration::brand(&settings.client_brand)?];
        if let Some(link) = bug_report_link {
            start.push(configuration::bug_report_link(link)?);
        }
        start.push(configuration::update_enabled_features(&features)?);
        start.push(configuration::select_known_packs(&known_packs)?);
        let negotiated: HashSet<calcite_registries::KnownPack> = offered.iter().cloned().collect();
        let registries = encoded(world, &negotiated)?;
        let unknown_client = encoded(world, &HashSet::new())?;
        Ok(RegistrySync { start, known_packs, registries, unknown_client })
    }
}

impl RegistrySync {
    /// The packets vanilla's configuration starts with, ahead of its first task: brand, links and enabled features.
    pub fn opening(&self) -> &[Vec<u8>] {
        &self.start[..self.start.len() - 1]
    }

    /// Vanilla's first configuration task, the known packs, which `start` ends with.
    pub fn known_packs(&self) -> &[u8] {
        self.start.last().expect("the start ends with the known packs")
    }
}

fn encoded(world: &[LoadedRegistry], known: &HashSet<calcite_registries::KnownPack>) -> Result<Vec<Vec<u8>>, EncodeError> {
    pack_registries(world, known).iter().map(|registry| configuration::registry_data(registry.name, &registry.entries)).collect()
}
