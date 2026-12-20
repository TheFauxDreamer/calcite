//! Fabric's registry sync, for a modpack build of the server (`CALCITE_MODPACK`, see `crates/vanilla`).
//!
//! A Fabric client numbers the blocks and items its mods add in the order it registered them. Fabric API's server
//! tells it the server's numbers before vanilla's configuration starts, and turns away clients that cannot take them.
//! This does the same whenever the build has entries outside the vanilla namespaces in a registry Fabric syncs, with
//! the numbers the modded Fabric server had when the build's data was extracted. A vanilla build never starts it.
//!
//! The steps, as `ServerConfigurationNetworkAddon` and `RegistrySyncManager` take them (docs/MODDED-CONTENT.md):
//! 1. the server sends `minecraft:register` with the channels it receives, then a ping with Fabric's id;
//! 2. a Fabric client answers with its own `minecraft:register`; a vanilla client only answers the ping, and is
//!    disconnected with Fabric's message;
//! 3. the server sends `fabric:registry/sync`, and the client answers `fabric:registry/sync/complete` once it has
//!    renumbered its registries;
//! 4. vanilla's configuration starts, with the packets held back until then.

use std::sync::LazyLock;

use calcite_nbt::{Compound, Tag};
use calcite_protocol::configuration::{self, Serverbound};
use calcite_protocol::custom_payload::{self, Payload};
use calcite_protocol::{Component, write_utf, write_varint};

const REGISTER: &str = "minecraft:register";
const SYNC: &str = "fabric:registry/sync";
const COMPLETE: &str = "fabric:registry/sync/complete";
/// The ping id Fabric API's server sends after its channel registration.
const PING_ID: i32 = 16_430_876;
/// Namespaces whose entries do not make a registry modded (`MappedRegistryMixin.VANILLA_NAMESPACES`).
const VANILLA_NAMESPACES: [&str; 2] = ["minecraft", "brigadier"];
const MAX_UTF: usize = 32767;
/// Namespaces the refusal names before it counts the rest.
const NAMESPACES_SHOWN: usize = 4;

/// The registries `FabricRegistryInit` marks as synced. Fabric sends those of them that have modded entries.
const SYNCED: [&str; 30] = [
    "minecraft:sound_event",
    "minecraft:fluid",
    "minecraft:mob_effect",
    "minecraft:block",
    "minecraft:entity_type",
    "minecraft:item",
    "minecraft:potion",
    "minecraft:particle_type",
    "minecraft:block_entity_type",
    "minecraft:custom_stat",
    "minecraft:command_argument_type",
    "minecraft:command_suggestion_type",
    "minecraft:context_key_set",
    "minecraft:menu",
    "minecraft:attribute",
    "minecraft:stat_type",
    "minecraft:villager_type",
    "minecraft:villager_profession",
    "minecraft:game_event",
    "minecraft:number_format_type",
    "minecraft:position_source_type",
    "minecraft:data_component_type",
    "minecraft:data_component_predicate_type",
    "minecraft:map_decoration_type",
    "minecraft:consume_effect_type",
    "minecraft:recipe_display",
    "minecraft:slot_display",
    "minecraft:recipe_book_category",
    "minecraft:point_of_interest_type",
    "minecraft:debug_subscription",
];

struct Plan {
    opening: [Vec<u8>; 2],
    sync: Vec<u8>,
    /// The mods' namespaces, sorted, for the refusal.
    namespaces: Vec<String>,
}

static PLAN: LazyLock<Option<Plan>> = LazyLock::new(|| {
    let plan = plan()?;
    custom_payload::keep_configuration_channels(vec![REGISTER.to_owned(), COMPLETE.to_owned()]);
    Some(plan)
});

/// Where a connection is in the handshake.
#[derive(Debug, Default)]
pub(super) struct Handshake {
    syncing: bool,
    brand: Option<String>,
}

/// What the connection does with a configuration packet while the handshake runs.
pub(super) enum Step {
    /// Handle it as usual.
    Pass,
    /// It was the handshake's; nothing else to do.
    Handled,
    /// Send this packet.
    Send(&'static [u8]),
    /// The handshake is done: send the held-back packets and go on as usual.
    Release,
    /// Disconnect the client with this reason.
    Refuse(Component),
}

/// The packets that start the handshake, or `None` when the build has nothing Fabric would sync.
pub(super) fn opening() -> Option<&'static [Vec<u8>; 2]> {
    PLAN.as_ref().map(|plan| &plan.opening)
}

impl Handshake {
    pub(super) fn receive(&mut self, packet: &Serverbound) -> Step {
        let Some(plan) = PLAN.as_ref() else {
            return Step::Release;
        };
        match packet {
            Serverbound::CustomPayload(Payload::Brand(brand)) => {
                self.brand = Some(brand.clone());
                Step::Pass
            }
            Serverbound::CustomPayload(Payload::Kept { channel, data }) if channel == REGISTER => {
                if self.syncing {
                    return Step::Handled;
                }
                if channels(data).any(|registered| registered == SYNC) {
                    self.syncing = true;
                    Step::Send(&plan.sync)
                } else {
                    Step::Refuse(refusal(self.brand.as_deref(), &plan.namespaces))
                }
            }
            Serverbound::CustomPayload(Payload::Kept { channel, .. }) if channel == COMPLETE => {
                if self.syncing { Step::Release } else { Step::Handled }
            }
            Serverbound::CustomPayload(Payload::Kept { .. }) => Step::Handled,
            Serverbound::Pong if !self.syncing => Step::Refuse(refusal(self.brand.as_deref(), &plan.namespaces)),
            _ => Step::Pass,
        }
    }
}

/// The channel names in a `minecraft:register` payload: identifiers separated by zero bytes.
fn channels(data: &[u8]) -> impl Iterator<Item = &str> {
    data.split(|byte| *byte == 0).filter_map(|name| std::str::from_utf8(name).ok()).filter(|name| !name.is_empty())
}

fn plan() -> Option<Plan> {
    let mut synced: Vec<&'static calcite_data::Registry> = Vec::new();
    for name in SYNCED {
        if let Some(registry) = calcite_data::registry(name)
            && registry.entries.iter().any(|entry| !vanilla(entry))
            && !synced.iter().any(|known| known.name == registry.name)
        {
            synced.push(registry);
        }
    }
    if synced.is_empty() {
        return None;
    }
    let mut namespaces: Vec<String> = synced
        .iter()
        .flat_map(|registry| registry.entries.iter())
        .map(|entry| namespace(entry).to_owned())
        .filter(|namespace| namespace != "minecraft")
        .collect();
    namespaces.sort();
    namespaces.dedup();
    let mut register = Vec::new();
    register.extend_from_slice(COMPLETE.as_bytes());
    let opening = [
        configuration::custom_payload(REGISTER, &register).expect("the channel name is short"),
        configuration::ping(PING_ID),
    ];
    let sync = configuration::custom_payload(SYNC, &sync_payload(&synced)).expect("registry names are short");
    Some(Plan { opening, sync, namespaces })
}

fn vanilla(entry: &str) -> bool {
    VANILLA_NAMESPACES.contains(&namespace(entry))
}

fn namespace(entry: &str) -> &str {
    entry.split_once(':').map_or("minecraft", |(namespace, _)| namespace)
}

fn path(entry: &str) -> &str {
    entry.split_once(':').map_or(entry, |(_, path)| path)
}

/// `minecraft` is written as an empty namespace.
fn optimized(namespace: &str) -> &str {
    if namespace == "minecraft" { "" } else { namespace }
}

/// `RegistrySyncPayload.write`: registries grouped by namespace; in each, its entries grouped by namespace in the
/// order they first appear, as runs of consecutive raw ids.
fn sync_payload(registries: &[&'static calcite_data::Registry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut groups: Vec<(&str, Vec<&calcite_data::Registry>)> = Vec::new();
    for registry in registries {
        match groups.iter_mut().find(|(namespace, _)| *namespace == self::namespace(registry.name)) {
            Some((_, members)) => members.push(registry),
            None => groups.push((namespace(registry.name), vec![registry])),
        }
    }
    write_varint(&mut out, groups.len() as i32);
    for (namespace, members) in groups {
        utf(&mut out, optimized(namespace));
        write_varint(&mut out, members.len() as i32);
        for registry in members {
            utf(&mut out, path(registry.name));
            out.push(0);
            let mut by_namespace: Vec<(&str, Vec<(usize, &str)>)> = Vec::new();
            for (id, entry) in registry.entries.iter().enumerate() {
                match by_namespace.iter_mut().find(|(known, _)| *known == self::namespace(entry)) {
                    Some((_, ids)) => ids.push((id, entry)),
                    None => by_namespace.push((self::namespace(entry), vec![(id, entry)])),
                }
            }
            write_varint(&mut out, by_namespace.len() as i32);
            let mut last = 0usize;
            for (namespace, ids) in by_namespace {
                utf(&mut out, optimized(namespace));
                let mut bulks: Vec<&[(usize, &str)]> = Vec::new();
                let mut start = 0;
                for index in 1..=ids.len() {
                    if index == ids.len() || ids[index].0 != ids[index - 1].0 + 1 {
                        bulks.push(&ids[start..index]);
                        start = index;
                    }
                }
                write_varint(&mut out, bulks.len() as i32);
                for bulk in bulks {
                    write_varint(&mut out, (bulk[0].0 - last) as i32);
                    write_varint(&mut out, bulk.len() as i32);
                    for (id, entry) in bulk {
                        utf(&mut out, path(entry));
                        last = *id;
                    }
                }
            }
        }
    }
    out
}

fn utf(out: &mut Vec<u8>, text: &str) {
    write_utf(out, text, MAX_UTF).expect("registry names are short");
}

/// `RegistrySyncManager.getIncompatibleClientComponent`.
fn refusal(brand: Option<&str>, namespaces: &[String]) -> Component {
    let brand_text = if brand == Some("fabric") { "Fabric API" } else { "Fabric Loader and Fabric API" };
    let mut related = vec![text("The following registry entry namespaces may be related:\n\n", None)];
    for namespace in namespaces.iter().take(NAMESPACES_SHOWN) {
        related.push(text(namespace, Some("yellow")));
        related.push(text("\n", None));
    }
    if namespaces.len() > NAMESPACES_SHOWN {
        related.push(text(&format!("And {} more...", namespaces.len() - NAMESPACES_SHOWN), None));
    }
    let parts = vec![
        text("This server requires ", None),
        text(brand_text, Some("green")),
        text(" installed on your client!", None),
        text("\n", None),
        with_extra(related),
        text("\n", None),
        text("\n", None),
        text("Contact the server's administrator for more information!", Some("gold")),
    ];
    Component::Tag(with_extra(parts))
}

fn text(content: &str, color: Option<&str>) -> Tag {
    let mut compound = Compound::new();
    compound.insert("text".to_owned(), Tag::String(content.to_owned()));
    if let Some(color) = color {
        compound.insert("color".to_owned(), Tag::String(color.to_owned()));
    }
    Tag::Compound(compound)
}

/// The first part, with the others as its `extra`.
fn with_extra(mut parts: Vec<Tag>) -> Tag {
    let rest = parts.split_off(1);
    let Some(Tag::Compound(mut first)) = parts.pop() else {
        unreachable!("every part is a text compound");
    };
    first.insert("extra".to_owned(), Tag::List(rest));
    Tag::Compound(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `RegistrySyncPayload.read`, to check the payload decodes to every entry at its raw id.
    fn read(payload: &[u8]) -> Vec<(String, Vec<(String, usize)>)> {
        let mut reader = calcite_protocol::Reader::new(payload);
        let mut registries = Vec::new();
        let unoptimized = |namespace: String| if namespace.is_empty() { "minecraft".to_owned() } else { namespace };
        for _ in 0..reader.varint().unwrap() {
            let namespace = unoptimized(reader.utf(MAX_UTF).unwrap());
            for _ in 0..reader.varint().unwrap() {
                let name = format!("{namespace}:{}", reader.utf(MAX_UTF).unwrap());
                assert_eq!(reader.u8().unwrap(), 0);
                let mut entries = Vec::new();
                let mut last = 0usize;
                for _ in 0..reader.varint().unwrap() {
                    let entry_namespace = unoptimized(reader.utf(MAX_UTF).unwrap());
                    for _ in 0..reader.varint().unwrap() {
                        let diff = reader.varint().unwrap() as usize;
                        let size = reader.varint().unwrap() as usize;
                        let mut current = last + diff;
                        for index in 0..size {
                            if index > 0 {
                                current += 1;
                            }
                            entries.push((format!("{entry_namespace}:{}", reader.utf(MAX_UTF).unwrap()), current));
                        }
                        last = current;
                    }
                }
                registries.push((name, entries));
            }
        }
        assert_eq!(reader.remaining(), 0, "the payload has trailing bytes");
        registries
    }

    #[test]
    fn the_payload_lists_every_entry_at_its_raw_id() {
        let blocks = calcite_data::registry("minecraft:block").unwrap();
        let payload = sync_payload(&[blocks]);
        let decoded = read(&payload);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].0, "minecraft:block");
        let expected: Vec<(String, usize)> = blocks.entries.iter().enumerate().map(|(id, entry)| ((*entry).to_owned(), id)).collect();
        assert_eq!(decoded[0].1, expected);
    }

    #[test]
    fn a_vanilla_build_starts_no_handshake() {
        if calcite_data::registry("minecraft:block").unwrap().entries.iter().all(|entry| vanilla(entry)) {
            assert!(opening().is_none());
        }
    }

    #[test]
    fn registration_payloads_split_on_zero_bytes() {
        let names: Vec<&str> = channels(b"fabric:registry/sync\0c:version\0").collect();
        assert_eq!(names, vec!["fabric:registry/sync", "c:version"]);
    }

    #[test]
    fn the_refusal_reads_like_fabrics() {
        let namespaces: Vec<String> = ["a", "b", "c", "d", "e"].iter().map(|name| (*name).to_owned()).collect();
        let text = refusal(Some("vanilla"), &namespaces).plain_text();
        assert_eq!(
            text,
            "This server requires Fabric Loader and Fabric API installed on your client!\nThe following registry entry namespaces may be related:\n\na\nb\nc\nd\nAnd 1 more...\n\nContact the server's administrator for more information!"
        );
        assert!(refusal(Some("fabric"), &namespaces).plain_text().starts_with("This server requires Fabric API installed"));
    }
}
