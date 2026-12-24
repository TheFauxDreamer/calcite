//! Simple Voice Chat 2.6.28+26.4.1 (`voicechat`), its server side rewritten for Calcite: players with the mod on their
//! client talk to each other near by, whisper, and talk in groups, through a UDP voice server the server runs next to
//! the game.
//!
//! What the server does, as the original's `ServerVoiceEvents` and `Server` do it:
//! - a client asks for a secret on `voicechat:request_secret` and gets it on `voicechat:secret`, with the voice
//!   server's port and settings, after every player's state and the groups;
//! - on UDP the client authenticates with the secret, checks its connection, and then its microphone packets reach the
//!   players in range, its group, or the player a spectator watches, encrypted for each;
//! - states, groups, keep-alives, time-outs and reconnects, pings for `/voicechat test`;
//! - `/voicechat` with `help`, `test`, `invite`, `join` and `leave`;
//! - `voicechat.listen`, `voicechat.speak` and `voicechat.groups` for everyone and `voicechat.admin` for operators,
//!   from `permissions.toml`;
//! - `config/voicechat/voicechat-server.properties` and `translations.properties`, read and written as the mod does;
//! - `force_voice_chat`, which kicks players whose client has no voice chat, and the packet rate limit.
//!
//! Not ported: the plugin API (Java plugins cannot run on Calcite; none means no volume categories either), the vanish
//! mod integration, ViaVersion's channel mappings, and the singleplayer and client sides. A group name or password
//! with unassigned characters, which Java's `\p{C}` refuses, is taken here.

mod buf;
mod chm;
pub mod config;
pub mod protocol;
mod server;
pub mod voice;

use std::sync::Arc;

use calcite_java::uuid::uuid_to_string;
use calcite_mod_api::{ArgType, CommandContext, CommandResult, Ctx, GameMode, LogLevel, Mod, Payload, PlayerId, PlayerInfo, Registrar, Suggested, Text, Color};

use crate::config::{MOD_NAME, MOD_VERSION, ServerConfig, Translations};
use crate::protocol::{Group, Refused, Serverbound};
use crate::server::{COMPATIBILITY_VERSION, GAME_THREAD, RateLimiter, Shared, Snapshot};

const LISTEN: &str = "voicechat.listen";
const SPEAK: &str = "voicechat.speak";
const GROUPS: &str = "voicechat.groups";
/// `Permissions.COMMANDS_ADMIN`, which `/voicechat test` needs.
const ADMIN_LEVEL: u8 = 3;
const COMMAND: &str = "voicechat";
const MALFORMED: &str = "Internal Exception: io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:custom_payload'";

#[derive(Default)]
pub struct VoiceChat {
    shared: Option<Arc<Shared>>,
}

impl VoiceChat {
    fn shared(&self) -> Arc<Shared> {
        self.shared.clone().expect("the mod is initialized")
    }
}

impl Mod for VoiceChat {
    fn id(&self) -> &'static str {
        "voicechat"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        registrar.log(LogLevel::Info, format!("[voicechat] Compatibility version {COMPATIBILITY_VERSION}"));
        let config_dir = calcite_mod_api::config::path("");
        let shared = Arc::new(Shared::new(ServerConfig::load(&config_dir), Translations::load(&config_dir)));
        for line in ["Loading plugins", "Loaded 0 plugin(s)", "Initializing plugins", "Initialized 0 plugin(s)"] {
            registrar.log(LogLevel::Info, format!("[voicechat] {line}"));
        }
        self.shared = Some(shared.clone());
        registrar.on_server_started(|mod_, ctx| {
            let shared = mod_.shared();
            shared.attach(|| ctx.remote());
            refresh(&shared, ctx);
            server::start(&shared, ctx.online_mode(), ctx.server_port(), ctx.server_ip());
        });
        registrar.on_server_stopping(|mod_, _| server::stop(&mod_.shared()));
        registrar.on_start_server_tick(|mod_, ctx| kick_without_voice_chat(&mod_.shared(), ctx));
        registrar.on_end_server_tick(|mod_, ctx| refresh(&mod_.shared(), ctx));
        registrar.on_player_placed(|mod_, ctx, player| logged_in(&mod_.shared(), ctx, player));
        registrar.on_player_removed(|mod_, _, player| {
            let shared = mod_.shared();
            let mut core = shared.lock();
            core.players.retain(|snapshot| snapshot.uuid != player.id.0);
            server::logged_out(&shared, &mut core, player.id.0, &player.name);
        });
        for channel in protocol::SERVERBOUND {
            registrar.on_payload(channel, |mod_, ctx, payload| receive(&mod_.shared(), ctx, payload));
        }
        let names = shared.clone();
        registrar.command(COMMAND, move |root| {
            root.executes(|mod_, ctx, context| help(&mod_.shared(), ctx, context))
                .literal("help", |help_node| help_node.executes(|mod_, ctx, context| help(&mod_.shared(), ctx, context)))
                .literal("test", |test_node| {
                    test_node.requires_level(ADMIN_LEVEL).argument("target", ArgType::Player, |target| target.executes(|mod_, ctx, context| test(&mod_.shared(), ctx, context)))
                })
                .literal("invite", |invite_node| invite_node.argument("target", ArgType::Player, |target| target.executes(|mod_, ctx, context| invite(&mod_.shared(), ctx, context))))
                .literal("join", |join_node| {
                    join_node
                        .argument("group_id", ArgType::Uuid, |id| {
                            id.executes(|mod_, ctx, context| join_by_id(&mod_.shared(), ctx, context, false))
                                .argument("password", ArgType::QuotedString, |password| password.executes(|mod_, ctx, context| join_by_id(&mod_.shared(), ctx, context, true)))
                        })
                        .argument("group_name", ArgType::QuotedString, move |name| {
                            name.suggests(move |request| group_names(&names, request.start))
                                .executes(|mod_, ctx, context| join_by_name(&mod_.shared(), ctx, context, false))
                                .argument("password", ArgType::QuotedString, |password| password.executes(|mod_, ctx, context| join_by_name(&mod_.shared(), ctx, context, true)))
                        })
                })
                .literal("leave", |leave_node| leave_node.executes(|mod_, ctx, context| leave(&mod_.shared(), ctx, context)))
        });
    }
}

/// What the voice threads need of a player.
fn snapshot(ctx: &Ctx<'_, VoiceChat>, player: &PlayerInfo) -> Snapshot {
    Snapshot {
        uuid: player.id.0,
        name: player.name.clone(),
        level: player.level.0.clone(),
        position: player.position,
        eye: player.eye_position(),
        spectator: player.game_mode == GameMode::Spectator,
        camera: player.camera.map(|camera| camera.0),
        listen: ctx.has_permission(player.id, LISTEN, 0),
        speak: ctx.has_permission(player.id, SPEAK, 0),
    }
}

/// The players as the voice threads see them, as of now.
fn refresh(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>) {
    let players: Vec<Snapshot> = ctx.players().iter().map(|player| snapshot(ctx, player)).collect();
    shared.lock().players = players;
}

/// `ServerVoiceEvents.playerLoggedIn`, at the end of `placeNewPlayer`.
fn logged_in(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, player: &PlayerInfo) {
    shared.attach(|| ctx.remote());
    let snapshot = snapshot(ctx, player);
    let mut core = shared.lock();
    core.players.retain(|known| known.uuid != player.id.0);
    core.players.push(snapshot);
    server::logged_in(shared, &mut core, player.id.0, &player.name);
    if shared.config.force_voice_chat {
        let deadline = server::now_millis() + i64::from(shared.config.login_timeout);
        core.login_deadlines.push((player.id.0, deadline));
    }
}

/// The login timer of `force_voice_chat`: a player still without voice chat when it runs out is kicked.
fn kick_without_voice_chat(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>) {
    let now = server::now_millis();
    let due: Vec<u128> = {
        let mut core = shared.lock();
        if core.login_deadlines.is_empty() {
            return;
        }
        let (due, waiting): (Vec<(u128, i64)>, Vec<(u128, i64)>) = core.login_deadlines.drain(..).partition(|(_, deadline)| *deadline <= now);
        core.login_deadlines = waiting;
        due.into_iter().filter(|(player, _)| core.player(*player).is_some() && !core.compatible(*player)).map(|(player, _)| player).collect()
    };
    let message = Text::literal(config::format(&shared.translations.force_voicechat_kick_message, &[MOD_NAME, MOD_VERSION]));
    for player in due {
        ctx.kick(PlayerId(player), &message);
    }
}

/// A payload on one of the mod's channels: read as its codec reads it, then `FabricNetManager`'s receiver and
/// `Channel.onServerPacket`.
fn receive(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, payload: &Payload) {
    shared.attach(|| ctx.remote());
    let player = &payload.player;
    let packet = match Serverbound::read(&payload.channel, &payload.data) {
        Ok(packet) => packet,
        Err(refused) => {
            let reason = match refused {
                Refused::Malformed => MALFORMED.to_owned(),
                Refused::Extra(extra) => format!(
                    "Internal Exception: io.netty.handler.codec.DecoderException: java.io.IOException: Packet play/serverbound/minecraft:custom_payload (ServerboundCustomPayloadPacket) was larger than I expected, found {extra} bytes extra whilst reading packet serverbound/minecraft:custom_payload"
                ),
            };
            ctx.kick(player.id, &Text::translatable("disconnect.genericReason", vec![Text::literal(reason)]));
            return;
        }
    };
    let uuid = player.id.0;
    {
        let mut core = shared.lock();
        if !core.compatible(uuid) && !matches!(packet, Serverbound::RequestSecret { .. }) {
            return;
        }
        let rate = shared.config.tcp_rate_limit;
        if rate > 0 && !core.rate_limits.entry(uuid).or_insert_with(|| RateLimiter::new(rate)).try_acquire() {
            drop(core);
            shared.log(GAME_THREAD, LogLevel::Warn, &format!("Player {} exceeded packet rate limit", player.name));
            ctx.kick(player.id, &Text::translatable("disconnect.exceeded_packet_rate", Vec::new()).fallback("Kicked for exceeding packet rate limit"));
            return;
        }
    }
    match packet {
        Serverbound::RequestSecret { compatibility } => request_secret(shared, ctx, player, compatibility),
        Serverbound::UpdateState { disabled } => server::update_state(shared, &mut shared.lock(), uuid, &player.name, disabled),
        Serverbound::SetGroup { group, password } => {
            if !shared.config.enable_groups {
                return;
            }
            if !ctx.has_permission(player.id, GROUPS, 0) {
                ctx.send_action_bar(player.id, &Text::translatable("message.voicechat.no_group_permission", Vec::new()));
                return;
            }
            server::join_group(shared, &mut shared.lock(), group, uuid, &player.name, password.as_deref());
        }
        Serverbound::CreateGroup { name, password, kind } => {
            if !shared.config.enable_groups {
                return;
            }
            if !ctx.has_permission(player.id, GROUPS, 0) {
                ctx.send_action_bar(player.id, &Text::translatable("message.voicechat.no_group_permission", Vec::new()));
            } else if !valid_group_text(&name) {
                shared.log(GAME_THREAD, LogLevel::Warn, &format!("Player {} tried to create a group with an invalid name", player.name));
            } else if password.as_deref().is_some_and(|password| !valid_group_text(password)) {
                shared.log(GAME_THREAD, LogLevel::Warn, &format!("Player {} tried to create a group with an invalid password", display_name_string(player)));
            } else {
                let group = Group { id: calcite_java::uuid::random_uuid().unwrap_or_default(), name, password, persistent: false, hidden: false, kind };
                server::add_group(shared, &mut shared.lock(), group, Some((uuid, &player.name)));
            }
        }
        Serverbound::LeaveGroup => server::leave_group(shared, &mut shared.lock(), uuid, &player.name),
    }
}

/// The `request_secret` listener.
fn request_secret(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, player: &PlayerInfo, compatibility: i32) {
    shared.log(GAME_THREAD, LogLevel::Info, &format!("Received secret request of {} ({compatibility})", player.name));
    let mut core = shared.lock();
    core.compatibilities.insert(player.id.0, compatibility);
    if compatibility == COMPATIBILITY_VERSION {
        server::initialize_connection(shared, &mut core, player.id.0, &player.name, GAME_THREAD);
        return;
    }
    drop(core);
    shared.log(
        GAME_THREAD,
        LogLevel::Warn,
        &format!("Connected client {} has incompatible voice chat version (server={COMPATIBILITY_VERSION}, client={compatibility})", player.name),
    );
    let message = if compatibility <= 6 {
        Text::literal(config::format(&shared.translations.voicechat_not_compatible_message, &["2.6.x", MOD_NAME]))
    } else {
        Text::translatable("message.voicechat.incompatible_version", vec![Text::literal("2.6.x").bold(), Text::literal(MOD_NAME).bold()])
            .fallback("Your voice chat client version is not compatible with the server-side version.\nPlease install version %s of %s.")
    };
    ctx.send_message(player.id, &message);
}

/// `Voicechat.GROUP_REGEX`, `^[^\p{C}\s][^\p{C}]{0,23}$`: one to 24 characters, no control, format or private-use
/// character, and no whitespace first.
fn valid_group_text(text: &str) -> bool {
    let characters: Vec<char> = text.chars().collect();
    let Some(first) = characters.first() else {
        return false;
    };
    characters.len() <= 24 && !matches!(first, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r') && characters.iter().all(|character| !other_category(*character))
}

/// Whether a character is in Unicode's "other" categories that `\p{C}` matches: controls, format characters,
/// private use, and the noncharacters among the unassigned.
fn other_category(character: char) -> bool {
    let code = u32::from(character);
    character.is_control()
        || matches!(
            code,
            0xad | 0x600..=0x605
                | 0x61c
                | 0x6dd
                | 0x70f
                | 0x890..=0x891
                | 0x8e2
                | 0x180e
                | 0x200b..=0x200f
                | 0x202a..=0x202e
                | 0x2060..=0x2064
                | 0x2066..=0x206f
                | 0xfeff
                | 0xfff9..=0xfffb
                | 0x110bd
                | 0x110cd
                | 0x13430..=0x1343f
                | 0x1bca0..=0x1bca3
                | 0x1d173..=0x1d17a
                | 0xe0001
                | 0xe0020..=0xe007f
                | 0xe000..=0xf8ff
                | 0xf0000..=0xffffd
                | 0x100000..=0x10fffd
                | 0xfdd0..=0xfdef
        )
        || code & 0xfffe == 0xfffe
}

/// `player.getDisplayName()` as Java prints a component, for a player on no team: its contents, then its style, with
/// the hover's entity as an object without `toString`.
fn display_name_string(player: &PlayerInfo) -> String {
    let identity = calcite_java::uuid::random_uuid().unwrap_or_default() as u32 & 0x7fff_ffff;
    format!(
        "literal{{{name}}}[style={{clickEvent=SuggestCommand[command=/tell {name} ],hoverEvent=ShowEntity[entity=net.minecraft.network.chat.HoverEvent$EntityTooltipInfo@{identity:x}],insertion={name}}}]",
        name = player.name
    )
}

// `/voicechat` (`VoicechatCommands`).

/// `checkNoVoicechat`: the player who ran the command if their client has voice chat, or a failure.
fn voice_chat_player(shared: &Shared, context: &mut CommandContext) -> Option<PlayerId> {
    let Ok(player) = context.player_source() else {
        context.fail(Text::literal(shared.translations.player_command_message.clone()));
        return None;
    };
    if shared.lock().compatible(player.0) {
        return Some(player);
    }
    context.fail(Text::literal(config::format(&shared.translations.voicechat_needed_for_command_message, &[MOD_NAME])));
    None
}

fn message(key: &str, with: Vec<Text>) -> Text {
    Text::translatable(format!("message.voicechat.{key}"), with)
}

fn display_name(ctx: &Ctx<'_, VoiceChat>, player: PlayerId) -> Text {
    ctx.display_name(player).unwrap_or_else(|| Text::literal(""))
}

/// `help`: the usage of each subcommand the source may run.
fn help(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext) -> CommandResult {
    if voice_chat_player(shared, context).is_none() {
        return Ok(0);
    }
    let usage = ctx.command_usage(COMMAND, &context.source);
    for line in &usage {
        context.reply(Text::literal(format!("/{COMMAND} {line}")));
    }
    Ok(usage.len() as i32)
}

/// `test <target>`: a ping over UDP, whose answer arrives later.
fn test(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext) -> CommandResult {
    let Some(asker) = voice_chat_player(shared, context) else {
        return Ok(0);
    };
    let target = context.player("target")?;
    let mut core = shared.lock();
    let Some(server) = core.server.as_ref() else {
        context.reply(message("voice_chat_unavailable", Vec::new()));
        return Ok(1);
    };
    let connected = server.connections.contains(target.0);
    if !core.compatible(target.0) {
        drop(core);
        context.reply(message("player_no_voicechat", vec![display_name(ctx, target), Text::literal(MOD_NAME)]));
        return Ok(1);
    }
    if !connected {
        context.reply(message("client_not_connected", Vec::new()));
        return Ok(1);
    }
    context.reply(message("sending_ping", Vec::new()));
    match server::send_ping(shared, &mut core, target.0, asker) {
        Ok(()) => context.reply(message("ping_sent_waiting", Vec::new())),
        Err(error) => {
            let reason = error.to_string();
            let reason = reason.split(" (os error").next().unwrap_or_default().to_owned();
            context.reply(message("failed_to_send_ping", vec![Text::literal(reason.clone())]));
            shared.log(GAME_THREAD, LogLevel::Warn, &format!("Failed to send ping\njava.io.IOException: {reason}"));
        }
    }
    Ok(1)
}

/// `invite <target>`: a clickable invitation into the inviter's group.
fn invite(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext) -> CommandResult {
    let Some(source) = voice_chat_player(shared, context) else {
        return Ok(0);
    };
    let core = shared.lock();
    let Some(server) = core.server.as_ref() else {
        context.reply(message("voice_chat_unavailable", Vec::new()));
        return Ok(1);
    };
    let Some(group_id) = server.states.get(source.0).and_then(|state| state.group) else {
        context.reply(message("not_in_group", Vec::new()));
        return Ok(1);
    };
    let target = context.player("target")?;
    let Some(group) = server.groups.get(group_id).cloned() else {
        return Ok(1);
    };
    let compatible = core.compatible(target.0);
    drop(core);
    if !compatible {
        context.reply(message("player_no_voicechat", vec![display_name(ctx, target), Text::literal(MOD_NAME)]));
        return Ok(1);
    }
    let password = group.password.as_deref().map_or_else(String::new, |password| format!(" {}", escape_if_required(password)));
    let accept = message("accept_invite", Vec::new())
        .run_command(format!("/{COMMAND} join {}{password}", uuid_to_string(group.id)))
        .hover(message("accept_invite.hover", Vec::new()));
    let invitation = message(
        "invite",
        vec![display_name(ctx, source), Text::literal(group.name).color(Color::Gray), Text::translatable("chat.square_brackets", vec![accept]).color(Color::Green)],
    );
    ctx.send_message(target, &invitation);
    context.reply(message("invite_successful", vec![display_name(ctx, target)]));
    Ok(1)
}

/// `StringArgumentType.escapeIfRequired`.
fn escape_if_required(text: &str) -> String {
    if text.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | '+')) {
        return text.to_owned();
    }
    let mut escaped = String::from("\"");
    for character in text.chars() {
        if matches!(character, '\\' | '"') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped.push('"');
    escaped
}

/// The checks of the private `joinGroup(source)`: groups on, a voice server, and the player may use groups.
fn may_join(shared: &Shared, ctx: &Ctx<'_, VoiceChat>, context: &mut CommandContext, player: PlayerId) -> bool {
    if !shared.config.enable_groups {
        context.fail(message("groups_disabled", Vec::new()));
        return false;
    }
    if shared.lock().server.is_none() {
        context.reply(message("voice_chat_unavailable", Vec::new()));
        return false;
    }
    if !ctx.has_permission(player, GROUPS, 0) {
        context.reply(message("no_group_permission", Vec::new()));
        return false;
    }
    true
}

/// The password argument, or none when it is empty.
fn password(context: &CommandContext, given: bool) -> Result<Option<String>, calcite_mod_api::CommandError> {
    if !given {
        return Ok(None);
    }
    let password = context.string("password")?;
    Ok(if password.is_empty() { None } else { Some(password.to_owned()) })
}

/// The private `joinGroup(source, server, groupID, password)`.
fn join(shared: &Shared, ctx: &Ctx<'_, VoiceChat>, context: &mut CommandContext, player: PlayerId, group: u128, password: Option<&str>) -> CommandResult {
    let mut core = shared.lock();
    let Some(name) = core.server.as_ref().and_then(|server| server.groups.get(group)).map(|group| group.name.clone()) else {
        context.fail(message("group_does_not_exist", Vec::new()));
        return Ok(1);
    };
    let player_name = ctx.player(player).map(|info| info.name).unwrap_or_default();
    server::join_group(shared, &mut core, group, player.0, &player_name, password);
    context.reply(message("join_successful", vec![Text::literal(name).color(Color::Gray)]));
    Ok(1)
}

fn join_by_id(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext, with_password: bool) -> CommandResult {
    let Some(player) = voice_chat_player(shared, context) else {
        return Ok(0);
    };
    let group = context.uuid("group_id")?;
    let password = password(context, with_password)?;
    if !may_join(shared, ctx, context, player) {
        return Ok(1);
    }
    join(shared, ctx, context, player, group, password.as_deref())
}

fn join_by_name(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext, with_password: bool) -> CommandResult {
    let Some(player) = voice_chat_player(shared, context) else {
        return Ok(0);
    };
    let name = context.string("group_name")?.to_owned();
    let password = password(context, with_password)?;
    if !may_join(shared, ctx, context, player) {
        return Ok(1);
    }
    let matching: Vec<u128> = shared.lock().server.as_ref().map(|server| server.groups.iter().filter(|(_, group)| group.name == name).map(|(id, _)| id).collect()).unwrap_or_default();
    match matching[..] {
        [] => {
            context.fail(message("group_does_not_exist", Vec::new()));
            Ok(1)
        }
        [group] => join(shared, ctx, context, player, group, password.as_deref()),
        _ => {
            context.fail(message("group_name_not_unique", Vec::new()));
            Ok(1)
        }
    }
}

/// `leave`.
fn leave(shared: &Shared, ctx: &mut Ctx<'_, VoiceChat>, context: &mut CommandContext) -> CommandResult {
    let Some(player) = voice_chat_player(shared, context) else {
        return Ok(0);
    };
    if !shared.config.enable_groups {
        context.fail(message("groups_disabled", Vec::new()));
        return Ok(1);
    }
    let mut core = shared.lock();
    let Some(server) = core.server.as_ref() else {
        context.reply(message("voice_chat_unavailable", Vec::new()));
        return Ok(1);
    };
    if server.states.get(player.0).is_some_and(|state| state.group.is_some()) {
        let name = ctx.player(player).map(|info| info.name).unwrap_or_default();
        server::leave_group(shared, &mut core, player.0, &name);
        context.reply(message("leave_successful", Vec::new()));
    } else {
        context.reply(message("not_in_group", Vec::new()));
    }
    Ok(1)
}

/// `GroupNameSuggestionProvider`: every group's name once, quoted when it has a space.
fn group_names(shared: &Shared, start: usize) -> Suggested {
    let core = shared.lock();
    let mut texts: Vec<String> = Vec::new();
    for group in core.server.iter().flat_map(|server| server.groups.values()) {
        let text = if group.name.contains(' ') { format!("\"{}\"", group.name) } else { group.name.clone() };
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    Suggested { start, texts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_texts_follow_the_regex() {
        assert!(valid_group_text("My group"));
        assert!(!valid_group_text(" leading"));
        assert!(!valid_group_text(""));
        assert!(!valid_group_text("bell\u{7}"));
        assert!(valid_group_text(&"x".repeat(24)));
        assert!(!valid_group_text(&"x".repeat(25)));
        assert!(!valid_group_text("private\u{e000}"));
    }

    #[test]
    fn passwords_are_quoted_when_needed() {
        assert_eq!(escape_if_required("abc-1.2"), "abc-1.2");
        assert_eq!(escape_if_required("a b\"c"), "\"a b\\\"c\"");
    }
}
