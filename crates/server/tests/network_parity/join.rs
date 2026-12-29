mod comparison;
mod dispatch;

use std::collections::{BTreeMap, HashSet};
use std::env;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::configuration::serverbound as configuration_in;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::Intent;
use calcite_protocol::play::{self, Position};
use calcite_protocol::{Reader, login};

use super::clock;
use super::light_updates;
use super::entity_moves::Places;
use super::intention;
use super::login::Target;
use super::online::{Key, answer};
use super::normalize::{Chunk, MessageSignature, hex};
use super::raw::{Flags, Recording, Taken};
use super::stepping::Stepping;
use super::tape::records;
use super::waits::{JOIN, LOGIN_LIMIT, RESPONSE, STEP};
use super::window::{Wait, Window, never_came, never_stepped, SENT_AFTER_CLOSE, sent_after_close};

pub use comparison::{compare, compare_transcripts};
pub use dispatch::play_packet;

pub const SORTED_VALUES: &str = "sort values ";
pub const KEPT_INTERSECTIONS: &str = "keep intersections ";
const VIEW_DISTANCE: i8 = 7;
const SKIN_PARTS: u8 = 0x7f;
const TIMING_VARIABLE: &str = "PARITY_TIMING";

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Login,
    Configuration,
    Play,
}

#[derive(Default)]
pub struct Transcript {
    pub exact_pitches: bool,
    pub exact_items: bool,
    pub packets: Vec<String>,
    pub chunks: BTreeMap<(i32, i32), Chunk>,
    unconfirmed_teleport: Option<Vec<u8>>,
    defer_confirmation: bool,
    pub teleport: Option<(i32, Position)>,
    pub confirm_teleports: bool,
    pub confirm_on_chunk: Option<(i32, i32)>,
    pub mask_player_heads: bool,
    pub mask_mob_heads: bool,
    pub mask_hatched: bool,
    pub signatures: Vec<MessageSignature>,
    burst_blocks: Option<Vec<String>>,
    item_entities: HashSet<i32>,
    fresh_heads: HashSet<i32>,
    hatched_heads: HashSet<i32>,
    pub scattered_drops: bool,
    pub spawned: Vec<(i32, i32)>,
    pub mask_note_colors: bool,
    places: Places,
    pub state_id: i32,
    pub chunk_order: bool,
    batch: Vec<(i32, i32)>,
    chunk_steps: BTreeMap<(i32, i32), Option<usize>>,
    center: (i32, i32),
    pub hide_blocks: bool,
    pub hide_system_chat: bool,
    pub hide_player_chat: bool,
    pub container: i32,
    block_events: BTreeMap<Vec<u8>, Vec<u8>>,
    raw: Option<Recording>,
    pub masked_data: Option<u8>,
    pub dropped_data: Vec<u8>,
    pub hidden_movers: Vec<i32>,
    pub hidden_mover_kinds: Vec<i32>,
    pub flown: Vec<i32>,
    pub drifting_kinds: Vec<i32>,
    pub scattered_kinds: Vec<i32>,
    /// Leaves out where particles are, for those the server scatters with a random of its own.
    pub scattered_particles: bool,
    pub mask_trails: bool,
    pub mask_team_members: bool,
    pub mask_map_rotations: bool,
    pub mask_plant_ages: bool,
    /// Shows only what each block of a burst is in the end: how many ticks a burst takes differs from run to run.
    pub burst_outcomes: bool,
    pub mask_spawn_times: bool,
    pub mask_equipment: bool,
    pub hide_mover_gear: bool,
    pub hide_combat_end: bool,
    pub refreshed_effect: Option<i32>,
    pub pulsing_kinds: Vec<i32>,
    pub attributes_last: bool,
    pub unsettled_end_light: bool,
    /// Leaves out the light that changes in chunks already sent: it comes when the light engine gets to it.
    pub hide_light: bool,
    /// Leaves out what has been shown since this many packets, a sound whatever its pitch: for what a server goes on
    /// sending on its ticks, so that the step ends all the same.
    pub drop_repeats: Option<usize>,
    dimension: String,
    pub stepping: Stepping,
    pub time_syncs: u64,
    /// Payload channels on which a payload the same as the last one is left out: mods that resend on a wall clock.
    pub folded_payloads: Vec<&'static str>,
    /// The lines Forge Config API Port last sent of each settings file, sorted: it sends a file's sections in any order.
    settings: Vec<(String, Vec<Vec<u8>>)>,
    last_payloads: Vec<(String, Vec<u8>)>,
    /// Shows custom payloads a mod's way, its UUIDs by their order of appearance in `aliases`; `None` from it shows
    /// the bytes. Payloads seen while it is set are kept in `captured_payloads`.
    pub payload_view: Option<PayloadView>,
    pub aliases: Vec<u128>,
    pub captured_payloads: Vec<(String, Vec<u8>)>,
    /// The player's entity id on this server, from the login packet.
    pub own_id: i32,
}

pub type PayloadView = fn(&mut Vec<u128>, &str, &[u8]) -> Option<String>;

pub trait Replies {
    fn reply(&mut self, packet: &[u8]);
}

impl Replies for Client {
    fn reply(&mut self, packet: &[u8]) {
        self.send(packet).expect("the server takes replies");
    }
}

pub type Awaited = fn(&str) -> bool;

pub struct Session {
    client: Client,
    pub transcript: Transcript,
    open: bool,
    label: String,
    speed: u32,
    /// Set once a player of the pair could not join: the others then stop too.
    given_up: Arc<AtomicBool>,
}

impl Transcript {
    /// Moves the step's payloads on folded channels after its other packets, in their order: sent on a wall clock, they
    /// land between the step's other packets wherever the clock falls.
    fn move_folded_payloads_last(&mut self) {
        if self.folded_payloads.is_empty() {
            return;
        }
        let prefixes: Vec<String> = self
            .folded_payloads
            .iter()
            .map(|channel| {
                let mut prefix = Vec::new();
                calcite_protocol::write_varint(&mut prefix, calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
                calcite_protocol::write_utf(&mut prefix, channel, 32767).expect("short channel");
                hex(&prefix)
            })
            .collect();
        let start = self.current_step().map_or(0, |step| step + 1);
        let (payloads, rest): (Vec<String>, Vec<String>) = self.packets.drain(start..).partition(|entry| prefixes.iter().any(|prefix| entry.starts_with(prefix.as_str())));
        self.packets.extend(rest);
        self.packets.extend(payloads);
    }

    /// Whether a settings payload, given from its channel on, says what the last one for the same file said. Forge Config API Port writes a
    /// new settings file as the server starts, and tells whoever is in by the time its file watcher notices.
    pub fn repeats_settings(&mut self, mut payload: Reader) -> bool {
        if !payload.utf(32767).is_ok_and(|channel| channel == SETTINGS_CHANNEL) {
            return false;
        }
        let Ok(file) = payload.utf(32767) else {
            return false;
        };
        let mut lines: Vec<Vec<u8>> = payload.rest().split(|&byte| byte == b'\n').map(<[u8]>::to_vec).collect();
        lines.sort();
        match self.settings.iter_mut().find(|(known, _)| *known == file) {
            Some((_, last)) => std::mem::replace(last, lines) == *last,
            None => {
                self.settings.push((file, lines));
                false
            }
        }
    }

    /// Whether a clientbound custom payload, given whole, repeats the last one on a channel whose repeats are folded.
    pub fn repeats_payload(&mut self, packet: &[u8]) -> bool {
        if self.folded_payloads.is_empty() {
            return false;
        }
        let mut reader = Reader::new(packet);
        if reader.varint().is_err() {
            return false;
        }
        let Ok(channel) = reader.utf(32767) else {
            return false;
        };
        if !self.folded_payloads.contains(&channel.as_str()) {
            return false;
        }
        let data = reader.rest().to_vec();
        match self.last_payloads.iter_mut().find(|(known, _)| *known == channel) {
            Some((_, last)) if *last == data => true,
            Some((_, last)) => {
                *last = data;
                false
            }
            None => {
                self.last_payloads.push((channel, data));
                false
            }
        }
    }

    pub fn drops(&self) -> super::drops::Drops {
        match (self.exact_items, self.scattered_drops) {
            (true, _) => super::drops::Drops::Exact,
            (false, true) => super::drops::Drops::Scattered,
            (false, false) => super::drops::Drops::Placed,
        }
    }

    pub fn flags(&self) -> Flags {
        Flags {
            defer_confirmation: self.defer_confirmation,
            mask_player_heads: self.mask_player_heads,
            mask_mob_heads: self.mask_mob_heads,
            mask_hatched: self.mask_hatched,
            scattered_drops: self.scattered_drops,
            mask_note_colors: self.mask_note_colors,
            chunk_order: self.chunk_order,
            hide_blocks: self.hide_blocks,
            hide_system_chat: self.hide_system_chat,
            hide_player_chat: self.hide_player_chat,
            masked_data: self.masked_data,
            dropped_data: self.dropped_data.clone(),
            hidden_movers: self.hidden_movers.clone(),
            hidden_mover_kinds: self.hidden_mover_kinds.clone(),
            flown: self.flown.clone(),
            drifting_kinds: self.drifting_kinds.clone(),
            scattered_kinds: self.scattered_kinds.clone(),
            mask_trails: self.mask_trails,
            mask_team_members: self.mask_team_members,
            mask_map_rotations: self.mask_map_rotations,
            mask_plant_ages: self.mask_plant_ages,
            burst_outcomes: self.burst_outcomes,
            mask_spawn_times: self.mask_spawn_times,
            mask_equipment: self.mask_equipment,
            hide_mover_gear: self.hide_mover_gear,
            hide_combat_end: self.hide_combat_end,
            refreshed_effect: self.refreshed_effect,
            pulsing_kinds: self.pulsing_kinds.clone(),
            attributes_last: self.attributes_last,
            exact_pitches: self.exact_pitches,
            exact_items: self.exact_items,
            unsettled_end_light: self.unsettled_end_light,
            hide_light: self.hide_light,
            drop_repeats: self.drop_repeats,
        }
    }

    pub fn set_flags(&mut self, flags: Flags) {
        self.defer_confirmation = flags.defer_confirmation;
        self.mask_player_heads = flags.mask_player_heads;
        self.mask_mob_heads = flags.mask_mob_heads;
        self.mask_hatched = flags.mask_hatched;
        self.scattered_drops = flags.scattered_drops;
        self.mask_note_colors = flags.mask_note_colors;
        self.chunk_order = flags.chunk_order;
        self.hide_blocks = flags.hide_blocks;
        self.hide_system_chat = flags.hide_system_chat;
        self.hide_player_chat = flags.hide_player_chat;
        self.masked_data = flags.masked_data;
        self.dropped_data = flags.dropped_data;
        self.hidden_movers = flags.hidden_movers;
        self.hidden_mover_kinds = flags.hidden_mover_kinds;
        self.flown = flags.flown;
        self.drifting_kinds = flags.drifting_kinds;
        self.scattered_kinds = flags.scattered_kinds;
        self.mask_trails = flags.mask_trails;
        self.mask_team_members = flags.mask_team_members;
        self.mask_map_rotations = flags.mask_map_rotations;
        self.mask_plant_ages = flags.mask_plant_ages;
        self.burst_outcomes = flags.burst_outcomes;
        self.mask_spawn_times = flags.mask_spawn_times;
        self.mask_equipment = flags.mask_equipment;
        self.hide_mover_gear = flags.hide_mover_gear;
        self.hide_combat_end = flags.hide_combat_end;
        self.refreshed_effect = flags.refreshed_effect;
        self.pulsing_kinds = flags.pulsing_kinds;
        self.attributes_last = flags.attributes_last;
        self.exact_pitches = flags.exact_pitches;
        self.exact_items = flags.exact_items;
        self.unsettled_end_light = flags.unsettled_end_light;
        self.hide_light = flags.hide_light;
        self.drop_repeats = flags.drop_repeats;
    }

    pub fn note(&mut self, note: String) {
        self.record(Taken::Note(note.clone()));
        self.push_note(note);
    }

    pub fn push_note(&mut self, note: String) {
        if let Some(prefixes) = note.strip_prefix(SORTED_VALUES) {
            self.sort_step_values(&prefixes.split(',').collect::<Vec<_>>());
            return;
        }
        if let Some(rule) = note.strip_prefix(KEPT_INTERSECTIONS) {
            let [id, subscription, once] = rule.split(',').collect::<Vec<_>>()[..] else {
                panic!("an intersection rule is an id, a subscription and whether each is kept once");
            };
            self.keep_step_intersections(id, subscription, once == "once");
            return;
        }
        if note.starts_with("step ") {
            self.hatched_heads.clear();
        }
        if note.starts_with("step ") {
            self.move_folded_payloads_last();
        }
        if self.attributes_last && note.starts_with("step ") {
            let start = self.current_step().map_or(0, |step| step + 1);
            let (mut attributes, rest): (Vec<String>, Vec<String>) = self.packets.drain(start..).partition(|entry| entry.starts_with("update_attributes "));
            attributes.sort();
            self.packets.extend(rest);
            self.packets.extend(attributes);
        }
        self.packets.push(note);
    }

    fn sort_step_values(&mut self, prefixes: &[&str]) {
        let start = self.current_step().map_or(0, |step| step + 1);
        let (mut values, rest): (Vec<String>, Vec<String>) = self.packets.drain(start..).partition(|entry| prefixes.iter().any(|prefix| entry.starts_with(prefix)));
        values.sort();
        self.packets.extend(rest);
        self.packets.extend(values);
    }

    fn keep_step_intersections(&mut self, id: &str, subscription: &str, once: bool) {
        let start = self.current_step().map_or(0, |step| step + 1);
        let mut kept: Vec<String> = Vec::new();
        for packet in self.packets.split_off(start) {
            let intersection = packet.starts_with(id) && packet.get(18..20) == Some(subscription);
            if !intersection || (once && !kept.contains(&packet)) {
                kept.push(packet);
            }
        }
        self.packets.extend(kept);
    }

    fn current_step(&self) -> Option<usize> {
        self.packets.iter().rposition(|entry| entry.starts_with("step "))
    }

    /// From here on, leaves out what is shown again.
    pub fn begin_dropping_repeats(&mut self) {
        self.drop_repeats = Some(self.packets.len());
    }

    /// Whether this was shown since repeats are left out, a sound whatever its pitch.
    fn shown_before(&self, shown: &str) -> bool {
        const PITCH_AND_SEED: usize = "3f800000 seed masked".len();
        let told = |entry: &str| match entry.strip_prefix("sound_entity ") {
            Some(sound) => sound[..sound.len().saturating_sub(PITCH_AND_SEED)].to_owned(),
            None => entry.to_owned(),
        };
        let Some(start) = self.drop_repeats else {
            return false;
        };
        let shown = told(shown);
        self.packets.iter().skip(start).any(|entry| told(entry) == shown)
    }

    fn unsettled_light(&self, position: (i32, i32)) -> bool {
        self.hide_light || self.unsettled_end_light && crate::portals::unsettled_end_light(&self.dimension, position.0, position.1)
    }

    fn drop_unsettled_light(&self, mut reader: Reader) -> bool {
        reader.varint().expect("packet id");
        self.unsettled_light((reader.varint().expect("chunk x"), reader.varint().expect("chunk z")))
    }

    fn fold_same_step_light(&mut self, mut reader: Reader) -> bool {
        reader.varint().expect("packet id");
        let position = (reader.varint().expect("chunk x"), reader.varint().expect("chunk z"));
        if self.chunk_steps.get(&position) != Some(&self.current_step()) {
            return false;
        }
        let Some(chunk) = self.chunks.get_mut(&position) else {
            return false;
        };
        chunk.light = light_updates::fold(&chunk.light, &light_updates::sections(reader));
        true
    }

    pub fn begin_burst(&mut self) {
        self.record(Taken::BurstStart);
        self.burst_blocks = Some(Vec::new());
    }

    pub fn end_burst(&mut self) {
        self.record(Taken::BurstEnd);
        let mut blocks = self.burst_blocks.take().unwrap_or_default();
        if self.burst_outcomes {
            super::block_changes::keep_outcomes(&mut blocks);
        }
        blocks.sort_unstable();
        self.packets.extend(blocks);
    }

    pub fn raw_events(&self) -> Vec<Taken> {
        self.raw.as_ref().expect("a taped transcript was recorded").events()
    }

    fn record(&mut self, event: Taken) {
        let flags = self.flags();
        if let Some(recording) = &mut self.raw {
            recording.push(flags, event);
        }
    }

    fn record_play(&mut self, packet: &[u8]) {
        let flags = self.flags();
        if let Some(recording) = &mut self.raw {
            recording.play(flags, packet);
        }
    }
}

impl Session {
    pub fn step(&mut self, label: &str, packets: &[Vec<u8>], quiet: Duration) {
        self.exchange(label, packets, quiet, quiet);
    }

    pub fn answered(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.exchange(label, packets, RESPONSE, STEP);
    }

    pub fn burst(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.long_burst(label, packets, STEP);
    }

    /// A burst whose answers can be further apart than usual.
    pub fn long_burst(&mut self, label: &str, packets: &[Vec<u8>], quiet: Duration) {
        self.transcript.begin_burst();
        self.exchange(label, packets, quiet, quiet);
        self.transcript.end_burst();
    }

    pub fn awaiting(&mut self, label: &str, packets: &[Vec<u8>], awaited: Awaited, quiet: Duration) {
        self.mark(label);
        if self.send_now(packets) {
            let quiet = self.scaled(quiet);
            self.receive_in(label, &Window::new(quiet, quiet, 1), Some(awaited));
        }
    }

    /// Like `awaiting`, for an answer that can take longer than the usual limits: up to `limit`.
    pub fn awaiting_up_to(&mut self, label: &str, packets: &[Vec<u8>], awaited: Awaited, quiet: Duration, limit: Duration) {
        self.mark(label);
        if self.send_now(packets) {
            let quiet = self.scaled(quiet);
            self.receive_in(label, &Window::new(quiet, quiet, 1).limited(limit), Some(awaited));
        }
    }

    fn exchange(&mut self, label: &str, packets: &[Vec<u8>], first: Duration, quiet: Duration) {
        self.mark(label);
        if self.send_now(packets) {
            self.receive_in(label, &Window::new(self.scaled(first), self.scaled(quiet), 0), None);
        }
    }

    fn scaled(&self, wait: Duration) -> Duration {
        wait / self.speed
    }

    pub fn rest(&self, wait: Duration) {
        thread::sleep(self.scaled(wait));
    }

    pub fn until_chunks_settle(&mut self, label: &str, packets: &[Vec<u8>], quiet: Duration) -> Duration {
        self.mark(label);
        let quiet = self.scaled(quiet);
        let sent = Instant::now();
        let (mut count, mut grown) = (self.transcript.chunks.len(), sent);
        if !self.send_now(packets) {
            return Duration::ZERO;
        }
        while self.open && grown.elapsed() < quiet {
            if let Event::Packet(packet) = self.client.next(quiet.saturating_sub(grown.elapsed())).expect("socket works") {
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            }
            if self.transcript.chunks.len() > count {
                count = self.transcript.chunks.len();
                grown = Instant::now();
            }
        }
        grown - sent
    }

    pub fn mark(&mut self, label: &str) {
        super::progress::stepped(&self.label, label);
        self.transcript.note(format!("step {label}"));
    }

    pub fn defer_teleports(&mut self) {
        self.transcript.confirm_teleports = false;
        self.transcript.defer_confirmation = true;
    }

    pub fn confirm_teleport(&mut self) {
        self.transcript.defer_confirmation = false;
        if let Some(accept) = self.transcript.unconfirmed_teleport.take() {
            self.send_now(&[accept, play::player_loaded()]);
        }
    }

    /// Stops the comparison when a modded server turned the player away.
    pub fn must_have_joined(&mut self, address: SocketAddr, given_up: &Arc<AtomicBool>) {
        self.given_up = Arc::clone(given_up);
        if !self.open && super::fabric::marked(address) {
            given_up.store(true, Ordering::Relaxed);
            let last: Vec<&String> = self.transcript.packets.iter().rev().take(2).collect();
            panic!("{} could not join: {last:?}", self.label);
        }
    }

    pub fn send_now(&mut self, packets: &[Vec<u8>]) -> bool {
        assert!(!self.given_up.load(Ordering::Relaxed), "{} stops: the pair's other player could not join", self.label);
        if !self.open {
            if !packets.is_empty() && !self.transcript.packets.iter().any(|entry| entry.starts_with(SENT_AFTER_CLOSE)) {
                let steps: Vec<&str> = self.transcript.packets.iter().rev().filter_map(|entry| entry.strip_prefix("step ")).take(2).collect();
                self.transcript.note(sent_after_close(&steps));
            }
            return false;
        }
        if self.client.send_together(packets).is_err() {
            self.transcript.note("send failed".to_owned());
            self.open = false;
            return false;
        }
        true
    }

    pub fn into_transcript(mut self) -> Transcript {
        self.transcript.move_folded_payloads_last();
        self.transcript
    }

    pub fn step_ticks(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.mark(label);
        self.transcript.stepping.arm();
        if self.send_now(packets) {
            let quiet = self.scaled(STEP);
            self.receive_until(label, &Window::new(quiet, quiet, 1), None, true);
        }
        self.transcript.stepping.disarm();
    }

    /// A burst that steps the frozen ticks, over when they have all run.
    pub fn burst_ticks(&mut self, label: &str, packets: &[Vec<u8>]) {
        self.transcript.begin_burst();
        self.step_ticks(label, packets);
        self.transcript.end_burst();
    }

    pub fn listen_for_sync(&mut self, wanted: u64, limit: Duration) -> bool {
        let started = Instant::now();
        while self.open && self.transcript.time_syncs < wanted {
            let left = limit.saturating_sub(started.elapsed());
            if left.is_zero() {
                return false;
            }
            self.receive_one(left);
        }
        self.open
    }

    pub fn step_for(&mut self, label: &str, packets: &[Vec<u8>], length: Duration) {
        self.mark(label);
        let length = self.scaled(length);
        let started = Instant::now();
        if !self.send_now(packets) {
            return;
        }
        while self.open {
            let left = length.saturating_sub(started.elapsed());
            if left.is_zero() {
                return;
            }
            self.receive_one(left);
        }
    }

    fn receive_one(&mut self, left: Duration) {
        match self.client.next(left).expect("socket works") {
            Event::Packet(packet) => {
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            }
            Event::Quiet => {}
            other => {
                self.transcript.note(format!("{other:?}"));
                self.open = false;
            }
        }
    }

    pub fn awaited(&mut self, label: &str, first: Duration) {
        self.mark(label);
        self.receive_in(label, &Window::new(self.scaled(first), self.scaled(STEP), 0), None);
    }

    pub fn listen(&mut self, label: &str, quiet: Duration) {
        let quiet = self.scaled(quiet);
        self.receive_in(label, &Window::new(quiet, quiet, 0), None);
    }

    pub fn receive_in(&mut self, label: &str, window: &Window, awaited: Option<Awaited>) {
        self.receive_until(label, window, awaited, false);
    }

    fn receive_until(&mut self, label: &str, window: &Window, mut awaited: Option<Awaited>, mut stepping: bool) {
        if !self.open {
            if awaited.is_some() || stepping {
                window.arrived();
            }
            return;
        }
        let (mut last, mut gap) = (Duration::ZERO, Duration::ZERO);
        let start = self.transcript.packets.len();
        loop {
            let wait = match window.wait(awaited.is_some() || stepping) {
                Wait::Listen(wait) => wait,
                Wait::Done => {
                    timing(&self.label, label, last, gap);
                    return;
                }
                Wait::Overran => {
                    self.transcript.note(if stepping { never_stepped(label) } else { window.overran(label) });
                    if awaited.is_some() || stepping {
                        window.arrived();
                    }
                    return;
                }
            };
            let packet = match self.client.next(wait).expect("socket works") {
                Event::Packet(packet) => packet,
                Event::Quiet => {
                    if awaited.take().is_some() {
                        self.transcript.note(never_came(label));
                        window.arrived();
                    }
                    if stepping {
                        stepping = false;
                        self.transcript.note(never_stepped(label));
                        window.arrived();
                    }
                    continue;
                }
                other => {
                    self.transcript.note(format!("{other:?}"));
                    self.open = false;
                    if awaited.is_some() || stepping {
                        window.arrived();
                    }
                    return;
                }
            };
            let mut reader = Reader::new(&packet);
            let id = reader.varint().expect("packet id");
            let heard = play_packet(&mut self.client, id, &packet, reader, &mut self.transcript);
            if stepping && self.transcript.stepping.take_ended() {
                stepping = false;
                window.arrived();
            }
            if heard {
                window.heard(id == play_out::LEVEL_CHUNK_WITH_LIGHT);
                let at = window.started().elapsed();
                gap = gap.max(at - last);
                last = at;
                if awaited.is_some_and(|done| self.transcript.packets[start..].iter().any(|entry| done(entry))) {
                    awaited = None;
                    window.arrived();
                }
            }
        }
    }
}

fn timing(session: &str, label: &str, last: Duration, gap: Duration) {
    if env::var_os(TIMING_VARIABLE).is_some() {
        eprintln!("timing	{session}	{label:?}	{}	{}", last.as_millis(), gap.as_millis());
    }
}

/// The configuration channels a Fabric client with Fabric API registers, so the server runs every task it would.
const FABRIC_CLIENT_CHANNELS: [&str; 9] = [
    "fabric:registry/sync",
    "c:version",
    "c:register",
    "fabric:custom_ingredient_sync",
    "fabric:mod_protocol/request/v1",
    "fabric:accepted_attachments_v1",
    "fabric:extended_block_particle_option_sync",
    SETTINGS_CHANNEL,
    JOIN_CHECK_CHANNEL,
];
/// WunderLib's join check, which turns away a client that has other blocks and items than the server.
const JOIN_CHECK_CHANNEL: &str = "wunder:join_check";
const SETTINGS_CHANNEL: &str = "forgeconfigapiport:config_file";
/// Play channels it registers through `c:register`.
const FABRIC_CLIENT_PLAY_CHANNELS: [&str; 3] = ["fabric:attachment_sync_v1", "fabric:recipe_sync", SETTINGS_CHANNEL];
/// The recipe serializers the mods' clients ask for, those the pack has, once the server says it takes the channel.
const SERIALIZERS_CHANNEL: &str = "fabric:recipe_sync/supported_serializers";
const SYNCED_SERIALIZERS: [&str; 10] = [
    "aether:ambrosium_enchanting",
    "aether:swet_ball_conversion",
    "aether:icestone_freezable",
    "aether:accessory_freezable",
    "aether:placement_conversion",
    "aether:item_placement_ban",
    "aether:block_placement_ban",
    "bclib:alloying",
    "bclib:smithing",
    "betterend:infusion",
];

fn supported_serializers() -> Option<Vec<u8>> {
    let known: Vec<&str> = SYNCED_SERIALIZERS.into_iter().filter(|name| calcite_data::entry_id("minecraft:recipe_serializer", name).is_some()).collect();
    if known.is_empty() {
        return None;
    }
    let mut data = vec![known.len() as u8];
    for serializer in known {
        calcite_protocol::write_utf(&mut data, serializer, 32767).expect("short");
    }
    Some(configuration_payload(SERIALIZERS_CHANNEL, &data))
}

/// A `fabric:recipe_sync` payload as its serializers' recipes sorted by serializer: Fabric walks a set ordered by
/// identity hash.
pub fn recipe_sync_note(data: &[u8]) -> String {
    let mut starts: Vec<usize> = SYNCED_SERIALIZERS
        .iter()
        .filter_map(|name| {
            let mut encoded = Vec::new();
            calcite_protocol::write_utf(&mut encoded, name, 32767).expect("short");
            data.windows(encoded.len()).position(|window| window == encoded)
        })
        .collect();
    starts.sort_unstable();
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    let mut entries: Vec<String> = starts.iter().zip(ends).map(|(&start, end)| hex(&data[start..end])).collect();
    entries.sort();
    format!("fabric:recipe_sync of {}: {}", hex(&data[..starts.first().copied().unwrap_or(data.len())]), entries.join(" "))
}

/// Custom ingredients Fabric API knows.
const FABRIC_INGREDIENTS: [&str; 5] = ["fabric:any", "fabric:all", "fabric:difference", "fabric:components", "fabric:custom_data"];
const BRAND_CHANNEL: &str = "minecraft:brand";

/// How a Fabric client with the same mods answers a configuration payload from the modpack's Fabric server or a
/// modpack build. Vanilla never sends these.
fn fabric_answer(channel: &str, body: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let strings = |out: &mut Vec<u8>, values: &[&str]| {
        calcite_protocol::write_varint(out, values.len() as i32);
        for value in values {
            calcite_protocol::write_utf(out, value, 32767).expect("short");
        }
    };
    let mut data = Vec::new();
    let channel = match channel {
        "minecraft:register" => {
            let wunder = calcite_data::wunder_definitions().is_some();
            let channels: Vec<&str> = FABRIC_CLIENT_CHANNELS.into_iter().filter(|channel| wunder || *channel != JOIN_CHECK_CHANNEL).collect();
            data = channels.join("\0").into_bytes();
            "minecraft:register"
        }
        "fabric:mod_protocol/request/v1" => {
            data = vec![0, 0];
            "fabric:mod_protocol/response/v1"
        }
        "fabric:registry/sync" => "fabric:registry/sync/complete",
        "c:version" => {
            data = vec![1, 1];
            "c:version"
        }
        "c:register" => {
            data.push(1);
            calcite_protocol::write_utf(&mut data, "play", 32767).expect("short");
            strings(&mut data, &FABRIC_CLIENT_PLAY_CHANNELS);
            "c:register"
        }
        "fabric:custom_ingredient_sync" => {
            data.push(1);
            strings(&mut data, &FABRIC_INGREDIENTS);
            "fabric:custom_ingredient_sync"
        }
        // The same definitions as the server's: its own hash and count, and no list of what this client has.
        JOIN_CHECK_CHANNEL => {
            data = body.to_vec();
            data.push(0);
            "wunder:join_check_reply"
        }
        "fabric:accepted_attachments_v1" => {
            data.push(0);
            "fabric:accepted_attachments_v1"
        }
        _ => return None,
    };
    Some((channel, data))
}
/// Configuration packets longer than this are noted by length and hash, not in full.
const NOTED_IN_FULL: usize = 1024;

fn configuration_payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    calcite_protocol::write_varint(&mut packet, configuration_in::CUSTOM_PAYLOAD);
    calcite_protocol::write_utf(&mut packet, channel, 32767).expect("the channel encodes");
    packet.extend_from_slice(data);
    packet
}

fn configuration_note(packet: &[u8]) -> String {
    let mut reader = Reader::new(packet);
    // The brand players see: Calcite's own by design (client-brand in server.toml), Fabric's on the other side.
    if reader.varint().ok() == Some(configuration_out::CUSTOM_PAYLOAD) && reader.utf(32767).is_ok_and(|channel| channel == BRAND_CHANNEL) {
        return format!("configuration {BRAND_CHANNEL}");
    }
    let sorted;
    let packet = if packet.first() == Some(&(configuration_out::UPDATE_TAGS as u8)) {
        sorted = sorted_tags(packet);
        &sorted[..]
    } else if packet.first() == Some(&(configuration_out::REGISTRY_DATA as u8)) {
        sorted = sorted_registry_data(packet);
        &sorted[..]
    } else {
        packet
    };
    if packet.len() <= NOTED_IN_FULL {
        return format!("configuration {}", hex(packet));
    }
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(packet, &mut hasher);
    format!("configuration packet {:#04x}, {} bytes, hash {:016x}", packet[0], packet.len(), std::hash::Hasher::finish(&hasher))
}

/// The tags packet with its registries and their tags sorted by name, each tag's entries kept in order: vanilla orders
/// registries by identity hash, which changes from run to run, and Calcite sorts them. A tag in a Fabric tag alias
/// group has its entries sorted too (see `fabric::unordered_tag`).
fn sorted_tags(packet: &[u8]) -> Vec<u8> {
    let mut reader = Reader::new(&packet[1..]);
    let mut registries: Vec<(String, Vec<(String, Vec<i32>)>)> = Vec::new();
    for _ in 0..reader.varint().expect("registry count") {
        let registry = reader.utf(32767).expect("registry");
        let mut tags = Vec::new();
        for _ in 0..reader.varint().expect("tag count") {
            let tag = reader.utf(32767).expect("tag");
            let mut entries: Vec<i32> = (0..reader.varint().expect("entry count")).map(|_| reader.varint().expect("entry")).collect();
            if super::fabric::unordered_tag(&tag) {
                entries.sort_unstable();
            }
            tags.push((tag, entries));
        }
        tags.sort();
        registries.push((registry, tags));
    }
    registries.sort();
    let mut out = vec![packet[0]];
    calcite_protocol::write_varint(&mut out, registries.len() as i32);
    for (registry, tags) in registries {
        calcite_protocol::write_utf(&mut out, &registry, 32767).expect("short");
        calcite_protocol::write_varint(&mut out, tags.len() as i32);
        for (tag, entries) in tags {
            calcite_protocol::write_utf(&mut out, &tag, 32767).expect("short");
            calcite_protocol::write_varint(&mut out, entries.len() as i32);
            for entry in entries {
                calcite_protocol::write_varint(&mut out, entry);
            }
        }
    }
    out
}

/// A registry data packet with every compound in its entries in key order. A biome that a mod modifies is sent in full,
/// and Java builds its attributes with `Map.copyOf` over attributes hashed by identity, so the order of keys that share
/// a hash bucket changes from run to run.
fn sorted_registry_data(packet: &[u8]) -> Vec<u8> {
    let mut reader = Reader::new(&packet[1..]);
    let mut out = vec![packet[0]];
    let registry = reader.utf(32767).expect("registry");
    calcite_protocol::write_utf(&mut out, &registry, 32767).expect("short");
    let count = reader.varint().expect("entry count");
    calcite_protocol::write_varint(&mut out, count);
    for _ in 0..count {
        let id = reader.utf(32767).expect("entry");
        calcite_protocol::write_utf(&mut out, &id, 32767).expect("short");
        let rest = reader.rest();
        let (has_data, data) = rest.split_first().expect("an entry says whether it has data");
        out.push(*has_data);
        reader = Reader::new(data);
        if *has_data == 0 {
            continue;
        }
        let (tag, used) = calcite_nbt::read_any_prefix(data, &mut calcite_nbt::Accounter::new(u64::MAX >> 1)).expect("entry data is NBT");
        calcite_nbt::write_any(tag.map(sorted_keys).as_ref(), &mut out);
        reader = Reader::new(&data[used..]);
    }
    out
}

fn sorted_keys(tag: calcite_nbt::Tag) -> calcite_nbt::Tag {
    match tag {
        calcite_nbt::Tag::Compound(compound) => {
            let mut entries: Vec<(String, calcite_nbt::Tag)> = compound.into_iter().map(|(key, value)| (key, sorted_keys(value))).collect();
            entries.sort_by(|(left, _), (right, _)| left.cmp(right));
            calcite_nbt::Tag::Compound(entries.into_iter().collect())
        }
        calcite_nbt::Tag::List(items) => calcite_nbt::Tag::List(items.into_iter().map(sorted_keys).collect()),
        other => other,
    }
}

pub fn information() -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance: VIEW_DISTANCE,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: SKIN_PARTS,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

fn converse(address: SocketAddr, name: &str) -> Transcript {
    join((address, None), name).transcript
}

pub fn join(target: Target, name: &str) -> Session {
    join_as(target, name, false)
}

pub fn join_deferred(target: Target, name: &str) -> Session {
    join_as(target, name, true)
}

pub fn join_scattered(target: Target, name: &str) -> Session {
    join_with(target, name, Transcript {
        scattered_drops: true,
        ..Transcript::default()
    })
}

fn join_as(target: Target, name: &str, defer_confirmation: bool) -> Session {
    join_with(target, name, Transcript {
        defer_confirmation,
        ..Transcript::default()
    })
}

fn join_with((address, services): Target, name: &str, mut transcript: Transcript) -> Session {
    if records(address) {
        transcript.raw = Some(Recording::default());
    }
    transcript.exact_pitches = super::pair::exact_pitches(address);
    transcript.exact_items = super::pair::exact_items(address);
    let speed = clock::speed(address);
    let started = Instant::now();
    let mut client = Client::connect(address).expect("server accepts connections");
    client
        .send(&intention(PROTOCOL_VERSION, Intent::Login))
        .expect("handshake sent");
    client
        .send(&login::hello(name, 0).expect("short name"))
        .expect("hello sent");
    let mut state = State::Login;
    let mut meaningful = Instant::now();
    let mut gap = Duration::ZERO;
    let mut logged_in = false;
    loop {
        let wait = if logged_in {
            (JOIN / speed).saturating_sub(meaningful.elapsed())
        } else {
            LOGIN_LIMIT
        };
        let packet = match client.next(wait).expect("socket works") {
            Event::Packet(packet) => packet,
            Event::Quiet if logged_in => {
                timing(&format!("{address} {name}"), "join", started.elapsed(), gap);
                return Session {
                    client,
                    transcript,
                    open: true,
                    label: format!("{address} {name}"),
                    speed,
                    given_up: Arc::default(),
                };
            }
            other => {
                transcript.note(format!("{other:?}"));
                return Session {
                    client,
                    transcript,
                    open: false,
                    label: format!("{address} {name}"),
                    speed,
                    given_up: Arc::default(),
                };
            }
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().expect("packet id");
        match state {
            State::Login => match id {
                login_out::KEY => {
                    answer(&mut client, &packet, Some(Key::valid(name)), services);
                }
                login_out::APPLY_OPTIONS => {
                    client.apply_encryption().expect("options applied sent");
                }
                login_out::SETUP_COMPRESSION => {
                    let threshold = reader.varint().expect("threshold");
                    client.setup_compression(usize::try_from(threshold).expect("threshold"));
                }
                login_out::LOGIN_FINISHED => {
                    client.finish_login(&packet).expect("acknowledgement sent");
                    client
                        .send(&configuration::client_information(&information()).expect("short"))
                        .expect("information sent");
                    state = State::Configuration;
                }
                _ => transcript.note(format!("login {}", hex(&packet))),
            },
            State::Configuration => {
                if id != configuration_out::KEEP_ALIVE && super::fabric::marked(address) {
                    transcript.note(configuration_note(&packet));
                    super::fabric::log_configuration(address, &packet);
                }
                match id {
                    configuration_out::PING => {
                        let mut reply = vec![configuration_in::PONG as u8];
                        reply.extend_from_slice(&reader.i32().expect("ping id").to_be_bytes());
                        client.send(&reply).expect("ping answered");
                    }
                    // Fabric's registry sync, from the modpack's Fabric server or a modpack build: answered as a Fabric
                    // client with the same mods answers it. Vanilla never sends these.
                    configuration_out::CUSTOM_PAYLOAD => {
                        transcript.repeats_settings(Reader::new(&packet[1..]));
                        if let Some((channel, data)) = fabric_answer(&reader.utf(32767).expect("channel"), reader.rest()) {
                            client.send(&configuration_payload(channel, &data)).expect("Fabric's configuration answered");
                        }
                    }
                    configuration_out::KEEP_ALIVE => {
                        let challenge = reader.i64().expect("challenge");
                        client
                            .send(&configuration::keep_alive_reply(challenge))
                            .expect("keep-alive answered");
                    }
                    configuration_out::SELECT_KNOWN_PACKS => {
                        let mut reply = packet.clone();
                        reply[0] =
                            calcite_data::packets::configuration::serverbound::SELECT_KNOWN_PACKS as u8;
                        client.send(&reply).expect("known packs sent");
                        if let Some(packet) = supported_serializers() {
                            client.send(&packet).expect("supported serializers sent");
                        }
                    }
                    configuration_out::FINISH_CONFIGURATION => {
                        client
                            .send(&configuration::finish_configuration_reply())
                            .expect("configuration finished");
                        state = State::Play;
                        meaningful = Instant::now();
                    }
                    configuration_out::DISCONNECT => {
                        transcript.note(format!("disconnect {}", hex(&packet)));
                    }
                    _ => {}
                }
            }
            State::Play => {
                if id == play_out::LOGIN {
                    logged_in = true;
                    let mut login = Reader::new(&packet);
                    login.varint().expect("packet id");
                    transcript.own_id = login.i32().expect("entity id");
                }
                if play_packet(&mut client, id, &packet, reader, &mut transcript) {
                    gap = gap.max(meaningful.elapsed());
                    meaningful = Instant::now();
                }
            }
        }
    }
}
