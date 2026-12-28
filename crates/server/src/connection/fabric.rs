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
//!    answers once it has renumbered its registries, then WunderLib's join check (`modded::wunder_join`), which turns
//!    away clients that cannot take it;
//! 4. vanilla's configuration starts: brand, links and enabled features;
//! 5. the tasks added on `CONFIGURE`, ahead of vanilla's, in the order the Fabric server runs them: the accepted
//!    attachments request, `c:version`, `c:register` with the server's play channels, the custom ingredient protocol,
//!    and the settings mods sync through Forge Config API Port, which no client answers;
//! 6. vanilla's first task, the known packs, and the rest of vanilla's configuration.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::LazyLock;

use calcite_nbt::{Compound, Tag};
use calcite_protocol::configuration::{self, Serverbound};
use calcite_protocol::custom_payload::{self, Payload};
use calcite_protocol::{Component, DecodeError, Reader, write_utf, write_varint};
use tokio::time::Instant;

use crate::modded::wunder_join::{self, Outcome};
use crate::modded::aether;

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
/// The pieces of a packet too large for one, which a Fabric client only sends on channels made for that.
const SPLIT: &str = "fabric:split";
/// The largest packet put together again: `JoinCheckPayloads.MAX_BYTES`, the only such channels'.
const MAX_MERGED: usize = 4_194_304;
const MAX_UTF: usize = 32767;
/// Namespaces the refusal names before it counts the rest.
const NAMESPACES_SHOWN: usize = 4;

/// A configuration task: a packet on a channel the client must have registered, done when the client answers on
/// `answer`, or at once where there is none.
struct Task {
    channel: &'static str,
    /// Another channel the client must have registered too.
    also: Option<&'static str>,
    packet: Packet,
    answer: Option<&'static str>,
}

enum Packet {
    Same(Vec<u8>),
    /// Of the moment the client joins.
    Now(fn() -> Vec<u8>),
}

impl Packet {
    fn bytes(&'static self) -> Cow<'static, [u8]> {
        match self {
            Packet::Same(packet) => Cow::Borrowed(packet),
            Packet::Now(packet) => Cow::Owned(packet()),
        }
    }
}

struct Plan {
    opening: [Vec<u8>; 2],
    /// `BEFORE_CONFIGURE`: the mod protocol request, the registry sync, then WunderLib's join check.
    early: Vec<Task>,
    /// The channels WunderLib starts to listen on once the client has registered its own.
    announced: Vec<Vec<u8>>,
    /// `CONFIGURE`, in the order the Fabric server runs them.
    late: Vec<Task>,
    /// The mods' namespaces, sorted, for the refusal.
    namespaces: Vec<String>,
    /// Whether there is a registry sync, which a client must take or be refused.
    syncs: bool,
}

static PLAN: LazyLock<Option<Plan>> = LazyLock::new(|| {
    let plan = plan()?;
    let answers = plan.early.iter().chain(&plan.late).filter_map(|task| task.answer).map(str::to_owned);
    let others = [crate::modded::recipe_sync::SUPPORTED, wunder_join::FIELDS, SPLIT].map(str::to_owned);
    custom_payload::keep_configuration_channels(std::iter::once(REGISTER.to_owned()).chain(answers).chain(others).collect());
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
    join_check: Option<wunder_join::Exchange>,
    /// When the client must have answered the join check.
    deadline: Option<Instant>,
    /// The split packet being put together, and its size.
    merging: Option<(usize, Vec<u8>)>,
    player: Player,
}

/// Who joins, for what mods log about them.
#[derive(Default)]
pub(super) struct Player {
    pub name: String,
    pub thread: String,
}

/// What the connection does for a packet the handshake took.
pub(super) enum Out {
    Send(Cow<'static, [u8]>),
    /// Vanilla's configuration starts: the packets ahead of its first task, the brand, links and enabled features.
    Start,
    /// The handshake is done: vanilla's first task, the known packs, and on as usual.
    Finish,
    /// Disconnect the client with this reason.
    Refuse(Component),
    /// The client sent something unreadable.
    Fail(DecodeError),
}

/// The packets that start the handshake, or `None` when the build has nothing Fabric would sync.
pub(super) fn opening() -> Option<&'static [Vec<u8>; 2]> {
    PLAN.as_ref().map(|plan| &plan.opening)
}

impl Handshake {
    pub(super) fn of(player: Player) -> Handshake {
        Handshake { player, ..Handshake::default() }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// The client let the deadline pass.
    pub(super) fn time_out(&mut self) -> Option<Component> {
        self.deadline = None;
        self.join_check.as_mut().map(|check| check.time_out(&self.player.name, &self.player.thread))
    }

    /// `FabricPacketMerger`: the first piece starts with the whole packet's size.
    fn merge(&mut self, piece: &[u8]) -> Result<Option<Serverbound>, DecodeError> {
        let (size, mut merged) = match self.merging.take() {
            Some(merging) => merging,
            None => {
                let mut reader = Reader::new(piece);
                let size = usize::try_from(reader.varint()?).map_err(|_| DecodeError::TooLarge)?;
                if size > MAX_MERGED {
                    return Err(DecodeError::TooLarge);
                }
                let first = reader.rest();
                return self.grow(size, Vec::new(), first);
            }
        };
        merged.reserve(piece.len());
        self.grow(size, merged, piece)
    }

    fn grow(&mut self, size: usize, mut merged: Vec<u8>, piece: &[u8]) -> Result<Option<Serverbound>, DecodeError> {
        merged.extend_from_slice(piece);
        if merged.len() > size {
            return Err(DecodeError::TooLarge);
        }
        if merged.len() < size {
            self.merging = Some((size, merged));
            return Ok(None);
        }
        let mut reader = Reader::new(&merged);
        reader.varint()?;
        let channel = reader.identifier()?.to_string();
        Ok([wunder_join::REPLY, wunder_join::FIELDS].contains(&channel.as_str()).then(|| Serverbound::CustomPayload(Payload::Kept { channel, data: reader.rest().to_vec() })))
    }

    fn check_answer(&mut self, plan: &'static Plan, channel: &str, data: &[u8]) -> Vec<Out> {
        let Some(check) = &mut self.join_check else {
            return Vec::new();
        };
        let outcome = match check.answer(channel, data, &self.player.name, &self.player.thread) {
            Ok(outcome) => outcome,
            Err(error) => return vec![Out::Fail(error)],
        };
        let sent = |packet: Option<Vec<u8>>| packet.map(|packet| Out::Send(Cow::Owned(packet)));
        match outcome {
            Outcome::Passed => {
                (self.join_check, self.deadline) = (None, None);
                self.next(plan)
            }
            Outcome::Wait(packet) => {
                if packet.is_some() {
                    self.deadline = Some(Instant::now() + check.patience());
                }
                sent(packet).into_iter().collect()
            }
            Outcome::Refused(packet, reason) => sent(packet).into_iter().chain([Out::Refuse(reason)]).collect(),
        }
    }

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
                self.queue = plan.early.iter().filter(|task| task.channel == wunder_join::HELLO || sendable(&registered, task)).collect();
                self.registered = Some(registered);
                Some(self.begin(plan))
            }
            Serverbound::CustomPayload(Payload::Kept { channel, data }) if channel == SPLIT => Some(match self.merge(data) {
                Ok(Some(merged)) => return self.receive(&merged),
                Ok(None) => Vec::new(),
                Err(error) => vec![Out::Fail(error)],
            }),
            Serverbound::CustomPayload(Payload::Kept { channel, data }) if [wunder_join::REPLY, wunder_join::FIELDS].contains(&channel.as_str()) => {
                Some(self.check_answer(plan, channel, data))
            }
            Serverbound::CustomPayload(Payload::Kept { channel, .. }) => {
                if self.current.is_some_and(|task| task.answer == Some(channel.as_str())) {
                    return Some(self.next(plan));
                }
                Some(Vec::new())
            }
            // ServerConfigurationNetworkAddon.onPong: a client that registered nothing goes on without Fabric's tasks,
            // unless there is a registry sync it cannot take.
            Serverbound::Pong if self.registered.is_none() && plan.syncs => Some(vec![Out::Refuse(refusal(self.brand.as_deref(), &plan.namespaces))]),
            Serverbound::Pong if self.registered.is_none() => {
                self.registered = Some(Vec::new());
                Some(self.begin(plan))
            }
            _ => None,
        }
    }

    /// Fabric announces the channels WunderLib listens on for this one connection, then come the tasks.
    fn begin(&mut self, plan: &'static Plan) -> Vec<Out> {
        plan.announced.iter().map(|packet| Out::Send(Cow::Borrowed(packet.as_slice()))).chain(self.next(plan)).collect()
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
        self.current = None;
        while let Some(task) = self.queue.pop_front() {
            if task.channel == wunder_join::HELLO {
                if !sendable(self.registered.as_deref().unwrap_or_default(), task) {
                    out.push(Out::Refuse(wunder_join::Exchange::refuse(&self.player.name, &self.player.thread)));
                    return out;
                }
                let check = self.join_check.insert(wunder_join::Exchange::default());
                self.deadline = Some(Instant::now() + check.patience());
            }
            out.push(Out::Send(task.packet.bytes()));
            if task.answer.is_some() {
                self.current = Some(task);
                return out;
            }
        }
        out.push(Out::Finish);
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
    // The registries RegistrySyncManager.createAndPopulateRegistryMap gives on the modpack's Fabric server, in its
    // order: every registry marked synced, mods' own included, that has modded entries.
    let synced: Vec<&'static calcite_data::Registry> = calcite_data::fabric_synced_registries()
        .iter()
        .map(|name| calcite_data::registry(name).unwrap_or_else(|| panic!("Fabric syncs {name}, which the build lacks")))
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
    let payload = |channel: &str, data: &[u8]| Packet::Same(configuration::custom_payload(channel, data).expect("channel names are short"));
    let mut early = vec![Task { channel: MOD_PROTOCOL_REQUEST, also: None, packet: payload(MOD_PROTOCOL_REQUEST, mod_protocol_request), answer: Some(MOD_PROTOCOL_RESPONSE) }];
    // RegistrySyncManager.configureClient sends nothing when no synced registry has modded entries.
    let syncs = !synced.is_empty();
    if syncs {
        early.push(Task { channel: SYNC, also: None, packet: payload(SYNC, &sync_payload(&synced)), answer: Some(COMPLETE) });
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
    let mut late = vec![
        Task { channel: ACCEPTED_ATTACHMENTS, also: None, packet: payload(ACCEPTED_ATTACHMENTS, &[]), answer: Some(ACCEPTED_ATTACHMENTS) },
        Task { channel: COMMON_VERSION, also: None, packet: payload(COMMON_VERSION, &versions), answer: Some(COMMON_VERSION) },
        Task { channel: COMMON_VERSION, also: Some(COMMON_REGISTER), packet: payload(COMMON_REGISTER, &register), answer: Some(COMMON_REGISTER) },
        Task { channel: CUSTOM_INGREDIENT, also: None, packet: payload(CUSTOM_INGREDIENT, &ingredients), answer: Some(CUSTOM_INGREDIENT) },
    ];
    let mut announced = Vec::new();
    if let Some(hello) = wunder_join::hello() {
        for channel in [wunder_join::REPLY, wunder_join::FIELDS] {
            announced.push(configuration::custom_payload(REGISTER, channel.as_bytes()).expect("the channel name is short"));
        }
        early.push(Task { channel: wunder_join::HELLO, also: None, packet: payload(wunder_join::HELLO, &hello), answer: Some(wunder_join::REPLY) });
    }
    if aether::present() {
        late.push(Task { channel: aether::config::SYNC, also: None, packet: Packet::Now(aether_settings), answer: None });
    }
    Some(Plan { opening, early, announced, late, namespaces, syncs })
}

fn aether_settings() -> Vec<u8> {
    configuration::custom_payload(aether::config::SYNC, &aether::config::synced()).expect("the channel name is short")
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
                        let diff = reader.varint().unwrap() as isize;
                        let size = reader.varint().unwrap() as usize;
                        let mut current = last.checked_add_signed(diff).unwrap();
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
        let mut decoded = read(&payload);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].0, "minecraft:block");
        // Mods that register blocks in turns have theirs grouped by namespace.
        decoded[0].1.sort_unstable_by_key(|&(_, id)| id);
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
            // The channels WunderLib adds are announced ahead of the tasks.
            .filter(|out| !matches!(out, Out::Send(packet) if PLAN.as_ref().is_some_and(|plan| plan.announced.iter().any(|known| known.as_slice() == &**packet))))
            .map(|out| match out {
                Out::Send(packet) => {
                    let mut reader = calcite_protocol::Reader::new(&packet);
                    reader.varint().unwrap();
                    reader.utf(MAX_UTF).unwrap()
                }
                Out::Start => "start".to_owned(),
                Out::Finish => "finish".to_owned(),
                Out::Refuse(_) => "refuse".to_owned(),
                Out::Fail(_) => "fail".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_fabric_client_gets_every_task_in_the_fabric_servers_order() {
        if !syncs() {
            return;
        }
        let mut handshake = Handshake::default();
        let client = [SYNC, COMMON_VERSION, COMMON_REGISTER, CUSTOM_INGREDIENT, MOD_PROTOCOL_REQUEST, ACCEPTED_ATTACHMENTS, wunder_join::HELLO];
        assert_eq!(shown(handshake.receive(&register(&client))), [MOD_PROTOCOL_REQUEST]);
        assert_eq!(shown(handshake.receive(&answer(MOD_PROTOCOL_RESPONSE))), [SYNC]);
        let mut after_sync = shown(handshake.receive(&answer(COMPLETE)));
        if let Some(mut same) = wunder_join::hello() {
            assert_eq!(after_sync, [wunder_join::HELLO]);
            assert!(handshake.deadline().is_some());
            same.push(0);
            after_sync = shown(handshake.receive(&Serverbound::CustomPayload(Payload::Kept { channel: wunder_join::REPLY.to_owned(), data: same })));
            assert!(handshake.deadline().is_none());
        }
        assert_eq!(after_sync, ["start", ACCEPTED_ATTACHMENTS]);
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
        let after = shown(handshake.receive(&answer(COMPLETE)));
        if wunder_join::hello().is_some() { assert_eq!(after, ["refuse"]) } else { assert_eq!(after, ["start", "finish"]) }
    }

    #[test]
    fn split_packets_are_put_together_again() {
        let mut whole = Vec::new();
        write_varint(&mut whole, 7);
        write_utf(&mut whole, wunder_join::FIELDS, MAX_UTF).unwrap();
        whole.extend_from_slice(&[1, 2, 3, 4]);
        let mut first = Vec::new();
        write_varint(&mut first, whole.len() as i32);
        first.extend_from_slice(&whole[..10]);
        let mut handshake = Handshake::default();
        assert!(handshake.merge(&first).unwrap().is_none());
        let Some(Serverbound::CustomPayload(Payload::Kept { channel, data })) = handshake.merge(&whole[10..]).unwrap() else {
            panic!("the last piece completes the packet");
        };
        assert_eq!((channel.as_str(), data), (wunder_join::FIELDS, vec![1, 2, 3, 4]));
        assert!(handshake.merge(&[255, 255, 255, 127]).is_err(), "too large");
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
