//! Copper Rails 1.1.0 (`copper_rails`), rewritten for Calcite: copper rails that let minecarts go faster, 2x by default.
//!
//! The four blocks come from a modpack build (`CALCITE_MODPACK`, see `tools/modpack-extract.sh`), which takes their
//! states, shapes and sounds, and the vanilla rail behaviour of the classes they extend, from the mod on a Fabric
//! server. This crate ports what the original changes with Mixins and its own code:
//! - minecarts take the copper powered and activator rails for vanilla powered and activator rails
//!   (`PoweredRailCheckMixin`),
//! - a cart's top speed on copper track (`CopperSpeed`, through `MinecartMaxSpeedMixin` and
//!   `MinecartBehaviorMaxSpeedMixin`),
//! - the harder push of copper powered rails in the old minecart behaviour (`PoweredRailPushMixin`),
//! - `config/copper_rails.properties`, reread within about 2 seconds of a change, and the `/copperrails` command.
//!
//! Its recipes, loot tables and tags come with the modpack build, as Fabric loads them from the jar. It logs the
//! original's lines at the original's moments. Not ported: the `copperrails.cornerCap` Java system property, which stays
//! at its default of 0.5.

mod settings;
mod speed;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use calcite_mod_api::{ArgType, CommandContext, CommandResult, Ctx, LogLevel, Mod, Registrar, Text, config};

pub use settings::{MAX_SPEED, MIN_SPEED, Settings, java_fixed};
pub use speed::{CORNER_CAP, FastCarts};

pub const COPPER_RAIL: &str = "copper_rails:copper_rail";
pub const COPPER_POWERED_RAIL: &str = "copper_rails:copper_powered_rail";
pub const COPPER_DETECTOR_RAIL: &str = "copper_rails:copper_detector_rail";
pub const COPPER_ACTIVATOR_RAIL: &str = "copper_rails:copper_activator_rail";

/// Ticks between checks of the settings file: the original checks at most every 2 seconds.
const RELOAD_TICKS: u64 = 40;
/// The minecart class the original looks for in 26.4 before it says it hooks minecart physics.
const MINECART_CLASS: &str = "net/minecraft/world/entity/vehicle/minecart/AbstractMinecart.class";

pub struct CopperRails {
    settings: Arc<Settings>,
    fast: Arc<FastCarts>,
    path: PathBuf,
    modified: Option<SystemTime>,
    notes: Vec<settings::Note>,
    ticks: u64,
}

impl Default for CopperRails {
    fn default() -> CopperRails {
        CopperRails::at(config::path(settings::FILE))
    }
}

impl CopperRails {
    /// Keeps its settings at `path` instead of `config/copper_rails.properties`.
    pub fn at(path: PathBuf) -> CopperRails {
        CopperRails { settings: Arc::default(), fast: Arc::default(), path, modified: None, notes: Vec::new(), ticks: 0 }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn load(&mut self) {
        let (modified, notes) = settings::load(&self.settings, &self.path);
        self.modified = modified;
        self.notes.extend(notes);
    }

    fn save(&mut self) {
        let (modified, notes) = settings::save(&self.settings, &self.path);
        self.modified = modified.or(self.modified);
        self.notes.extend(notes);
    }

    /// The original logs through its own logger, which adds nothing to the line, so neither does this.
    fn log_notes(&mut self, ctx: &Ctx<'_, CopperRails>) {
        for (level, line) in std::mem::take(&mut self.notes) {
            ctx.log(level, &line);
        }
    }

    /// `CopperRailsConfig.maybeReload`: rereads the file when it changed on disk.
    fn maybe_reload(&mut self, ctx: &mut Ctx<'_, CopperRails>) {
        self.ticks += 1;
        if !self.ticks.is_multiple_of(RELOAD_TICKS) {
            return;
        }
        let now = settings::modified(&self.path);
        if now.is_some() && now != self.modified {
            self.load();
            let settings = &self.settings;
            let line = format!(
                "[Copper Rails] Config reloaded: rail {}x, powered rail {}x, corner momentum {}",
                settings::java_double(settings.rail()),
                settings::java_double(settings.powered()),
                settings.corner_momentum()
            );
            self.log_notes(ctx);
            ctx.log(LogLevel::Info, &line);
        }
    }

    /// `/copperrails`: the settings, to the source and to operators.
    fn status(&mut self, ctx: &mut Ctx<'_, CopperRails>, context: &mut CommandContext) -> CommandResult {
        self.log_notes(ctx);
        context.reply_to_ops(Text::literal(status_line(&self.settings)));
        Ok(1)
    }

    fn set(&mut self, ctx: &mut Ctx<'_, CopperRails>, context: &mut CommandContext, change: impl FnOnce(&Settings, f64)) -> CommandResult {
        change(&self.settings, context.double("multiplier")?);
        self.save();
        self.status(ctx, context)
    }
}

/// The original's status line.
pub fn status_line(settings: &Settings) -> String {
    let rail = settings.rail();
    let powered = settings.powered();
    format!(
        "[Copper Rails] Copper Rail: {}x ({} blocks/s)  |  Copper Powered Rail: {}x ({} blocks/s)  |  Corner momentum: {}",
        java_fixed(rail, 2),
        java_fixed(rail * 8.0, 1),
        java_fixed(powered, 2),
        java_fixed(powered * 8.0, 1),
        if settings.corner_momentum() { "ON" } else { "OFF" }
    )
}

fn speed_argument() -> ArgType {
    ArgType::Double { min: Some(MIN_SPEED), max: Some(MAX_SPEED) }
}

impl Mod for CopperRails {
    fn id(&self) -> &'static str {
        "copper_rails"
    }

    fn init(&mut self, registrar: &mut Registrar<Self>) {
        // `CopperRails.onInitialize`: the settings, then the same lines, while the server starts.
        self.load();
        for (level, line) in std::mem::take(&mut self.notes) {
            registrar.log(level, line);
        }
        registrar.log(LogLevel::Info, format!("[Copper Rails] Hooking minecart physics in {MINECART_CLASS}"));
        registrar.log(
            LogLevel::Info,
            format!(
                "[Copper Rails] Copper rail speed {}x, copper powered rail speed {}x (change in game with /copperrails)",
                settings::java_double(self.settings.rail()),
                settings::java_double(self.settings.powered())
            ),
        );
        registrar.block_behaves_like(COPPER_POWERED_RAIL, "minecraft:powered_rail");
        registrar.block_behaves_like(COPPER_ACTIVATOR_RAIL, "minecraft:activator_rail");
        let (settings, fast) = (Arc::clone(&self.settings), Arc::clone(&self.fast));
        registrar.minecart_max_speed(move |cart| speed::boosted(&settings, &fast, cart));
        let settings = Arc::clone(&self.settings);
        registrar.powered_rail_push(move |rail, push| speed::push(&settings, rail, push));
        registrar.on_end_server_tick(CopperRails::maybe_reload);
        registrar.command("copperrails", |node| {
            node.requires_level(2)
                .executes(CopperRails::status)
                .literal("speed", |speed| {
                    speed
                        .literal("rail", |rail| {
                            rail.argument("multiplier", speed_argument(), |multiplier| {
                                multiplier.executes(|rails, ctx, context| rails.set(ctx, context, Settings::set_rail))
                            })
                        })
                        .literal("powered", |powered| {
                            powered.argument("multiplier", speed_argument(), |multiplier| {
                                multiplier.executes(|rails, ctx, context| rails.set(ctx, context, Settings::set_powered))
                            })
                        })
                        .literal("both", |both| {
                            both.argument("multiplier", speed_argument(), |multiplier| {
                                multiplier.executes(|rails, ctx, context| {
                                    rails.set(ctx, context, |settings, speed| {
                                        settings.set_rail(speed);
                                        settings.set_powered(speed);
                                    })
                                })
                            })
                        })
                })
                .literal("cornermomentum", |corner| {
                    corner.argument("enabled", ArgType::Bool, |enabled| {
                        enabled.executes(|rails, ctx, context| {
                            rails.settings.set_corner_momentum(context.boolean("enabled")?);
                            rails.save();
                            rails.status(ctx, context)
                        })
                    })
                })
                .literal("reload", |reload| {
                    reload.executes(|rails, ctx, context| {
                        rails.load();
                        rails.status(ctx, context)
                    })
                })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::load;
    use calcite_mod_api::testing::FakeServer;

    #[test]
    fn the_command_changes_and_saves_the_settings() {
        let dir = std::env::temp_dir().join(format!("copper-rails-mod-{}", std::process::id()));
        let path = dir.join(settings::FILE);
        let mut loaded = load(CopperRails::at(path.clone()));
        let mut server = FakeServer::default();
        let op = server.add_player("Alex");
        server.player_mut(op).op_level = 2;
        server.run(&mut *loaded, op, "copperrails speed both 3").unwrap();
        let replies = server.run(&mut *loaded, op, "copperrails cornermomentum false").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("copper_rail_speed=3.0\ncopper_powered_rail_speed=3.0\n"), "{text}");
        assert!(text.ends_with("corner_momentum=false\n"));
        assert_eq!(
            replies,
            vec!["[Copper Rails] Copper Rail: 3.00x (24.0 blocks/s)  |  Copper Powered Rail: 3.00x (24.0 blocks/s)  |  Corner momentum: OFF".to_owned()]
        );
        assert!(server.run(&mut *loaded, op, "copperrails speed rail 4").is_err(), "4 is above the 3.5 limit");
        let player = server.add_player("Steve");
        assert!(server.run(&mut *loaded, player, "copperrails").is_err(), "the command needs op level 2");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_default_status_reads_like_the_original() {
        assert_eq!(
            status_line(&Settings::default()),
            "[Copper Rails] Copper Rail: 2.00x (16.0 blocks/s)  |  Copper Powered Rail: 2.00x (16.0 blocks/s)  |  Corner momentum: ON"
        );
    }
}
