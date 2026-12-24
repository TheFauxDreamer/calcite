//! No Chat Reports 2.22.0 against the modpack's Fabric server (`.modpacks/ncr`), in online mode so that players can
//! sign: the status ping with its field, every signed chat scene (sessions ignored, signatures taken off, chat sent as
//! system messages, no `[Not Secure]` in the console), and the settings file and readme NCR writes at startup.
//!
//! - `no-chat-reports`: the settings as NCR makes them.
//! - `no-chat-reports-demand`: `demandOnClient`, which disconnects every player who starts a chat session, with a
//!   message of the file's own, and the debug log.
//! - `no-chat-reports-off`: `enableMod` off, so chat is signed as on vanilla and the file stays as it is.

use super::pair::Pair;
use super::{fabric, signed_chat, status};

pub const GROUP: &str = "no-chat-reports";
pub const DEMAND_GROUP: &str = "no-chat-reports-demand";
pub const OFF_GROUP: &str = "no-chat-reports-off";

const CONFIG: &str = "config/NoChatReports/NCR-Common.json";
const README: &str = "config/NoChatReports/README.md";
const WRITTEN: &[&str] = &[CONFIG, README];

/// Settings NCR fills in: a message with characters Gson escapes, the debug log, and a client setting it drops.
pub const DEMAND_FILES: &[(&str, &str)] =
    &[(CONFIG, "{\"demandOnClient\":true,\"demandOnClientMessage\":\"Install <No Chat Reports> & come back\",\"enableDebugLog\":true,\"someClientSetting\":1}")];
pub const OFF_FILES: &[(&str, &str)] = &[(CONFIG, "{\"enableMod\":false,\"convertToGameMessage\":false}")];

pub fn compare(pair: &mut Pair) -> Vec<String> {
    let (fabric, ours) = pair.addresses();
    let mut failures = status::compare(fabric, ours);
    failures.extend(signed_chat::compare((fabric, Some(&pair.vanilla.services)), (ours, Some(&pair.ours.services))));
    failures.extend(signed_chat::compare_pair((fabric, Some(&pair.vanilla.services)), (ours, Some(&pair.ours.services))));
    failures.extend(fabric::compare_files(pair, WRITTEN));
    failures
}

/// `demandOnClient`: players who start a session go, so the scenes that sign stop there.
pub fn compare_demand(pair: &mut Pair) -> Vec<String> {
    let (fabric, ours) = pair.addresses();
    let mut failures = status::compare(fabric, ours);
    failures.extend(signed_chat::compare_demanded((fabric, Some(&pair.vanilla.services)), (ours, Some(&pair.ours.services))));
    failures.extend(fabric::compare_files(pair, WRITTEN));
    failures
}
