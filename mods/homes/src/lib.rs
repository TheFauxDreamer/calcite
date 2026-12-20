//! Named homes per player: `/sethome [name]`, `/home [name]`, `/delhome <name>` and `/homes`.
//!
//! The Fabric version of this registers the commands with `CommandRegistrationCallback`, guards them with
//! `Permissions.require("homes.<command>", 0)`, and keeps the homes in a `PersistentState`.

use std::collections::BTreeMap;

use calcite_mod_api::{ArgType, Color, CommandContext, CommandError, CommandResult, Ctx, LevelId, Mod, PlayerId, Registrar, Text};
use serde::{Deserialize, Serialize};

const DEFAULT_NAME: &str = "home";
/// How many homes a player may set, unless they have `homes.unlimited`.
pub const LIMIT: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub level: LevelId,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
}

#[derive(Default)]
pub struct Homes {
    homes: BTreeMap<PlayerId, BTreeMap<String, Home>>,
}

impl Mod for Homes {
    fn id(&self) -> &'static str {
        "homes"
    }

    fn init(&mut self, registrar: &mut Registrar<Homes>) {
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
        ctx.teleport(player, &home.level, home.position, Some(home.rotation)).map_err(CommandError::new)?;
        context.reply(Text::literal(format!("Teleported to {name}")).color(Color::Green));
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

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::testing::FakeServer;

    #[test]
    fn a_home_brings_the_player_back() {
        let mut server = FakeServer::default();
        let steve = server.add_player("Steve");
        let mut homes = calcite_mod_api::load(Homes::default());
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
        let mut homes = calcite_mod_api::load(Homes::default());
        server.run(&mut *homes, steve, "sethome").unwrap();
        server.run(&mut *homes, steve, "home").unwrap();
        assert_eq!(server.teleports.len(), 1);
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
