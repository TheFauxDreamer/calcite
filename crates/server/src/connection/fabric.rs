//! Fabric API's configuration handshake, for a modpack build of the server (`CALCITE_MODPACK`, see `crates/vanilla`).
//!
//! A Fabric client numbers the blocks and items its mods add in the order it registered them. Fabric API's server
//! tells it the server's numbers before vanilla's configuration starts, and turns away clients that cannot take them.
//! This does the same whenever the build has entries outside the vanilla namespaces in a registry Fabric syncs, with
//! the numbers the modded Fabric server had when the build's data was extracted. A vanilla build never starts it.
//!
//! The steps, as `ServerConfigurationNetworkAddon` and the tasks Fabric API's modules add take them
//! (docs/MODDED-CONTENT.md). Each task goes only to a client that registered its channel, as Fabric's `canSend`:
//! 1. the server sends `minecraft:register` with the channels it receives, then a ping with Fabric's id;
//! 2. a Fabric client answers with its own `minecraft:register`; a vanilla client only answers the ping, and is
//!    disconnected with Fabric's message;
//! 3. the early tasks (`BEFORE_CONFIGURE`): the mod protocol request, then `fabric:registry/sync`, which the client
//!    answers once it has renumbered its registries;
//! 4. vanilla's configuration starts: brand, links and enabled features;
//! 5. the tasks added on `CONFIGURE`, ahead of vanilla's, in the order the Fabric server runs them: the accepted
//!    attachments request, `c:version`, `c:register` with the server's play channels, and the custom ingredient
//!    protocol;
//! 6. vanilla's first task, the known packs, and the rest of vanilla's configuration.

use std::collections::VecDeque;
use std::sync::LazyLock;

use calcite_nbt::{Compound, Tag};
use calcite_protocol::configuration::{self, Serverbound};
use calcite_protocol::custom_payload::{self, Payload};
use calcite_protocol::{Component, write_utf, write_varint};

const REGISTER: &str = "minecraft:register";
const SYNC: &str = "fabric:registry/sync";
const COMPLETE: &str = "fabric:registry/sync/complete";
const MOD_PROTOCOL_REQUEST: &str = "fabric:mod_protocol/request/v1";
const MOD_PROTOCOL_RESPONSE: &str = "fabric:mod_protocol/response/v1";
const COMMON_VERSION: &str = "c:version";
const COMMON_REGISTER: &str = "c:register";
const CUSTOM_INGREDIENT: &str = "fabric:custom_ingredient_sync";
const ACCEPTED_ATTACHMENTS: &str = "fabric:accepted_attachments_v1";
/// The common packet versions Fabric API supports (`CommonPacketsImpl.SUPPORTED_COMMON_PACKET_VERSIONS`); the only
/// one, 1, is the one a client and the server agree on.
const COMMON_VERSIONS: [i32; 1] = [1];
const PLAY_PROTOCOL: &str = "play";
/// `CustomIngredientSync.PROTOCOL_VERSION_1`.
const CUSTOM_INGREDIENT_PROTOCOL: i32 = 1;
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

/// A configuration task: a packet on a channel the client must have registered, done when the client answers on
/// `answer`.
struct Task {
    channel: &'static str,
    /// Another channel the client must have registered too.
    also: Option<&'static str>,
    packet: Vec<u8>,
    answer: &'static str,
}

struct Plan {
    opening: [Vec<u8>; 2],
    /// `BEFORE_CONFIGURE`: the mod protocol request, then the registry sync.
    early: Vec<Task>,
    /// `CONFIGURE`, in the order the Fabric server runs them.
    late: Vec<Task>,
    /// The mods' namespaces, sorted, for the refusal.
    namespaces: Vec<String>,
    /// Whether there is a registry sync, which a client must take or be refused.
    syncs: bool,
}

static PLAN: LazyLock<Option<Plan>> = LazyLock::new(|| {
    let plan = plan()?;
    let answers = plan.early.iter().chain(&plan.late).map(|task| task.answer.to_owned());
    custom_payload::keep_configuration_channels(std::iter::once(REGISTER.to_owned()).chain(answers).collect());
    Some(plan)
});

/// Where a connection is in the handshake.
#[derive(Default)]
pub(super) struct Handshake {
    brand: Option<String>,
    /// The channels the client registered, once it answered.
    registered: Option<Vec<String>>,
    current: Option<&'static Task>,
    queue: VecDeque<&'static Task>,
    started: bool,
}

/// What the connection does for a packet the handshake took.
pub(super) enum Out {
    Send(&'static [u8]),
    /// Vanilla's configuration starts: the packets ahead of its first task, the brand, links and enabled features.
    Start,
    /// The handshake is done: vanilla's first task, the known packs, and on as usual.
    Finish,
    /// Disconnect the client with this reason.
    Refuse(Component),
}

/// The packets that start the handshake, or `None` when the build has nothing Fabric would sync.
pub(super) fn opening() -> Option<&'static [Vec<u8>; 2]> {
    PLAN.as_ref().map(|plan| &plan.opening)
}

impl Handshake {
    /// What to do for a configuration packet, or `None` when it is not the handshake's and goes on as usual.
    pub(super) fn receive(&mut self, packet: &Serverbound) -> Option<Vec<Out>> {
        let Some(plan) = PLAN.as_ref() else {
            return Some(vec![Out::Start, Out::Finish]);
        };
        match packet {
            Serverbound::CustomPayload(Payload::Brand(brand)) => {
                self.brand = Some(brand.clone());
                None
            }
            Serverbound::CustomPayload(Payload::Kept { channel, data }) if channel == REGISTER => {
                if self.registered.is_some() {
                    return Some(Vec::new());
                }
                let registered: Vec<String> = channels(data).map(str::to_owned).collect();
                if plan.syncs && !registered.iter().any(|channel| channel == SYNC) {
                    return Some(vec![Out::Refuse(refusal(self.brand.as_deref(), &plan.namespaces))]);
                }
                self.queue = plan.early.iter().filter(|task| sendable(&registered, task)).collect();
                self.registered = Some(registered);
                Some(self.next(plan))
            }
            Serverbound::CustomPayload(Payload::Kept { channel, .. }) => {
                if self.current.is_some_and(|task| task.answer == channel) {
                    return Some(self.next(plan));
                }
                Some(Vec::new())
            }
            // ServerConfigurationNetworkAddon.onPong: a client that registered nothing goes on without Fabric's tasks,
            // unless there is a registry sync it cannot take.
            Serverbound::Pong if self.registered.is_none() && plan.syncs => Some(vec![Out::Refuse(refusal(self.brand.as_deref(), &plan.namespaces))]),
            Serverbound::Pong if self.registered.is_none() => {
                self.registered = Some(Vec::new());
                Some(self.next(plan))
            }
            _ => None,
        }
    }

    /// Starts the next task. After the early ones vanilla's configuration starts and the late ones follow; after those
    /// the handshake is done.
    fn next(&mut self, plan: &'static Plan) -> Vec<Out> {
        let mut out = Vec::new();
        if self.queue.is_empty() && !self.started {
            self.started = true;
            out.push(Out::Start);
            let registered = self.registered.as_deref().unwrap_or_default();
            self.queue = plan.late.iter().filter(|task| sendable(registered, task)).collect();
        }
        self.current = self.queue.pop_front();
        match self.current {
            Some(task) => out.push(Out::Send(&task.packet)),
            None => out.push(Out::Finish),
        }
        out
    }
}

/// `ServerConfigurationNetworking.canSend`: the client registered the task's channels.
fn sendable(registered: &[String], task: &Task) -> bool {
    std::iter::once(task.channel).chain(task.also).all(|channel| registered.iter().any(|known| known == channel))
}

/// The channel names in a `minecraft:register` payload: identifiers separated by zero bytes.
fn channels(data: &[u8]) -> impl Iterator<Item = &str> {
    data.split(|byte| *byte == 0).filter_map(|name| std::str::from_utf8(name).ok()).filter(|name| !name.is_empty())
}

fn plan() -> Option<Plan> {
    // RegistrySyncManager.createAndPopulateRegistryMap walks BuiltInRegistries.REGISTRY.keySet(): a HashMap of every
    // built-in registry's id, filled in the order they register.
    let all = calcite_data::built_in_registries();
    let hashes: Vec<i32> = all.iter().map(|registry| calcite_java::identifier_hash(registry.name)).collect();
    let synced: Vec<&'static calcite_data::Registry> = calcite_java::hash_map_order(&hashes)
        .into_iter()
        .map(|index| &all[index])
        .filter(|registry| SYNCED.contains(&registry.name) && registry.entries.iter().any(|entry| !vanilla(entry)))
        .collect();
    // A modpack build stands in for a Fabric server, which always shakes hands; a vanilla build never does.
    if !calcite_data::modpack_build() && synced.is_empty() {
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
    let (configuration_channels, play_channels, mod_protocol_request) = calcite_data::fabric_channels();
    let opening = [
        configuration::custom_payload(REGISTER, configuration_channels.join("\0").as_bytes()).expect("the channel name is short"),
        configuration::ping(PING_ID),
    ];
    let payload = |channel: &str, data: &[u8]| configuration::custom_payload(channel, data).expect("channel names are short");
    let mut early = vec![Task { channel: MOD_PROTOCOL_REQUEST, also: None, packet: payload(MOD_PROTOCOL_REQUEST, mod_protocol_request), answer: MOD_PROTOCOL_RESPONSE }];
    // RegistrySyncManager.configureClient sends nothing when no synced registry has modded entries.
    let syncs = !synced.is_empty();
    if syncs {
        early.push(Task { channel: SYNC, also: None, packet: payload(SYNC, &sync_payload(&synced)), answer: COMPLETE });
    }
    let mut versions = Vec::new();
    write_varint(&mut versions, COMMON_VERSIONS.len() as i32);
    for version in COMMON_VERSIONS {
        write_varint(&mut versions, version);
    }
    let mut register = Vec::new();
    write_varint(&mut register, COMMON_VERSIONS[0]);
    utf(&mut register, PLAY_PROTOCOL);
    write_varint(&mut register, play_channels.len() as i32);
    for channel in play_channels {
        utf(&mut register, channel);
    }
    let mut ingredients = Vec::new();
    write_varint(&mut ingredients, CUSTOM_INGREDIENT_PROTOCOL);
    let late = vec![
        Task { channel: ACCEPTED_ATTACHMENTS, also: None, packet: payload(ACCEPTED_ATTACHMENTS, &[]), answer: ACCEPTED_ATTACHMENTS },
        Task { channel: COMMON_VERSION, also: None, packet: payload(COMMON_VERSION, &versions), answer: COMMON_VERSION },
        Task { channel: COMMON_VERSION, also: Some(COMMON_REGISTER), packet: payload(COMMON_REGISTER, &register), answer: COMMON_REGISTER },
        Task { channel: CUSTOM_INGREDIENT, also: None, packet: payload(CUSTOM_INGREDIENT, &ingredients), answer: CUSTOM_INGREDIENT },
    ];
    Some(Plan { opening, early, late, namespaces, syncs })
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
        if !calcite_data::modpack_build() {
            assert!(opening().is_none());
        }
    }

    fn syncs() -> bool {
        PLAN.as_ref().is_some_and(|plan| plan.syncs)
    }

    fn register(channels: &[&str]) -> Serverbound {
        Serverbound::CustomPayload(Payload::Kept { channel: REGISTER.to_owned(), data: channels.join("\0").into_bytes() })
    }

    fn answer(channel: &str) -> Serverbound {
        Serverbound::CustomPayload(Payload::Kept { channel: channel.to_owned(), data: Vec::new() })
    }

    /// What the handshake sends, as channel names, `start` and `finish`.
    fn shown(outs: Option<Vec<Out>>) -> Vec<String> {
        outs.expect("the handshake took the packet")
            .into_iter()
            .map(|out| match out {
                Out::Send(packet) => {
                    let mut reader = calcite_protocol::Reader::new(packet);
                    reader.varint().unwrap();
                    reader.utf(MAX_UTF).unwrap()
                }
                Out::Start => "start".to_owned(),
                Out::Finish => "finish".to_owned(),
                Out::Refuse(_) => "refuse".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_fabric_client_gets_every_task_in_the_fabric_servers_order() {
        if !syncs() {
            return;
        }
        let mut handshake = Handshake::default();
        let client = [SYNC, COMMON_VERSION, COMMON_REGISTER, CUSTOM_INGREDIENT, MOD_PROTOCOL_REQUEST, ACCEPTED_ATTACHMENTS];
        assert_eq!(shown(handshake.receive(&register(&client))), [MOD_PROTOCOL_REQUEST]);
        assert_eq!(shown(handshake.receive(&answer(MOD_PROTOCOL_RESPONSE))), [SYNC]);
        assert_eq!(shown(handshake.receive(&answer(COMPLETE))), ["start", ACCEPTED_ATTACHMENTS]);
        assert_eq!(shown(handshake.receive(&answer(ACCEPTED_ATTACHMENTS))), [COMMON_VERSION]);
        assert_eq!(shown(handshake.receive(&answer(COMMON_VERSION))), [COMMON_REGISTER]);
        assert_eq!(shown(handshake.receive(&answer(COMMON_REGISTER))), [CUSTOM_INGREDIENT]);
        assert_eq!(shown(handshake.receive(&answer(CUSTOM_INGREDIENT))), ["finish"]);
        assert!(handshake.receive(&Serverbound::Pong).is_none(), "a late pong goes on as usual");
    }

    #[test]
    fn a_client_that_takes_only_the_sync_gets_only_the_sync() {
        if !syncs() {
            return;
        }
        let mut handshake = Handshake::default();
        assert_eq!(shown(handshake.receive(&register(&[SYNC]))), [SYNC]);
        assert_eq!(shown(handshake.receive(&answer(COMMON_VERSION))), Vec::<String>::new(), "not its task");
        assert_eq!(shown(handshake.receive(&answer(COMPLETE))), ["start", "finish"]);
    }

    #[test]
    fn a_vanilla_client_is_refused() {
        if !syncs() {
            return;
        }
        assert_eq!(shown(Handshake::default().receive(&Serverbound::Pong)), ["refuse"]);
        assert_eq!(shown(Handshake::default().receive(&register(&[COMMON_VERSION]))), ["refuse"]);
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
