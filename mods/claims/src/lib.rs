//! Chunk claims: `/claim` takes the chunk you stand in, and in it nobody but you and the players you `/trust` can break,
//! place or use blocks, empty buckets, or hurt and use animals, item frames and armor stands.
//!
//! The Fabric version of this hooks `PlayerBlockBreakEvents.BEFORE`, `AttackBlockCallback`, `UseBlockCallback`,
//! `UseItemCallback`, `UseEntityCallback` and `AttackEntityCallback`, and answers `FAIL` inside a claim.

use std::collections::{BTreeMap, BTreeSet};

use calcite_mod_api::{
    ActionResult, ArgType, BlockPos, Color, CommandContext, CommandError, CommandResult, Ctx, EntityInfo, LevelId, Mod, PlayerId, PlayerInfo, Registrar, Text,
};
use serde::{Deserialize, Serialize};

/// How many chunks a player may claim, unless they have `claims.unlimited`.
pub const LIMIT: usize = 64;
/// How far a bucket reaches, in blocks.
const REACH: f64 = 5.5;
const BYPASS: &str = "claims.bypass";
const BYPASS_LEVEL: u8 = 2;

/// Entities anyone may hit inside a claim, so claims are no shelter from monsters.
const HOSTILE: &[&str] = &[
    "blaze", "bogged", "breeze", "cave_spider", "creaking", "creeper", "drowned", "elder_guardian", "ender_dragon", "endermite", "evoker", "ghast", "guardian", "hoglin", "husk",
    "magma_cube", "phantom", "piglin_brute", "pillager", "ravager", "shulker", "silverfish", "skeleton", "slime", "spider", "stray", "vex", "vindicator", "warden", "witch",
    "wither", "wither_skeleton", "zoglin", "zombie", "zombie_villager",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub owner: PlayerId,
    /// The owner's name when they claimed it, to show others.
    pub owner_name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    /// By chunk, as `<level> <x> <z>`.
    claims: BTreeMap<String, Claim>,
    /// Who each owner trusts in all their claims.
    trusted: BTreeMap<PlayerId, BTreeSet<PlayerId>>,
}

#[derive(Default)]
pub struct Claims {
    saved: Saved,
}

fn key(level: &LevelId, (x, z): (i32, i32)) -> String {
    format!("{level} {x} {z}")
}

impl Mod for Claims {
    fn id(&self) -> &'static str {
        "claims"
    }

    fn init(&mut self, registrar: &mut Registrar<Claims>) {
        registrar.saved_data(|claims| &mut claims.saved);
        registrar.command("claim", |node| node.requires_permission("claims.claim", 0).executes(Claims::claim));
        registrar.command("unclaim", |node| node.requires_permission("claims.claim", 0).executes(Claims::unclaim));
        registrar.command("claims", |node| node.requires_permission("claims.claim", 0).executes(Claims::list));
        registrar.command("trust", |node| {
            node.requires_permission("claims.trust", 0).argument("player", ArgType::Player, |player| player.executes(|claims, ctx, context| claims.trust(ctx, context, true)))
        });
        registrar.command("untrust", |node| {
            node.requires_permission("claims.trust", 0).argument("player", ArgType::Player, |player| player.executes(|claims, ctx, context| claims.trust(ctx, context, false)))
        });
        registrar.on_before_block_break(|claims, ctx, event| claims.permits(ctx, &event.player, &event.level, event.pos));
        registrar.on_attack_block(|claims, ctx, event| claims.answer(ctx, &event.player, &event.level, &[event.pos]));
        registrar.on_use_block(|claims, ctx, event| claims.answer(ctx, &event.player, &event.level, &[event.pos, event.placed_pos()]));
        registrar.on_use_item(|claims, ctx, event| {
            if !event.item.ends_with("_bucket") {
                return ActionResult::Pass;
            }
            claims.answer(ctx, &event.player, &event.level, &reach(&event.player))
        });
        registrar.on_use_entity(|claims, ctx, event| claims.answer_entity(ctx, &event.player, &event.level, &event.entity));
        registrar.on_attack_entity(|claims, ctx, event| claims.answer_entity(ctx, &event.player, &event.level, &event.entity));
    }
}

/// The blocks a player could reach along their line of sight, for things like buckets that pick their own target.
fn reach(player: &PlayerInfo) -> Vec<BlockPos> {
    let [yaw, pitch] = player.rotation.map(|angle| f64::from(angle).to_radians());
    let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    let eye = [player.position[0], player.position[1] + 1.62, player.position[2]];
    let mut blocks = Vec::new();
    let mut step = 0.0;
    while step <= REACH {
        let block = BlockPos::containing([eye[0] + look[0] * step, eye[1] + look[1] * step, eye[2] + look[2] * step]);
        if blocks.last() != Some(&block) {
            blocks.push(block);
        }
        step += 0.5;
    }
    blocks
}

impl Claims {
    /// The claim on the chunk a block is in.
    pub fn claim_at(&self, level: &LevelId, pos: BlockPos) -> Option<&Claim> {
        self.saved.claims.get(&key(level, pos.chunk()))
    }

    fn trusts(&self, owner: PlayerId, player: PlayerId) -> bool {
        owner == player || self.saved.trusted.get(&owner).is_some_and(|trusted| trusted.contains(&player))
    }

    /// The claim that keeps `player` from touching `pos`, if any.
    fn blocking(&self, ctx: &Ctx<'_, Claims>, player: &PlayerInfo, level: &LevelId, pos: BlockPos) -> Option<&Claim> {
        let claim = self.claim_at(level, pos)?;
        if self.trusts(claim.owner, player.id) || ctx.has_permission(player.id, BYPASS, BYPASS_LEVEL) {
            return None;
        }
        Some(claim)
    }

    fn permits(&self, ctx: &mut Ctx<'_, Claims>, player: &PlayerInfo, level: &LevelId, pos: BlockPos) -> bool {
        match self.blocking(ctx, player, level, pos) {
            None => true,
            Some(claim) => {
                let notice = Text::literal(format!("This chunk belongs to {}", claim.owner_name)).color(Color::Red);
                ctx.send_action_bar(player.id, &notice);
                false
            }
        }
    }

    fn answer(&self, ctx: &mut Ctx<'_, Claims>, player: &PlayerInfo, level: &LevelId, positions: &[BlockPos]) -> ActionResult {
        if positions.iter().all(|&pos| self.permits(ctx, player, level, pos)) { ActionResult::Pass } else { ActionResult::Fail }
    }

    fn answer_entity(&self, ctx: &mut Ctx<'_, Claims>, player: &PlayerInfo, level: &LevelId, entity: &EntityInfo) -> ActionResult {
        let name = entity.kind.strip_prefix("minecraft:").unwrap_or(&entity.kind);
        if entity.player.is_some() || HOSTILE.contains(&name) {
            return ActionResult::Pass;
        }
        self.answer(ctx, player, level, &[BlockPos::containing(entity.position)])
    }

    fn claim(&mut self, ctx: &mut Ctx<'_, Claims>, context: &mut CommandContext) -> CommandResult {
        let player = ctx.player(context.player_source()?).ok_or_else(|| CommandError::new("You are not in the game"))?;
        let chunk = player.block_pos().chunk();
        let chunk_key = key(&player.level, chunk);
        if let Some(claim) = self.saved.claims.get(&chunk_key) {
            let whose = if claim.owner == player.id { "you".to_owned() } else { claim.owner_name.clone() };
            return Err(CommandError::new(format!("This chunk is already claimed by {whose}")));
        }
        let owned = self.saved.claims.values().filter(|claim| claim.owner == player.id).count();
        if owned >= LIMIT && !ctx.has_permission(player.id, "claims.unlimited", 2) {
            return Err(CommandError::new(format!("You already have {LIMIT} chunks. Unclaim one first.")));
        }
        self.saved.claims.insert(chunk_key, Claim { owner: player.id, owner_name: player.name.clone() });
        context.reply(Text::literal(format!("Claimed chunk {} {} ({} of {LIMIT})", chunk.0, chunk.1, owned + 1)).color(Color::Green));
        Ok(1)
    }

    fn unclaim(&mut self, ctx: &mut Ctx<'_, Claims>, context: &mut CommandContext) -> CommandResult {
        let player = ctx.player(context.player_source()?).ok_or_else(|| CommandError::new("You are not in the game"))?;
        let chunk_key = key(&player.level, player.block_pos().chunk());
        let claim = self.saved.claims.get(&chunk_key).ok_or_else(|| CommandError::new("This chunk is not claimed"))?;
        if claim.owner != player.id && !ctx.has_permission(player.id, "claims.admin", 2) {
            return Err(CommandError::new(format!("This chunk belongs to {}", claim.owner_name)));
        }
        self.saved.claims.remove(&chunk_key);
        context.reply(Text::literal("Chunk unclaimed").color(Color::Green));
        Ok(1)
    }

    fn list(&mut self, _: &mut Ctx<'_, Claims>, context: &mut CommandContext) -> CommandResult {
        let player = context.player_source()?;
        let owned = self.saved.claims.values().filter(|claim| claim.owner == player).count();
        let trusted = self.saved.trusted.get(&player).map_or(0, BTreeSet::len);
        context.reply(Text::literal(format!("You have {owned} of {LIMIT} chunks and trust {trusted} players")).color(Color::Gold));
        Ok(i32::try_from(owned).unwrap_or(i32::MAX))
    }

    fn trust(&mut self, ctx: &mut Ctx<'_, Claims>, context: &mut CommandContext, trusting: bool) -> CommandResult {
        let owner = context.player_source()?;
        let other = context.player("player")?;
        if other == owner {
            return Err(CommandError::new("You always trust yourself"));
        }
        let name = ctx.player(other).map_or_else(|| other.to_string(), |player| player.name);
        let trusted = self.saved.trusted.entry(owner).or_default();
        let changed = if trusting { trusted.insert(other) } else { trusted.remove(&other) };
        if trusted.is_empty() {
            self.saved.trusted.remove(&owner);
        }
        let line = match (trusting, changed) {
            (true, true) => format!("{name} can now build in your claims"),
            (true, false) => format!("You already trust {name}"),
            (false, true) => format!("{name} can no longer build in your claims"),
            (false, false) => format!("You did not trust {name}"),
        };
        context.reply(Text::literal(line).color(if changed { Color::Green } else { Color::Gray }));
        Ok(i32::from(changed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calcite_mod_api::host::{Action, Check};
    use calcite_mod_api::testing::FakeServer;
    use calcite_mod_api::{BlockBreak, Direction, Hand, Server, UseBlock, UseItem};

    fn world() -> (FakeServer, PlayerId, PlayerId, Box<dyn calcite_mod_api::host::Loaded>) {
        let mut server = FakeServer::default();
        let alex = server.add_player("Alex");
        let steve = server.add_player("Steve");
        let mut claims = calcite_mod_api::load(Claims::default());
        server.run(&mut *claims, alex, "claim").unwrap();
        (server, alex, steve, claims)
    }

    fn breaking(server: &FakeServer, player: PlayerId, pos: BlockPos) -> BlockBreak {
        BlockBreak { player: server.player(player).unwrap(), level: LevelId::overworld(), pos, state: "minecraft:stone".to_owned() }
    }

    fn use_block(server: &FakeServer, player: PlayerId, pos: BlockPos, face: Direction) -> UseBlock {
        UseBlock {
            player: server.player(player).unwrap(),
            level: LevelId::overworld(),
            hand: Hand::Main,
            pos,
            face,
            hit: pos.center(),
            state: "minecraft:stone".to_owned(),
            item: "minecraft:dirt".to_owned(),
        }
    }

    #[test]
    fn strangers_cannot_break_in_a_claim() {
        let (mut server, alex, steve, mut claims) = world();
        let inside = BlockPos::new(3, 63, 3);
        let outside = BlockPos::new(16, 63, 3);
        assert!(!{ let event = breaking(&server, steve, inside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
        assert_eq!(server.action_bars, vec![(steve, "This chunk belongs to Alex".to_owned())]);
        assert!({ let event = breaking(&server, steve, outside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
        assert!({ let event = breaking(&server, alex, inside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
    }

    #[test]
    fn placing_into_a_claim_from_outside_is_refused() {
        let (mut server, _, steve, mut claims) = world();
        let edge = use_block(&server, steve, BlockPos::new(16, 63, 3), Direction::West);
        assert_eq!(claims.act(&mut server, &Action::UseBlock(&edge)), ActionResult::Fail);
        let away = use_block(&server, steve, BlockPos::new(17, 63, 3), Direction::East);
        assert_eq!(claims.act(&mut server, &Action::UseBlock(&away)), ActionResult::Pass);
    }

    #[test]
    fn trusted_players_and_admins_may_build() {
        let (mut server, alex, steve, mut claims) = world();
        let inside = BlockPos::new(3, 63, 3);
        assert_eq!(server.run(&mut *claims, alex, "trust Steve"), Ok(vec!["Steve can now build in your claims".to_owned()]));
        assert!({ let event = breaking(&server, steve, inside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
        server.run(&mut *claims, alex, "untrust Steve").unwrap();
        assert!(!{ let event = breaking(&server, steve, inside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
        server.player_mut(steve).op_level = 2;
        assert!({ let event = breaking(&server, steve, inside); claims.allow(&mut server, &Check::BeforeBlockBreak(&event)) });
    }

    #[test]
    fn buckets_aimed_into_a_claim_are_refused() {
        let (mut server, _, steve, mut claims) = world();
        server.move_player(steve, [18.5, 64.0, 3.5]);
        server.player_mut(steve).rotation = [90.0, 30.0];
        let event = UseItem { player: server.player(steve).unwrap(), level: LevelId::overworld(), hand: Hand::Main, item: "minecraft:lava_bucket".to_owned() };
        assert_eq!(claims.act(&mut server, &Action::UseItem(&event)), ActionResult::Fail);
        server.player_mut(steve).rotation = [-90.0, 30.0];
        let event = UseItem { player: server.player(steve).unwrap(), ..event };
        assert_eq!(claims.act(&mut server, &Action::UseItem(&event)), ActionResult::Pass);
    }

    #[test]
    fn monsters_and_players_can_be_hit_anywhere() {
        let (mut server, alex, steve, mut claims) = world();
        let at = |kind: &str| EntityInfo { network_id: 9, kind: kind.to_owned(), position: [2.0, 64.0, 2.0], player: None };
        let attack = |server: &FakeServer, kind: &str| calcite_mod_api::AttackEntity { player: server.player(steve).unwrap(), level: LevelId::overworld(), entity: at(kind) };
        let zombie = attack(&server, "minecraft:zombie");
        assert_eq!(claims.act(&mut server, &Action::AttackEntity(&zombie)), ActionResult::Pass);
        let cow = attack(&server, "minecraft:cow");
        assert_eq!(claims.act(&mut server, &Action::AttackEntity(&cow)), ActionResult::Fail);
        let mut pvp = attack(&server, "minecraft:player");
        pvp.entity.player = server.player(alex);
        assert_eq!(claims.act(&mut server, &Action::AttackEntity(&pvp)), ActionResult::Pass);
    }

    #[test]
    fn claims_are_one_per_chunk() {
        let (mut server, alex, steve, mut claims) = world();
        assert_eq!(server.run(&mut *claims, steve, "claim"), Err("This chunk is already claimed by Alex".to_owned()));
        assert_eq!(server.run(&mut *claims, steve, "unclaim"), Err("This chunk belongs to Alex".to_owned()));
        assert_eq!(server.run(&mut *claims, alex, "unclaim"), Ok(vec!["Chunk unclaimed".to_owned()]));
        assert!(server.run(&mut *claims, steve, "claim").is_ok());
        let saved = claims.save().unwrap().unwrap();
        assert!(saved.contains("minecraft:overworld 0 0"));
    }
}
