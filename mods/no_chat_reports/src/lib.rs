//! The server side of No Chat Reports (<https://github.com/Aizistral-Studios/No-Chat-Reports>, WTFPL), rewritten for
//! Calcite.
//!
//! What it does, as the original does on a dedicated server:
//! - every signed chat message goes out as a system message (`convertToGameMessage`, on by default), or else without
//!   its signature, so no player can report another's chat to Mojang;
//! - `enforce-secure-profile` reads as off, so clients that do not sign their messages may chat;
//! - the status ping says `"preventsChatReports": true` (`addQueryData`), which No Chat Reports clients show as a safe
//!   server.
//!
//! It reads the same settings file, `config/NoChatReports/NCR-Common.json`, so a server moving from Fabric keeps its
//! settings. Not ported: `demandOnClient`, which needs the client mod's own handshake, and hiding "Not Secure" in the
//! server's log.

use calcite_mod_api::{ChatDelivery, Ctx, Mod, OutgoingChat, Registrar, config};
use serde::{Deserialize, Serialize};

pub const CONFIG: &str = "NoChatReports/NCR-Common.json";

/// `NCR-Common.json`, with the original's names and defaults. Client settings in the file are kept but unused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Common {
    pub enable_mod: bool,
    pub demand_on_client_message: String,
    pub demand_on_client: bool,
    pub convert_to_game_message: bool,
    pub add_query_data: bool,
    pub enable_debug_log: bool,
}

impl Default for Common {
    fn default() -> Common {
        Common {
            enable_mod: true,
            demand_on_client_message: "You do not have No Chat Reports, and this server is configured to require it on client!".to_owned(),
            demand_on_client: false,
            convert_to_game_message: true,
            add_query_data: true,
            enable_debug_log: false,
        }
    }
}

#[derive(Default)]
pub struct NoChatReports {
    config: Common,
    /// A problem with the settings file, to log once the server can.
    problem: Option<String>,
}

impl NoChatReports {
    /// The mod with these settings, without reading the file.
    pub fn with(config: Common) -> NoChatReports {
        NoChatReports { config, problem: None }
    }

    /// The mod with the settings from `config/NoChatReports/NCR-Common.json`, which is written with the defaults when it
    /// does not exist.
    pub fn from_file() -> NoChatReports {
        match config::load_or_create(CONFIG) {
            Ok(config) => NoChatReports::with(config),
            Err(problem) => NoChatReports { config: Common::default(), problem: Some(format!("{problem}; using the defaults")) },
        }
    }

    fn deliver(&mut self, ctx: &mut Ctx<'_, NoChatReports>, chat: &OutgoingChat) -> ChatDelivery {
        if self.config.enable_debug_log {
            ctx.info(&format!("Sending message to {}: {}", chat.recipient.name, chat.content));
        }
        if self.config.convert_to_game_message { ChatDelivery::System(chat.decorated.clone()) } else { ChatDelivery::Unsigned }
    }
}

impl Mod for NoChatReports {
    fn id(&self) -> &'static str {
        "nochatreports"
    }

    fn init(&mut self, registrar: &mut Registrar<NoChatReports>) {
        registrar.on_server_started(|ncr, ctx| {
            if let Some(problem) = ncr.problem.take() {
                ctx.warn(&problem);
            }
            if ncr.config.enable_mod && ncr.config.demand_on_client {
                ctx.warn("demandOnClient is not supported on Calcite yet, so clients without No Chat Reports can still join");
            }
        });
        if !self.config.enable_mod {
            return;
        }
        registrar.allow_unsigned_chat();
        if self.config.add_query_data {
            registrar.status_field("preventsChatReports", true.into());
        }
        registrar.on_send_chat_message(NoChatReports::deliver);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::Server;
    use calcite_mod_api::testing::FakeServer;
    use calcite_mod_api::{Text, load};

    fn chat(server: &FakeServer, from: calcite_mod_api::PlayerId, to: calcite_mod_api::PlayerId) -> OutgoingChat {
        OutgoingChat { sender: server.player(from), recipient: server.player(to).unwrap(), content: "hi".to_owned(), decorated: Text::literal("<Alex> hi") }
    }

    #[test]
    fn chat_becomes_system_messages_by_default() {
        let mut server = FakeServer::default();
        let (alex, steve) = (server.add_player("Alex"), server.add_player("Steve"));
        let mut ncr = load(NoChatReports::default());
        let message = chat(&server, alex, steve);
        assert_eq!(ncr.send_chat(&mut server, &message), ChatDelivery::System(Text::literal("<Alex> hi")));
        assert!(ncr.allows_unsigned_chat());
        assert_eq!(ncr.status_fields(), &[("preventsChatReports".to_owned(), true.into())]);
    }

    #[test]
    fn without_conversion_chat_goes_out_unsigned() {
        let mut server = FakeServer::default();
        let (alex, steve) = (server.add_player("Alex"), server.add_player("Steve"));
        let mut ncr = load(NoChatReports::with(Common { convert_to_game_message: false, add_query_data: false, ..Common::default() }));
        let message = chat(&server, alex, steve);
        assert_eq!(ncr.send_chat(&mut server, &message), ChatDelivery::Unsigned);
        assert!(ncr.status_fields().is_empty());
    }

    #[test]
    fn a_disabled_mod_changes_nothing() {
        let mut server = FakeServer::default();
        let (alex, steve) = (server.add_player("Alex"), server.add_player("Steve"));
        let mut ncr = load(NoChatReports::with(Common { enable_mod: false, ..Common::default() }));
        let message = chat(&server, alex, steve);
        assert_eq!(ncr.send_chat(&mut server, &message), ChatDelivery::Signed);
        assert!(!ncr.allows_unsigned_chat());
    }

    #[test]
    fn reads_the_original_settings_file() {
        let original = r#"{"enableMod":true,"demandOnClientMessage":"Install NCR","demandOnClient":false,"convertToGameMessage":false,"addQueryData":true,"enableDebugLog":false,"someClientSetting":1}"#;
        let read: Common = serde_json_from(original);
        assert_eq!(read, Common { demand_on_client_message: "Install NCR".to_owned(), convert_to_game_message: false, ..Common::default() });
        let partial: Common = serde_json_from(r#"{"convertToGameMessage":false}"#);
        assert!(partial.add_query_data);
    }

    fn serde_json_from(text: &str) -> Common {
        serde_json::from_str(text).expect("the settings parse")
    }
}
