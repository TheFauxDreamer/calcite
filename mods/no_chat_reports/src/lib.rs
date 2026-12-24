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
//! - chat session updates are ignored, and with `demandOnClient` a client that sends one (a vanilla one; a client with
//!   No Chat Reports sends none) is disconnected with `demandOnClientMessage`;
//! - chat and signed commands arrive with their signatures taken off, and all chat counts as trusted, so the console
//!   marks none `[Not Secure]`.
//!
//! It reads the same settings file, `config/NoChatReports/NCR-Common.json`, and writes it back at startup with the
//! readme beside it, as No Chat Reports 2.22.0 does, so a server moving from Fabric keeps its settings.

use calcite_mod_api::{ChatDelivery, Ctx, LogLevel, Mod, OutgoingChat, PlayerInfo, Registrar, Text, config};
use serde::{Deserialize, Serialize};

pub const CONFIG: &str = "NoChatReports/NCR-Common.json";
pub const README: &str = "NoChatReports/README.md";
/// `NCRConfig.save`'s readme.
const README_TEXT: &str = "# No Chat Reports\nYou can find updated documentation of configuration files on the wiki:\nhttps://github.com/Aizistral-Studios/No-Chat-Reports/wiki/Configuration-Files\n";
const STATUS_DEBUG: &str = "Adding chat report prevention status to ServerStatus packet.";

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
    /// The settings file could not be read: what to log, and the file is left as it is.
    problem: Option<String>,
    /// Read from the file, so written back at startup.
    from_file: bool,
}

/// The settings as Gson writes them (`setPrettyPrinting`, HTML-safe): two-space indents, the fields in declaration
/// order, `<`, `>`, `&`, `=` and `'` escaped.
pub fn gson_text(config: &Common) -> String {
    let pretty = serde_json::to_string_pretty(config).unwrap_or_default();
    let mut out = String::with_capacity(pretty.len());
    for character in pretty.chars() {
        match character {
            '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", u32::from(character))),
            other => out.push(other),
        }
    }
    out
}

impl NoChatReports {
    /// The mod with these settings, without reading the file.
    pub fn with(config: Common) -> NoChatReports {
        NoChatReports { config, problem: None, from_file: false }
    }

    /// The mod with the settings from `config/NoChatReports/NCR-Common.json`, or the defaults when there is none
    /// (`JSONConfig.loadConfig`).
    pub fn from_file() -> NoChatReports {
        let path = config::path(CONFIG);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return NoChatReports { from_file: true, ..NoChatReports::default() };
        };
        match serde_json::from_str(&text) {
            Ok(config) => NoChatReports { from_file: true, ..NoChatReports::with(config) },
            Err(_) => NoChatReports { config: Common::default(), problem: Some(path.display().to_string()), from_file: false },
        }
    }

    /// `NCRConfig.save`, from `NCRCore.setup`: the settings written back whole, and the readme.
    fn save(&self) -> Result<(), String> {
        let path = config::path(CONFIG);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, gson_text(&self.config)).map_err(|error| format!("Could not write config file: {}: {error}", path.display()))?;
        let readme = config::path(README);
        std::fs::write(&readme, README_TEXT).map_err(|error| format!("Could not write README file: {}: {error}", readme.display()))
    }

    fn deliver(&mut self, ctx: &mut Ctx<'_, NoChatReports>, chat: &OutgoingChat) -> ChatDelivery {
        if self.config.enable_debug_log {
            ctx.log(LogLevel::Info, &format!("Sending message: {}", chat.content));
        }
        if self.config.convert_to_game_message { ChatDelivery::System(chat.decorated.clone()) } else { ChatDelivery::Unsigned }
    }
}

impl NoChatReports {
    /// `MixinServerboundChatSessionUpdatePacket`: the update is ignored, and with `demandOnClient` its sender goes.
    fn chat_session(&mut self, ctx: &mut Ctx<'_, NoChatReports>, player: &PlayerInfo) {
        if self.config.demand_on_client {
            ctx.kick(player.id, &Text::literal(self.config.demand_on_client_message.clone()));
        }
    }
}

impl Mod for NoChatReports {
    fn id(&self) -> &'static str {
        "nochatreports"
    }

    fn init(&mut self, registrar: &mut Registrar<NoChatReports>) {
        if let Some(path) = &self.problem {
            // `JSONConfig.readFile`, which then stops the game; here the server goes on with the defaults and leaves the
            // file as it is.
            registrar.log(LogLevel::Error, format!("Could not read config file: {path}"));
            registrar.log(LogLevel::Error, "This likely indicates the file is corrupted. You can try deleting it to fix this problem. Full stacktrace below:");
        }
        // `NCRConfig.getCommon`, as the Mixin plugin reads it.
        registrar.log(LogLevel::Info, format!("Mod Enabled: {}", self.config.enable_mod));
        if !self.config.enable_mod {
            registrar.log(LogLevel::Info, "No Chat Reports is disabled in its config and will not initialize.");
            return;
        }
        if self.from_file
            && let Err(problem) = self.save()
        {
            registrar.log(LogLevel::Error, problem);
        }
        registrar.allow_unsigned_chat();
        registrar.unsigned_chat_only();
        if self.config.add_query_data {
            registrar.status_field("preventsChatReports", true.into());
            if self.config.enable_debug_log {
                registrar.log_status_replies(STATUS_DEBUG);
            }
        }
        registrar.on_send_chat_message(NoChatReports::deliver);
        registrar.on_chat_session(NoChatReports::chat_session);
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

    #[test]
    fn writes_the_settings_as_gson_does() {
        let text = gson_text(&Common { demand_on_client_message: "Get <NCR> & 'go'".to_owned(), ..Common::default() });
        assert_eq!(
            text,
            "{\n  \"enableMod\": true,\n  \"demandOnClientMessage\": \"Get \\u003cNCR\\u003e \\u0026 \\u0027go\\u0027\",\n  \"demandOnClient\": false,\n  \"convertToGameMessage\": true,\n  \"addQueryData\": true,\n  \"enableDebugLog\": false\n}"
        );
    }

    #[test]
    fn a_chat_session_costs_the_player_only_on_demand() {
        let mut server = FakeServer::default();
        let alex = server.add_player("Alex");
        let info = server.player(alex).unwrap();
        let mut ncr = load(NoChatReports::default());
        assert!(ncr.unsigned_chat_only());
        ncr.notify(&mut server, &calcite_mod_api::host::Notice::ChatSession(&info));
        assert!(server.kicked.is_empty());
        let mut demanding = load(NoChatReports::with(Common { demand_on_client: true, ..Common::default() }));
        demanding.notify(&mut server, &calcite_mod_api::host::Notice::ChatSession(&info));
        assert_eq!(server.kicked, vec![(alex, Common::default().demand_on_client_message)]);
    }

    fn serde_json_from(text: &str) -> Common {
        serde_json::from_str(text).expect("the settings parse")
    }
}
