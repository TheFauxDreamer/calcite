//! `/dh` (`CommandInitializer`): `help`, `debug`, `config <name> [value]` and `pregen`, for permission level 4.

use calcite_mod_api::{ArgType, CommandContext, CommandError, CommandResult, Node, literal};
use calcite_mod_api::{Ctx, Registrar, Text};

use crate::DistantHorizons;

/// `Permissions.COMMANDS_OWNER`.
const LEVEL: u8 = 4;

/// `HelpCommand.getHelpString`.
pub const HELP: &str = "Distant Horizons commands:\n\
§e/dh help§r - Show this command summary.\n  Shape: /dh help\n\n\
§e/dh config <name> [value]§r - Read a config entry, or set it when a value is provided.\n  Shapes: /dh config <name>; /dh config <name> <value>\n  Config key names can be viewed with /help dh config.\n  Use /dh config <name> without a value for the entry description and current value.\n\n\
§e/dh debug§r - Print Distant Horizons debug/F3 information.\n  Shape: /dh debug\n\n\
§e/dh pregen status§r - Show current pregeneration progress.\n  Shape: /dh pregen status\n\
§e/dh pregen start <dimension> <x> <z> <chunkRadius>§r - Start pregeneration around a block position.\n  Shape: /dh pregen start <dimension> <x> <z> <chunkRadius>\n\
§e/dh pregen stop§r - Cancel the running pregeneration task.\n  Shape: /dh pregen stop\n\n\
Examples:\n  /dh config generation.plan\n  /dh config generation.plan SURFACE_THEN_CHUNKS\n  /dh config generation.bounds.radiusInChunks 512\n  /dh pregen status\n  /dh pregen start minecraft:overworld 0 0 256";

/// What an entry's command takes.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Integer(i32, i32),
    Double(f64, f64),
    Bool,
    Text,
    /// One literal per selectable value.
    Choice(&'static [&'static str]),
}

/// A config entry with a chat command name.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    pub chat: &'static str,
    pub path: &'static str,
    pub kind: Kind,
}

const LOGGER_LEVELS: &[&str] = &["ALL", "DEBUG", "INFO", "WARN", "ERROR", "DISABLED"];

/// The 28 entries with a chat command name, in the order DH registers them.
pub fn settings() -> Vec<Setting> {
    let processors = std::thread::available_parallelism().map_or(1, |count| count.get()) as i32;
    let setting = |chat, path, kind| Setting { chat, path, kind };
    let mut all = vec![
        setting("common.threadPreset", "client.threadPresetSetting", Kind::Choice(&["MINIMAL_IMPACT", "LOW_IMPACT", "BALANCED", "AGGRESSIVE", "I_PAID_FOR_THE_WHOLE_CPU"])),
        setting("generation.plan", "common.worldGenerator.generatorPlan", Kind::Choice(&["SURFACE_THEN_CHUNKS", "SURFACE_ONLY", "CHUNKS_ONLY", "DISABLED"])),
        setting("generation.chunkMode", "common.worldGenerator.chunkGeneratorMode", Kind::Choice(&["PRE_EXISTING_ONLY", "FEATURES", "INTERNAL_SERVER"])),
        setting("generation.logInterval", "common.worldGenerator.generationProgressDisplayIntervalInSeconds", Kind::Integer(1, 60 * 60 * 4)),
        setting("generation.bounds.centerChunk.x", "common.worldGenerator.generationCenterChunkX", Kind::Integer(i32::MIN, i32::MAX)),
        setting("generation.bounds.centerChunk.z", "common.worldGenerator.generationCenterChunkZ", Kind::Integer(i32::MIN, i32::MAX)),
        setting("generation.bounds.radiusInChunks", "common.worldGenerator.generationMaxChunkRadius", Kind::Integer(0, i32::MAX)),
        setting("threading.numberOfThreads", "common.multiThreading.numberOfThreads", Kind::Integer(1, processors)),
        setting("threading.threadRunTimeRatio", "common.multiThreading.threadRunTimeRatio", Kind::Double(0.01, 1.0)),
        setting("logging.globalFileMaxLevel", "common.logging.globalFileMaxLevel", Kind::Choice(LOGGER_LEVELS)),
        setting("logging.globalChatMaxLevel", "common.logging.globalChatMaxLevel", Kind::Choice(LOGGER_LEVELS)),
        setting("logging.logWorldGenEvent", "common.logging.logWorldGenEventToFile", Kind::Choice(LOGGER_LEVELS)),
        setting("logging.logWorldGenLoadEvent", "common.logging.logWorldGenChunkLoadEventToFile", Kind::Choice(LOGGER_LEVELS)),
        setting("logging.logNetworkEvent", "common.logging.logNetworkEventToFile", Kind::Choice(LOGGER_LEVELS)),
        setting("logging.logConnectionConfigChanges", "common.logging.logConnectionConfigChangesToFile", Kind::Choice(LOGGER_LEVELS)),
        setting("levelKeys.send", "server.sendLevelKeys", Kind::Bool),
        setting("levelKeys.serverKey", "server.serverKey", Kind::Text),
        setting("levelKeys.prefix", "server.levelKeyPrefix", Kind::Text),
        setting("generation.requestRateLimit", "server.generationRequestRateLimit", Kind::Integer(1, 100)),
        setting("generation.maxRequestDistance", "server.maxGenerationRequestDistance", Kind::Integer(256, 4096)),
        setting("generation.savedLodsOnly", "server.savedLodsOnly", Kind::Bool),
        setting("realTimeUpdates.enable", "server.enableRealTimeUpdates", Kind::Bool),
        setting("realTimeUpdates.playerDistance", "server.realTimeUpdateDistanceRadiusInChunks", Kind::Integer(32, 4096)),
        setting("syncOnLoad.enable", "server.synchronizeOnLoad", Kind::Bool),
        setting("syncOnLoad.rateLimit", "server.syncOnLoadRateLimit", Kind::Integer(1, 100)),
        setting("syncOnLoad.maxRequestDistance", "server.maxSyncOnLoadRequestDistance", Kind::Integer(256, 4096)),
        setting("common.playerBandwidthLimit", "server.playerBandwidthLimit", Kind::Integer(0, 1_000_000)),
        setting("common.globalBandwidthLimit", "server.globalBandwidthLimit", Kind::Integer(0, 10_000_000)),
    ];
    // `ConfigHandler.configBaseList` order: the categories as `Config.Client.Advanced` lists them.
    all.sort_by_key(|setting| crate::config_file::registration_index(setting.path));
    all
}

/// The entries `SessionConfig` follows: setting one sends every player the session config again.
pub const SESSION_PATHS: [&str; 12] = [
    "common.worldGenerator.generatorPlan",
    "server.maxGenerationRequestDistance",
    "common.worldGenerator.generationCenterChunkX",
    "common.worldGenerator.generationCenterChunkZ",
    "common.worldGenerator.generationMaxChunkRadius",
    "server.generationRequestRateLimit",
    "server.enableRealTimeUpdates",
    "server.realTimeUpdateDistanceRadiusInChunks",
    "server.synchronizeOnLoad",
    "server.maxSyncOnLoadRequestDistance",
    "server.syncOnLoadRateLimit",
    "server.playerBandwidthLimit",
];

/// Java's `Double.toString` for the plain values a config holds.
pub fn java_double(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e7 { format!("{value:.1}") } else { format!("{value}") }
}

/// A value as `toString` shows it.
pub fn shown(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn config_node() -> Node<DistantHorizons> {
    let mut config = literal::<DistantHorizons>("config");
    for setting in settings() {
        let Setting { chat, path, kind } = setting;
        let mut node = literal::<DistantHorizons>(chat).executes(move |mod_, _, context| {
            context.reply(Text::literal(mod_.describe(chat, path)));
            Ok(1)
        });
        node = match kind {
            Kind::Choice(values) => values.iter().fold(node, |node, &value| {
                node.literal(value, move |choice| choice.executes(move |mod_, ctx, context| mod_.set_config(ctx, context, chat, path, toml::Value::String(value.to_owned()))))
            }),
            Kind::Integer(min, max) => node.argument("value", ArgType::Integer { min: Some(min), max: Some(max) }, move |argument| {
                argument.executes(move |mod_, ctx, context| {
                    let value = context.integer("value")?;
                    mod_.set_config(ctx, context, chat, path, toml::Value::Integer(i64::from(value)))
                })
            }),
            Kind::Double(min, max) => node.argument("value", ArgType::Double { min: Some(min), max: Some(max) }, move |argument| {
                argument.executes(move |mod_, ctx, context| {
                    let value = context.double("value")?;
                    mod_.set_config(ctx, context, chat, path, toml::Value::String(java_double(value)))
                })
            }),
            Kind::Bool => node.argument("value", ArgType::Bool, move |argument| {
                argument.executes(move |mod_, ctx, context| {
                    let value = context.boolean("value")?;
                    mod_.set_config(ctx, context, chat, path, toml::Value::Boolean(value))
                })
            }),
            Kind::Text => node.argument("value", ArgType::QuotedString, move |argument| {
                argument.executes(move |mod_, ctx, context| {
                    let value = context.string("value")?.to_owned();
                    mod_.set_config(ctx, context, chat, path, toml::Value::String(value))
                })
            }),
        };
        config = config.then(node);
    }
    config
}

fn pregen_node() -> Node<DistantHorizons> {
    literal::<DistantHorizons>("pregen")
        .literal("status", |status| {
            status.executes(|mod_, _, context| {
                context.reply(Text::literal(mod_.pregen_status().unwrap_or_else(|| "Pregen is not running".to_owned())));
                Ok(1)
            })
        })
        .literal("start", |start| {
            start.argument("dimension", ArgType::Dimension, |dimension| {
                dimension.argument("origin", ArgType::ColumnPos, |origin| {
                    origin.argument("chunkRadius", ArgType::Integer { min: Some(32), max: None }, |radius| radius.executes(pregen_start))
                })
            })
        })
        .literal("stop", |stop| {
            stop.executes(|mod_, _, context| {
                if !mod_.stop_pregen() {
                    context.fail(Text::literal("Pregen is not running"));
                }
                Ok(1)
            })
        })
}

/// `pregenStart`: the start is announced before the dimension is checked.
fn pregen_start(mod_: &mut DistantHorizons, ctx: &mut Ctx<'_, DistantHorizons>, context: &mut CommandContext) -> CommandResult {
    context.reply_to_ops(Text::literal("Starting pregen. Progress will be in the server console."));
    let dimension = context.string("dimension")?.to_owned();
    if !ctx.levels().iter().any(|level| level.0 == dimension) {
        return Err(CommandError::new(Text::translatable("argument.dimension.invalid", vec![Text::literal(dimension)])));
    }
    let origin = context.block_pos("origin")?;
    let radius = context.integer("chunkRadius")?;
    let source = context.player_source().ok();
    mod_.start_pregen(ctx, &dimension, (origin.x, origin.z), radius, source);
    Ok(1)
}

pub fn register(registrar: &mut Registrar<DistantHorizons>) {
    registrar.command("dh", |root| {
        root.requires_level(LEVEL)
            .then(config_node())
            .literal("help", |help| {
                help.executes(|_, _, context| {
                    context.reply(Text::literal(HELP));
                    Ok(1)
                })
            })
            .literal("debug", |debug| {
                debug.executes(|mod_, _, context| {
                    context.reply(Text::literal(mod_.debug_text()));
                    Ok(1)
                })
            })
            .then(pregen_node())
    });
}
