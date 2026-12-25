//! Named homes per player: `/sethome [name]`, `/home [name]`, `/delhome <name>` and `/homes`. Teleporting home costs
//! experience levels, as `config/homes.toml` sets (5 by default); a player without enough is refused, and one with
//! `homes.free`, which only `permissions.toml` grants, never pays.
//!
//! The Fabric version of this registers the commands with `CommandRegistrationCallback`, guards them with
//! `Permissions.require("homes.<command>", 0)`, and keeps the homes in a `PersistentState`.

use std::collections::BTreeMap;

use calcite_mod_api::{ArgType, Color, CommandContext, CommandError, CommandResult, Ctx, LevelId, LogLevel, Mod, PlayerId, Registrar, Text, config};
use serde::{Deserialize, Serialize};

const DEFAULT_NAME: &str = "home";
/// How many homes a player may set, unless they have `homes.unlimited`.
pub const LIMIT: usize = 5;
pub const CONFIG: &str = "homes.toml";
/// Above any operator's level: only a grant in `permissions.toml` makes a player's teleports free.
const FREE_LEVEL: u8 = 5;

/// `config/homes.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Experience levels each `/home` costs; 0 makes it free.
    pub home_cost_levels: i32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { home_cost_levels: 5 }
    }
}

const SETTINGS_HEADER: &str = "# Experience levels each /home costs. 0 makes teleporting home free.\n# Players granted homes.free in permissions.toml never pay.\n";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub level: LevelId,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
}

#[derive(Default)]
pub struct Homes {
    homes: BTreeMap<PlayerId, BTreeMap<String, Home>>,
    settings: Settings,
    /// A problem with the settings file, to log at startup.
    problem: Option<String>,
}

impl Mod for Homes {
    fn id(&self) -> &'static str {
        "homes"
    }

    fn init(&mut self, registrar: &mut Registrar<Homes>) {
        if let Some(problem) = self.problem.take() {
            registrar.log(LogLevel::Warn, format!("[homes] {problem}; teleporting home costs {} levels", self.settings.home_cost_levels));
        }
        registrar.saved_data(|homes| &mut homes.homes);
        registrar.command("sethome", |node| {
            node.requires_permission("homes.sethome", 0)
                .executes(|homes, ctx, context| homes.set(ctx, context, DEFAULT_NAME))
                .argument("name", ArgType::Word, |name| {
                    name.executes(|homes, ctx, context| {
                        let name = context.string("name")?.to_owned();
                        homes.set(ctx, context, &name)
                    })
                })
        });
        registrar.command("home", |node| {
            node.requires_permission("homes.home", 0)
                .executes(|homes, ctx, context| homes.go(ctx, context, DEFAULT_NAME))
                .argument("name", ArgType::Word, |name| {
                    name.executes(|homes, ctx, context| {
                        let name = context.string("name")?.to_owned();
                        homes.go(ctx, context, &name)
                    })
                })
        });
        registrar.command("delhome", |node| {
            node.requires_permission("homes.delhome", 0).argument("name", ArgType::Word, |name| name.executes(Homes::delete))
        });
        registrar.command("homes", |node| node.requires_permission("homes.home", 0).executes(Homes::list));
    }
}

impl Homes {
    /// The mod with these settings, without reading the file.
    pub fn with(settings: Settings) -> Homes {
        Homes { settings, ..Homes::default() }
    }

    /// The mod with the settings from `config/homes.toml`, which is written with the defaults when it does not exist.
    pub fn from_file() -> Homes {
        let path = config::path(CONFIG);
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(settings) => Homes::with(settings),
                Err(error) => Homes { problem: Some(format!("{} is not valid: {error}", path.display())), ..Homes::default() },
            },
            Err(_) => {
                let settings = Settings::default();
                let text = toml::to_string(&settings).map(|body| format!("{SETTINGS_HEADER}{body}"));
                let written = text.map_err(|error| error.to_string()).and_then(|text| {
                    if let Some(folder) = path.parent() {
                        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
                    }
                    std::fs::write(&path, text).map_err(|error| error.to_string())
                });
                Homes { problem: written.err().map(|error| format!("cannot write {}: {error}", path.display())), ..Homes::with(settings) }
            }
        }
    }

    pub fn get(&self, player: PlayerId, name: &str) -> Option<&Home> {
        self.homes.get(&player)?.get(name)
    }

    fn set(&mut self, ctx: &mut Ctx<'_, Homes>, context: &mut CommandContext, name: &str) -> CommandResult {
        let player = context.player_source()?;
        let info = ctx.player(player).ok_or_else(|| CommandError::new("You are not in the game"))?;
        let unlimited = ctx.has_permission(player, "homes.unlimited", 2);
        let homes = self.homes.entry(player).or_default();
        if !homes.contains_key(name) && homes.len() >= LIMIT && !unlimited {
            return Err(CommandError::new(format!("You already have {LIMIT} homes. Delete one with /delhome first.")));
        }
        homes.insert(name.to_owned(), Home { level: info.level, position: info.position, rotation: info.rotation });
        context.reply(Text::literal(format!("Home {name} set")).color(Color::Green));
        Ok(1)
    }

    fn go(&mut self, ctx: &mut Ctx<'_, Homes>, context: &mut CommandContext, name: &str) -> CommandResult {
        let player = context.player_source()?;
        let home = self.get(player, name).cloned().ok_or_else(|| CommandError::new(format!("You have no home called {name}")))?;
        let cost = if ctx.has_permission(player, "homes.free", FREE_LEVEL) { 0 } else { self.settings.home_cost_levels.max(0) };
        if cost > 0 {
            let level = ctx.experience_level(player).unwrap_or(0);
            if level < cost {
                return Err(CommandError::new(format!("Teleporting home costs {cost} {}; you have {level}", levels(cost))));
            }
        }
        ctx.teleport(player, &home.level, home.position, Some(home.rotation)).map_err(CommandError::new)?;
        if cost > 0 {
            ctx.take_experience_levels(player, cost);
            context.reply(Text::literal(format!("Teleported to {name} for {cost} {}", levels(cost))).color(Color::Green));
        } else {
            context.reply(Text::literal(format!("Teleported to {name}")).color(Color::Green));
        }
        Ok(1)
    }

    fn delete(&mut self, _: &mut Ctx<'_, Homes>, context: &mut CommandContext) -> CommandResult {
        let player = context.player_source()?;
        let name = context.string("name")?.to_owned();
        let removed = self.homes.get_mut(&player).and_then(|homes| homes.remove(&name));
        if removed.is_none() {
            return Err(CommandError::new(format!("You have no home called {name}")));
        }
        if self.homes.get(&player).is_some_and(BTreeMap::is_empty) {
            self.homes.remove(&player);
        }
        context.reply(Text::literal(format!("Home {name} deleted")).color(Color::Green));
        Ok(1)
    }

    fn list(&mut self, _: &mut Ctx<'_, Homes>, context: &mut CommandContext) -> CommandResult {
        let player = context.player_source()?;
        let names: Vec<&String> = self.homes.get(&player).map(|homes| homes.keys().collect()).unwrap_or_default();
        if names.is_empty() {
            context.reply(Text::literal("You have no homes. Set one with /sethome").color(Color::Gray));
            return Ok(0);
        }
        let mut line = Text::literal(format!("Homes ({}): ", names.len())).color(Color::Gold);
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                line = line.append(Text::literal(", ").color(Color::Gray));
            }
            let link = Text::literal(name.as_str()).color(Color::Aqua).run_command(format!("/home {name}")).hover(Text::literal(format!("Teleport to {name}")));
            line = line.append(link);
        }
        let count = names.len();
        context.reply(line);
        Ok(i32::try_from(count).unwrap_or(i32::MAX))
    }
}

fn levels(count: i32) -> &'static str {
    if count == 1 { "level" } else { "levels" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::testing::FakeServer;

    #[test]
    fn a_home_brings_the_player_back() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::with(Settings { home_cost_levels: 0 }));
        assert_eq!(server.run(&mut *homes, steve, "sethome base"), Ok(vec!["Home base set".to_owned()]));
        server.move_player(steve, [100.0, 70.0, -20.0]);
        assert_eq!(server.run(&mut *homes, steve, "home base"), Ok(vec!["Teleported to base".to_owned()]));
        assert_eq!(server.teleports, vec![(steve, LevelId::overworld(), [0.5, 64.0, 0.5])]);
        assert_eq!(server.run(&mut *homes, steve, "home attic"), Err("You have no home called attic".to_owned()));
    }

    #[test]
    fn the_default_home_needs_no_name() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::with(Settings { home_cost_levels: 0 }));
        server.run(&mut *homes, steve, "sethome").unwrap();
        server.run(&mut *homes, steve, "home").unwrap();
        assert_eq!(server.teleports.len(), 1);
    }

    #[test]
    fn a_home_costs_levels() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::default());
        server.run(&mut *homes, steve, "sethome").unwrap();
        server.experience.insert(steve, 4);
        assert_eq!(server.run(&mut *homes, steve, "home"), Err("Teleporting home costs 5 levels; you have 4".to_owned()));
        assert!(server.teleports.is_empty());
        server.experience.insert(steve, 12);
        assert_eq!(server.run(&mut *homes, steve, "home"), Ok(vec!["Teleported to home for 5 levels".to_owned()]));
        assert_eq!(server.experience[&steve], 7);
        server.permissions.insert((steve, "homes.free".to_owned()), true);
        assert_eq!(server.run(&mut *homes, steve, "home"), Ok(vec!["Teleported to home".to_owned()]));
        assert_eq!(server.experience[&steve], 7);
    }

    #[test]
    fn the_settings_read_and_default() {
        let read: Settings = toml::from_str("home_cost_levels = 2").unwrap();
        assert_eq!(read, Settings { home_cost_levels: 2 });
        let empty: Settings = toml::from_str("").unwrap();
        assert_eq!(empty, Settings::default());
        assert_eq!(toml::to_string(&Settings::default()).unwrap(), "home_cost_levels = 5\n");
    }

    #[test]
    fn homes_are_limited_unless_permitted() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::default());
        for index in 0..LIMIT {
            server.run(&mut *homes, steve, &format!("sethome h{index}")).unwrap();
        }
        assert!(server.run(&mut *homes, steve, "sethome extra").is_err());
        assert!(server.run(&mut *homes, steve, "sethome h0").is_ok());
        server.permissions.insert((steve, "homes.unlimited".to_owned()), true);
        assert!(server.run(&mut *homes, steve, "sethome extra").is_ok());
    }

    #[test]
    fn denied_players_cannot_see_the_command() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        server.permissions.insert((steve, "homes.sethome".to_owned()), false);
        let mut homes = calcite_mod_api::load(Homes::default());
        assert!(server.run(&mut *homes, steve, "sethome").unwrap_err().starts_with("Unknown"));
    }

    #[test]
    fn deleting_and_listing() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::default());
        assert_eq!(server.run(&mut *homes, steve, "homes"), Ok(vec!["You have no homes. Set one with /sethome".to_owned()]));
        server.run(&mut *homes, steve, "sethome a").unwrap();
        server.run(&mut *homes, steve, "sethome b").unwrap();
        assert_eq!(server.run(&mut *homes, steve, "homes"), Ok(vec!["Homes (2): a, b".to_owned()]));
        server.run(&mut *homes, steve, "delhome a").unwrap();
        assert_eq!(server.run(&mut *homes, steve, "delhome a"), Err("You have no home called a".to_owned()));
        let saved = homes.save().unwrap().unwrap();
        assert!(saved.contains("\"b\""));
        assert!(!saved.contains("\"a\""));
    }
}
