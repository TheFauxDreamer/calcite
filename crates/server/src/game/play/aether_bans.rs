//! What may not be used in The Aether's cold biomes: `RecipeHooks.checkInteractionBanned`.

use calcite_data::damage_type_ids::BAD_RESPAWN_POINT;
use calcite_items::EquipmentSlot;
use calcite_protocol::play::{self, BlockHit};

use super::PlayListener;
use super::block_item::Used;
use super::sight::Signal;
use super::sleeping::{BLAST_CENTER, BLAST_RADIUS, overlay};
use super::swing::{MAIN_HAND, SwingAnimation};
use crate::game::Shared;
use crate::game::explosion::{Explosion, Interaction};
use crate::game::item_display::item_name;
use crate::modded::aether::config::config;
use crate::outbox::Outbox;
use crate::game::text::Text;
use crate::world::beds::{bed_facing, is_head};
use crate::world::explosion::Calculator;
use crate::world::interaction::has_tag;
use crate::world::modded::aether::AetherEvent;

const BEDS: &str = "minecraft:beds";
const SKYROOT_BED: &str = "aether:skyroot_bed";
const ULTRACOLD: &str = "aether:ultracold";
const BANNED_ITEM: &str = "aether.banned_item";

impl PlayListener {
    /// The banned item stays unused, with smoke if this hand holds it; a bed explodes, if the server asks for it.
    pub(super) fn check_interaction_banned(&mut self, hit: BlockHit, slot: EquipmentSlot, commands: &Outbox, shared: &mut Shared) -> Option<Used> {
        if !crate::modded::aether::present() {
            return None;
        }
        let other = if slot == EquipmentSlot::MainHand { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
        let held = |slot| self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty());
        let (own, stack) = (held(slot).is_some(), held(slot).or_else(|| held(other)).cloned());
        let level = &mut shared.world.levels[self.level];
        let state = level.block(hit.pos);
        let biome = level.biome_id(hit.pos);
        if let Some(stack) = stack
            && calcite_data::recipes().mods.bans.iter().any(|ban| ban.bans_item(stack.item, state, biome))
        {
            if own {
                self.signal(Signal::Aether(Box::new(AetherEvent::Smothered { pos: hit.pos })));
            }
            let message = Text::translatable(BANNED_ITEM, vec![item_name(&stack)]).into_tag();
            if own {
                // After the smoke and the fizz.
                self.signal(Signal::Own(play::system_chat(&message, true)));
                self.defer_own_packets();
            } else {
                overlay(commands, &message);
            }
            return Some(Used::Fail);
        }
        let explodes = |state: calcite_data::BlockState| has_tag(state, BEDS) && state.block().name() != SKYROOT_BED;
        let cold = biome.is_some_and(|biome| calcite_data::tagged("minecraft:worldgen/biome", ULTRACOLD, biome));
        if !cold || !config().enable_bed_explosions || !explodes(state) {
            return None;
        }
        let (pos, state) = if is_head(state) { (hit.pos, state) } else { (bed_facing(state).relative(hit.pos), level.block(bed_facing(state).relative(hit.pos))) };
        let foot = bed_facing(state).opposite().relative(pos);
        if explodes(level.block(foot)) {
            level.remove_block(foot);
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.signal(Signal::Explode(Box::new(Explosion {
            center: pos.map(|axis| f64::from(axis) + BLAST_CENTER),
            radius: BLAST_RADIUS,
            fire: true,
            interaction: Interaction::Block,
            calculator: Calculator::Default,
            source: None,
            owner: None,
            silent: false,
            damage: Some(BAD_RESPAWN_POINT.get()),
            wind: None,
            shaped: None,
        })));
        self.defer_own_packets();
        self.swing_to(commands, MAIN_HAND, SwingAnimation::DEFAULT, false);
        Some(Used::Success { to_self: false })
    }
}
