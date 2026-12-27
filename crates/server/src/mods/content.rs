//! What the mods registered about modded content: blocks that stand in for vanilla ones, and hooks into the game's own
//! logic. Installed once at startup, then read from wherever the game asks, without the mods' slots.

use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use calcite_data::Block;
use std::sync::Arc;

use calcite_mod_api::content::{Content, ExperienceOrbRules, MinecartSpeedHook, PlayerDamageHook, RailPushHook};

use crate::log;

struct Installed {
    /// By block id, the vanilla block it stands in for; empty when no mod registered one.
    like: Vec<u16>,
    minecart_speed: Vec<Hook<MinecartSpeedHook>>,
    rail_push: Vec<Hook<RailPushHook>>,
    orb_rules: Option<Hook<Arc<dyn ExperienceOrbRules>>>,
    player_damage: Vec<Hook<PlayerDamageHook>>,
}

pub struct Hook<T> {
    pub owner: &'static str,
    pub hook: T,
    failed: AtomicBool,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();

/// Resolves what each mod registered. Runs once, before the server thread starts.
pub fn install(mods: &[(&'static str, Content)]) {
    let mut like: Vec<u16> = Vec::new();
    let mut minecart_speed = Vec::new();
    let mut rail_push = Vec::new();
    let mut player_damage = Vec::new();
    let mut orb_rules: Option<Hook<Arc<dyn ExperienceOrbRules>>> = None;
    for (owner, content) in mods {
        for (block, vanilla) in &content.behaves_like {
            match (Block::from_name(block), Block::from_name(vanilla)) {
                (Some(block), Some(vanilla)) => {
                    if like.is_empty() {
                        like = (0..Block::count()).map(|id| id as u16).collect();
                    }
                    like[usize::from(block.id())] = vanilla.id();
                }
                (None, _) => log::warn(&format!("The mod {owner} says {block} behaves like {vanilla}, but this build has no block {block}: build it with the modpack that adds it")),
                (_, None) => log::warn(&format!("The mod {owner} says {block} behaves like {vanilla}, but there is no block {vanilla}")),
            }
        }
        minecart_speed.extend(content.minecart_speed.iter().map(|hook| Hook { owner, hook: hook.clone(), failed: AtomicBool::new(false) }));
        rail_push.extend(content.rail_push.iter().map(|hook| Hook { owner, hook: hook.clone(), failed: AtomicBool::new(false) }));
        player_damage.extend(content.player_damage.iter().map(|hook| Hook { owner, hook: hook.clone(), failed: AtomicBool::new(false) }));
        if let Some(rules) = &content.orb_rules {
            match &orb_rules {
                Some(first) => log::warn(&format!("The mod {owner} has experience orb rules too, but those of {} apply", first.owner)),
                None => orb_rules = Some(Hook { owner, hook: Arc::clone(rules), failed: AtomicBool::new(false) }),
            }
        }
    }
    let _ = INSTALLED.set(Installed { like, minecart_speed, rail_push, orb_rules, player_damage });
}

/// The vanilla block a modded one stands in for, or the block itself.
pub fn block_like(block: Block) -> Block {
    INSTALLED
        .get()
        .and_then(|installed| installed.like.get(usize::from(block.id())))
        .and_then(|&id| Block::from_id(id))
        .unwrap_or(block)
}

pub fn minecart_speed_hooks() -> &'static [Hook<MinecartSpeedHook>] {
    INSTALLED.get().map_or(&[], |installed| &installed.minecart_speed)
}

pub fn orb_rules() -> Option<&'static Hook<Arc<dyn ExperienceOrbRules>>> {
    INSTALLED.get().and_then(|installed| installed.orb_rules.as_ref())
}

pub fn rail_push_hooks() -> &'static [Hook<RailPushHook>] {
    INSTALLED.get().map_or(&[], |installed| &installed.rail_push)
}

pub fn player_damage_hooks() -> &'static [Hook<PlayerDamageHook>] {
    INSTALLED.get().map_or(&[], |installed| &installed.player_damage)
}

impl<T> Hook<T> {
    /// Runs the hook. A hook that panics is logged once and from then on answers `None`, so the game keeps its own value.
    pub fn call<R>(&self, run: impl FnOnce(&T) -> R) -> Option<R> {
        if self.failed.load(Ordering::Relaxed) {
            return None;
        }
        match panic::catch_unwind(AssertUnwindSafe(|| run(&self.hook))) {
            Ok(answer) => Some(answer),
            Err(_) => {
                self.failed.store(true, Ordering::Relaxed);
                log::error(&format!("A hook of the mod {} panicked; the game ignores it from now on", self.owner));
                None
            }
        }
    }
}
