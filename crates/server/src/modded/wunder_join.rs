//! WunderLib's join check (`de.ambertation.wunderlib.block.impl.join`): while a player joins, their game and the server
//! compare the definitions of the blocks and items WunderLib makes from data, and the server turns a player away whose
//! game has others. The definitions are the modpack's Fabric server's, as the build's data was extracted with them.

use std::fmt::Write;
use std::sync::LazyLock;
use std::time::Duration;

use calcite_nbt::{Compound, Tag};
use calcite_protocol::{Component, DecodeError, Reader, configuration, write_utf, write_varint};
use sha2::{Digest, Sha256};

/// The channel the server asks on, which a client without WunderLib does not register.
pub const HELLO: &str = "wunder:join_check";
pub const REPLY: &str = "wunder:join_check_reply";
pub const FIELDS: &str = "wunder:join_check_fields";
const MISMATCH: &str = "wunder:join_check_mismatch";
/// `REPLY_TIMEOUT_TICKS` and `FIELDS_TIMEOUT_TICKS`.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
const FIELDS_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LISTED: usize = 2000;
const MAX_DETAILED: usize = 200;
const MAX_UTF: usize = 32767;
const SHOWN_HASH: usize = 12;
const MISSING_TEXT: &str =
    "This server checks that your WunderLib blocks and items match its own, but your game cannot answer. Install the same WunderLib version as the server.";

type FieldMap = Vec<(String, String)>;

struct Definition {
    key: &'static str,
    hash: i64,
    fields: Vec<(&'static str, &'static str)>,
}

/// `DefinitionDigest`: every definition, sorted by its key.
struct Definitions {
    hash: String,
    all: Vec<Definition>,
}

static DEFINITIONS: LazyLock<Option<Definitions>> = LazyLock::new(|| calcite_data::wunder_definitions().map(read_definitions));

/// The extracted list: a line `key<tab>canonical JSON` per definition, each followed by its fields as
/// `<tab>path<tab>value`. JSON escapes tabs and line ends.
fn read_definitions(text: &'static str) -> Definitions {
    let mut digest = Sha256::new();
    let mut all: Vec<Definition> = Vec::new();
    for line in text.lines() {
        let field = line.strip_prefix('\t');
        let (name, value) = field.unwrap_or(line).split_once('\t').expect("the extracted definitions have a value each");
        if field.is_some() {
            all.last_mut().expect("a definition comes ahead of its fields").fields.push((name, value));
            continue;
        }
        digest.update(format!("{name}\n{value}\n"));
        let own = Sha256::digest(value.as_bytes());
        let hash = i64::from_be_bytes(own[..8].try_into().expect("eight bytes"));
        all.push(Definition { key: name, hash, fields: Vec::new() });
    }
    let mut hash = String::new();
    for byte in digest.finalize() {
        write!(hash, "{byte:02x}").expect("writing to a string cannot fail");
    }
    Definitions { hash, all }
}

/// The question to a joining client, or `None` in a build without WunderLib.
pub fn hello() -> Option<Vec<u8>> {
    let definitions = DEFINITIONS.as_ref()?;
    let mut data = Vec::new();
    text(&mut data, &definitions.hash);
    write_varint(&mut data, definitions.all.len() as i32);
    Some(data)
}

fn text(out: &mut Vec<u8>, value: &str) {
    write_utf(out, value, MAX_UTF).expect("definition texts are cut to fit");
}

#[derive(Default)]
enum Stage {
    #[default]
    WaitReply,
    WaitFields,
}

/// `JoinCheckServer.Exchange`.
#[derive(Default)]
pub struct Exchange {
    stage: Stage,
    failure: Option<Component>,
    /// The definitions the client was told the server's fields of.
    detailed: Vec<&'static Definition>,
}

pub enum Outcome {
    Passed,
    /// Nothing yet, or the packet to send first.
    Wait(Option<Vec<u8>>),
    /// The client is turned away, after this packet if there is one.
    Refused(Option<Vec<u8>>, Component),
}

struct Reply {
    hash: String,
    count: i32,
    hashes: Vec<(String, i64)>,
}

fn read_reply(data: &[u8]) -> Result<Reply, DecodeError> {
    let mut reader = Reader::new(data);
    let (hash, count) = (reader.utf(MAX_UTF)?, reader.varint()?);
    let mut hashes = Vec::new();
    for _ in 0..reader.varint()? {
        hashes.push((reader.utf(MAX_UTF)?, reader.i64()?));
    }
    hashes.sort();
    hashes.dedup_by(|later, earlier| later.0 == earlier.0);
    Ok(Reply { hash, count, hashes })
}

fn read_fields(data: &[u8]) -> Result<Vec<(String, FieldMap)>, DecodeError> {
    let mut reader = Reader::new(data);
    let mut all = Vec::new();
    for _ in 0..reader.varint()? {
        let key = reader.utf(MAX_UTF)?;
        let mut fields = Vec::new();
        for _ in 0..reader.varint()? {
            fields.push((reader.utf(MAX_UTF)?, reader.utf(MAX_UTF)?));
        }
        all.push((key, fields));
    }
    Ok(all)
}

/// `DefinitionDigest.Diff`.
struct Diff {
    only_server: Vec<&'static str>,
    only_client: Vec<String>,
    differing: Vec<&'static Definition>,
}

fn diff(server: &'static [Definition], client: &[(String, i64)]) -> Diff {
    let of_client = |key: &str| client.binary_search_by(|(known, _)| known.as_str().cmp(key)).ok().map(|index| client[index].1);
    let known = |key: &str| server.binary_search_by(|definition| definition.key.cmp(key)).is_ok();
    Diff {
        only_server: server.iter().filter(|definition| of_client(definition.key).is_none()).map(|definition| definition.key).collect(),
        only_client: client.iter().filter(|(key, _)| !known(key)).map(|(key, _)| key.clone()).collect(),
        differing: server.iter().filter(|definition| of_client(definition.key).is_some_and(|hash| hash != definition.hash)).collect(),
    }
}

fn listed<T: AsRef<str>>(out: &mut Vec<u8>, keys: &[T]) {
    let shown = &keys[..keys.len().min(MAX_LISTED)];
    write_varint(out, shown.len() as i32);
    shown.iter().for_each(|key| text(out, key.as_ref()));
}

fn mismatch(diff: &Diff, detailed: &[&'static Definition], [server_count, client_count]: [i32; 2]) -> Vec<u8> {
    let differing: Vec<&str> = diff.differing.iter().map(|definition| definition.key).collect();
    let mut out = Vec::new();
    for count in [server_count, client_count, diff.only_server.len() as i32, diff.only_client.len() as i32, differing.len() as i32] {
        write_varint(&mut out, count);
    }
    listed(&mut out, &diff.only_server);
    listed(&mut out, &diff.only_client);
    listed(&mut out, &differing);
    write_varint(&mut out, detailed.len() as i32);
    for definition in detailed {
        text(&mut out, definition.key);
        write_varint(&mut out, definition.fields.len() as i32);
        for (path, value) in &definition.fields {
            text(&mut out, path);
            text(&mut out, value);
        }
    }
    configuration::custom_payload(MISMATCH, &out).expect("the channel name is short")
}

/// `JoinCheckReport.summary` for the server.
fn log_summary(diff: &Diff, [server_count, client_count]: [i32; 2], warn: &dyn Fn(&str)) {
    let differing: Vec<&str> = diff.differing.iter().map(|definition| definition.key).collect();
    let only_client: Vec<&str> = diff.only_client.iter().map(String::as_str).collect();
    warn(&format!(
        "Join check (server): the block and item definitions of the server ({server_count}) and the client ({client_count}) differ: {} only on the server, {} only on the client, {} defined differently",
        diff.only_server.len(),
        only_client.len(),
        differing.len()
    ));
    for (what, keys) in [("only on the server", &diff.only_server), ("only on the client", &only_client), ("defined differently", &differing)] {
        for key in keys.iter().take(MAX_LISTED) {
            warn(&format!("  {what}: {key}"));
        }
        if keys.len() > MAX_LISTED {
            warn(&format!("  {what}: ... and {} more", keys.len() - MAX_LISTED));
        }
    }
}

/// `JoinCheckReport.fields`.
fn log_fields(detailed: &[&'static Definition], client: &[(String, FieldMap)], warn: &dyn Fn(&str)) {
    for definition in detailed {
        let theirs = client.iter().rev().find(|(key, _)| key == definition.key).map_or(&[][..], |(_, fields)| fields);
        let of_client = |path: &str| theirs.iter().rev().find(|(known, _)| known == path).map(|(_, value)| value.as_str());
        let of_server = |path: &str| definition.fields.iter().find(|(known, _)| *known == path).map(|(_, value)| *value);
        let mut paths: Vec<&str> = definition.fields.iter().map(|(path, _)| *path).chain(theirs.iter().map(|(path, _)| path.as_str())).collect();
        paths.sort_unstable();
        paths.dedup();
        let differing: Vec<&str> = paths.into_iter().filter(|path| of_server(path) != of_client(path)).collect();
        let what = if differing.is_empty() { "nothing that is listed".to_owned() } else { format!("{} field(s)", differing.len()) };
        warn(&format!("  {} differs in {what}:", definition.key));
        for path in differing {
            let shown = |value: Option<&str>| value.unwrap_or("(none)").to_owned();
            warn(&format!("    {path}: server {}, client {}", shown(of_server(path)), shown(of_client(path))));
        }
    }
}

impl Exchange {
    /// The client lacks the channel: `Exchange.refuse`.
    pub fn refuse(player: &str, thread: &str) -> Component {
        crate::log::warn_from(
            thread,
            &format!("Join check: {player} cannot answer the check of the block and item definitions (WunderLib is missing, or a version without the check)"),
        );
        let mut reason = Compound::new();
        reason.insert("translate".to_owned(), Tag::String("wunder.join_check.missing".to_owned()));
        reason.insert("fallback".to_owned(), Tag::String(MISSING_TEXT.to_owned()));
        Component::Tag(Tag::Compound(reason))
    }

    /// How long the client has for its next answer.
    pub fn patience(&self) -> Duration {
        match self.stage {
            Stage::WaitReply => REPLY_TIMEOUT,
            Stage::WaitFields => FIELDS_TIMEOUT,
        }
    }

    /// `Exchange.tick`, once the client has let that time pass.
    pub fn time_out(&mut self, player: &str, thread: &str) -> Component {
        match self.stage {
            Stage::WaitReply => {
                crate::log::warn_from(thread, &format!("Join check: {player} did not answer within 30 seconds"));
                Component::translatable("wunder.join_check.no_reply", Vec::new())
            }
            Stage::WaitFields => {
                crate::log::warn_from(thread, &format!("Join check: {player} did not send the fields of the differing definitions"));
                self.failure()
            }
        }
    }

    fn failure(&mut self) -> Component {
        self.failure.take().expect("a client that owes its fields has failed the check")
    }

    /// `Exchange.onReply` and `onFields`; an answer the exchange is not waiting for does nothing.
    pub fn answer(&mut self, channel: &str, data: &[u8], player: &str, thread: &str) -> Result<Outcome, DecodeError> {
        let Some(definitions) = DEFINITIONS.as_ref() else {
            return Ok(Outcome::Passed);
        };
        let warn = |line: &str| crate::log::warn_from(thread, line);
        match (&self.stage, channel) {
            (Stage::WaitReply, REPLY) => {
                let reply = read_reply(data)?;
                let count = definitions.all.len();
                if reply.hash == definitions.hash {
                    let shown = &definitions.hash[..SHOWN_HASH];
                    crate::log::info_from(thread, &format!("Join check: {player} has the same {count} block and item definitions as the server ({shown})"));
                    return Ok(Outcome::Passed);
                }
                let diff = diff(&definitions.all, &reply.hashes);
                let detailed: Vec<&'static Definition> = diff.differing.iter().take(MAX_DETAILED).copied().collect();
                let counts = [count as i32, reply.count];
                warn(&format!("Join check: the definitions of {player} differ from the server's"));
                log_summary(&diff, counts, &warn);
                let packet = mismatch(&diff, &detailed, counts);
                let number = |count: usize| Component::Text(count.to_string());
                let failure = Component::translatable("wunder.join_check.mismatch", vec![number(diff.only_server.len()), number(diff.only_client.len()), number(diff.differing.len())]);
                if detailed.is_empty() {
                    return Ok(Outcome::Refused(Some(packet), failure));
                }
                (self.failure, self.detailed, self.stage) = (Some(failure), detailed, Stage::WaitFields);
                Ok(Outcome::Wait(Some(packet)))
            }
            (Stage::WaitFields, FIELDS) => {
                log_fields(&self.detailed, &read_fields(data)?, &warn);
                Ok(Outcome::Refused(None, self.failure()))
            }
            _ => Ok(Outcome::Wait(None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "block:a:one\t{\"color\":1}\n\tcolor\t1\nblock:a:two\t{}\n";

    fn definitions() -> &'static Definitions {
        Box::leak(Box::new(read_definitions(TEXT)))
    }

    #[test]
    fn definitions_are_hashed_as_the_mod_hashes_them() {
        let own = definitions();
        let whole = Sha256::digest("block:a:one\n{\"color\":1}\nblock:a:two\n{}\n");
        let expected: String = whole.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(own.hash, expected);
        assert_eq!(own.all[0].fields, [("color", "1")]);
        assert_eq!(own.all[1].hash, i64::from_be_bytes(Sha256::digest("{}")[..8].try_into().unwrap()));
    }

    #[test]
    fn a_client_with_other_definitions_is_told_which() {
        let own = definitions();
        let client = vec![("block:a:one".to_owned(), own.all[0].hash + 1), ("block:b:new".to_owned(), 5)];
        let found = diff(&own.all, &client);
        assert_eq!(found.only_server, ["block:a:two"]);
        assert_eq!(found.only_client, ["block:b:new"]);
        assert_eq!(found.differing.iter().map(|definition| definition.key).collect::<Vec<_>>(), ["block:a:one"]);
    }
}
