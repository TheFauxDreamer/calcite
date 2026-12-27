//! The Aether's work around players and dimensions: what it sends as they join, move between dimensions and come back
//! from death, the packets its client sends, and the clock of the Aether (`AetherTime`).

use std::sync::atomic::{AtomicBool, Ordering};

use calcite_data::game_rule_ids::ADVANCE_TIME;
use calcite_items::{ItemStack, Patch};
use calcite_nbt::Tag;
use calcite_protocol::play::Serverbound;
use calcite_protocol::custom_payload::Payload;

use calcite_random::RandomSource;

use super::entities::mob::aether::worn;
use super::entities::{Behavior, Entities, SILENT};
use super::play::body::Footstep;
use super::play::{Followup, MenuKind, PlayListener, Scores};
use super::text::Text;
use super::sounds::{PLAYERS, SoundEvent};
use super::{Game, Listener, Peer, Shared, send};
use crate::messages::ConnectionId;
use crate::outbox::Outbox;
use crate::world::blocks::Pos;
use crate::modded::aether::config::{config, hide_patreon_message};
use crate::modded::aether::player::{SLOTS, payload, read_sync};
use crate::modded::aether::present;
use crate::modded::aether::time::{AetherTime, CLOCK, day_length_multiplier};

const PORTAL_FRAME: &str = "aether:aether_portal_frame";
const AETHER: &str = "aether:the_aether";
const BOSSES: [&str; 3] = ["aether:slider", "aether:valkyrie_queen", "aether:sun_spirit"];
const LOGOMARKS: &str = "aether:logomarks";
const TICKS_PER_DAY: i64 = 24000;
const NOON: i64 = 6000;
const WIND_STEP: i64 = 10;
const OVERWORLD_CLOCK: &str = "minecraft:overworld";
const NOTHING: [u8; 1] = [0];
const BLOCKS_PER_WEAR: i32 = 3;
const ITEM_BREAK: SoundEvent = SoundEvent { name: "minecraft:entity.item.break", source: PLAYERS };

/// `AbilityHooks.ToolHooks.debuffTools`: whether the server has told its players that tools are debuffed.
static DEBUFF_TOLD: AtomicBool = AtomicBool::new(false);

/// `AetherPlayerAttachment.sendPatreonMessage`, whose English comes from the server.
fn patreon_message() -> Tag {
    let link = |mark: &str, name: &str, color: &str, url: &str| {
        let styled = |text: &str| Text::literal(text).color(color).underlined().open_url(url).hover_text(Text::literal(url).into_tag());
        Text::empty().append(styled(mark).font(LOGOMARKS).into_tag()).append(styled(name).into_tag()).into_tag()
    };
    let plain = |text: &str| Text::literal(text).into_tag();
    Text::empty()
        .append(plain("Enjoying "))
        .append(Text::literal("The Aether").color("#80DCFF").italic().into_tag())
        .append(plain("? Check out our "))
        .append(link("! ", "Discord", "#5865F2", "https://discord.gg/aethermod"))
        .append(plain(" and "))
        .append(link(", ", "Patreon", "#FF424D", "https://www.patreon.com/TheAetherTeam"))
        .append(plain("!"))
        .into_tag()
}

pub(in crate::game) fn tools_debuffed() -> bool {
    DEBUFF_TOLD.load(Ordering::Relaxed)
}

impl Game {
    /// What the Aether's `ServerPlayConnectionEvents.JOIN` listeners send the players already in, as another joins.
    /// Whether tools were debuffed before; if not, only the others hear that they are now.
    pub(super) fn aether_announced(&self, joining: u128) -> bool {
        if !present() {
            return false;
        }
        let debuffed = DEBUFF_TOLD.load(Ordering::Relaxed);
        let mut packets = Vec::new();
        if !debuffed && config().tools_debuff {
            DEBUFF_TOLD.store(true, Ordering::Relaxed);
            packets.push(payload("aether:apply_tool_debuff", &[1]));
        }
        for channel in ["aether:remove_moa_skin", "aether:remove_halo", "aether:remove_developer_glow"] {
            packets.push(payload(channel, &joining.to_be_bytes()));
        }
        for (other, _) in self.in_game() {
            for packet in &packets {
                self.send_aether(other, packet.clone());
            }
        }
        debuffed
    }

    /// The Aether's `ServerPlayConnectionEvents.JOIN` listeners, in the order it registers them, for the player who
    /// joins.
    pub(super) fn aether_joined(&mut self, id: ConnectionId, debuffed: bool) {
        if !present() {
            return;
        }
        if debuffed {
            self.send_aether(id, payload("aether:apply_tool_debuff", &[1]));
        }
        self.aether_logged_in(id);
        self.sync_aether_time(id);
        self.send_aether(id, payload("aether:register_moa_skin", &[]));
    }

    pub(super) fn send_aether(&self, id: ConnectionId, packet: Vec<u8>) {
        if let Some(peer) = self.peers.get(&id) {
            send(&peer.commands, packet);
        }
    }

    /// `ConfigSync.syncPendingConfigs`, as a tick ends.
    pub(super) fn tell_aether_settings(&mut self) {
        if let Some(settings) = present().then(crate::modded::aether::config::take_changed).flatten() {
            let everyone: Vec<ConnectionId> = self.in_game().map(|(id, _)| id).collect();
            for id in everyone {
                self.send_aether(id, payload(crate::modded::aether::config::SYNC, &settings));
            }
        }
    }

    /// `AetherPlayerAttachment.onLogin`. The perks of the mod's Patreon supporters are left out: finding them would ask
    /// a server of the mod's about every player.
    fn aether_logged_in(&mut self, id: ConnectionId) {
        let Some(player) = self.player_mut(id) else {
            return;
        };
        let gives_portal = config().start_with_portal && player.aether().is_some_and(|aether| aether.can_get_portal);
        if gives_portal && let Some(item) = calcite_data::entry_id("minecraft:item", PORTAL_FRAME) {
            player.add_item(&mut ItemStack::new(item, 1, Patch::default()));
        }
        self.remount_aerbunny(id);
        self.aether_patreon_message(id);
        if let Some(aether) = self.player_mut(id).and_then(PlayListener::aether_mut) {
            aether.can_get_portal = false;
            aether.sync_after_join = true;
            if !config().spawn_in_aether {
                aether.can_spawn_in_aether = false;
            }
        }
        for channel in ["aether:sync_moa_skin", "aether:sync_halo", "aether:sync_developer_glow"] {
            self.send_aether(id, payload(channel, &NOTHING));
        }
    }

    /// `AetherPlayerAttachment.handlePatreonMessage`: shown one or two logins after a boss is beaten, and never again on
    /// this server.
    fn aether_patreon_message(&mut self, id: ConnectionId) {
        let in_aether = self.player(id).is_some_and(|player| self.shared.world.level_index(AETHER) == Some(player.level_index()));
        let Some(player) = self.player_mut(id) else {
            return;
        };
        let Some((shows, mut logins)) = player.aether().map(|aether| (aether.show_patreon_message, aether.logins_until_patreon_message)) else {
            return;
        };
        let allowed = config().show_patreon_message;
        let now = allowed && shows && {
            if logins < 0 && in_aether && BOSSES.iter().any(|boss| player.times_killed(boss) > 0) {
                logins = player.draw_below(2);
            }
            logins == 0
        };
        if let Some(aether) = player.aether_mut() {
            aether.show_patreon_message = shows && allowed && !now;
            aether.logins_until_patreon_message = if allowed && shows && logins > 0 { logins - 1 } else { logins };
        }
        if now {
            self.tell_player(id, &patreon_message());
            self.tell_player(id, &Text::translatable("gui.aether.patreon.note", Vec::new()).color("#747474").italic().into_tag());
            hide_patreon_message();
        }
    }

    /// `AccessoryInventory.sendTo` for the player's own accessories.
    pub(super) fn send_own_accessories(&self, id: ConnectionId) {
        if let Some(player) = self.player(id)
            && let Some(aether) = player.aether()
        {
            self.send_aether(id, aether.accessories.full_packet(player.entity_id()));
        }
    }

    /// The Aether's `ServerEntityLevelChangeEvents.AFTER_PLAYER_CHANGE_LEVEL` listeners.
    pub(super) fn aether_changed_level(&mut self, id: ConnectionId) {
        if !present() {
            return;
        }
        self.send_own_accessories(id);
        let mut others = Vec::new();
        self.with_arena(id, &mut others, |player, arena| player.force_aether_sync(arena));
        self.flush_signals(id);
        self.sync_aether_time(id);
        self.remount_aerbunny(id);
    }

    /// `AetherTimeHooks.syncAetherTime`, for a player in a dimension on the Aether's clock.
    pub(super) fn sync_aether_time(&self, id: ConnectionId) {
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        if let Some(time) = &self.shared.world.aether_time
            && self.shared.world.aether_time_level() == Some(level)
        {
            self.send_aether(id, AetherTime::sync_packet("setEternalDay", time.eternal_day));
        }
    }

    /// The packets the Aether's client sends. Whether this was one.
    pub(super) fn aether_payload(&mut self, id: ConnectionId, packet: &Serverbound) -> bool {
        let Serverbound::CustomPayload(Payload::Kept { channel, data }) = packet else {
            return false;
        };
        let Some(name) = channel.strip_prefix("aether:").filter(|_| present()) else {
            return false;
        };
        match name {
            "sync_aether_player_attachment" => self.aether_player_set(id, data),
            "open_accessories" => self.open_accessories(id, data),
            "open_vanilla_inventory" => self.open_vanilla_inventory(id, data),
            "check_for_lore_entry" => self.lore_entry_checked(id, data),
            "sync_step_height" => self.raise_mount_step(id, data),
            "aerbunny_puff" => self.puff_aerbunny(id, data),
            "launch_hammer_projectile" => self.client_hammer_hit(id, data),
            "update_sun_altar" => self.sun_altar_sets(id, data),
            "clear_held_item" => self.clear_held_item(data),
            "set_npc_interaction_action" => self.queen_answered(id, data),
            "clear_accessories" => {
                if let Some(player) = self.player_mut(id).filter(|player| player.has_infinite_materials())
                    && let Some(aether) = player.aether_mut()
                {
                    aether.accessories.items = Default::default();
                    self.accessories_changed(id);
                }
            }
            "toggle_accessory_visibility" => {
                let index = calcite_protocol::Reader::new(data).varint().ok().and_then(|index| usize::try_from(index).ok()).filter(|&index| index < SLOTS);
                if let Some(index) = index
                    && let Some(aether) = self.player_mut(id).and_then(PlayListener::aether_mut)
                {
                    aether.accessories.hidden[index] ^= true;
                    self.accessories_changed(id);
                }
            }
            _ => {}
        }
        true
    }

    fn accessories_changed(&mut self, id: ConnectionId) {
        // Nobody tracks whoever has died and is gone, not even they themselves.
        if let Some(player) = self.player(id).filter(|player| !player.is_removed())
            && let Some(aether) = player.aether()
        {
            self.to_trackers_and_self(id, &aether.accessories.full_packet(player.entity_id()));
        }
    }

    /// `SyncEntityPacket.execute` on the server.
    fn aether_player_set(&mut self, id: ConnectionId, data: &[u8]) {
        let Some((entity, key, value)) = read_sync(data) else {
            return;
        };
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        let target = self.in_game().find(|(_, player)| player.entity_id() == entity && player.level_index() == level).map(|(other, _)| other);
        if let Some(aether) = target.and_then(|target| self.player_mut(target)).and_then(PlayListener::aether_mut) {
            aether.set(&key, value);
        }
    }

    /// `SunAltarUpdatePacket`: a player chose the time of day.
    fn sun_altar_sets(&mut self, id: ConnectionId, data: &[u8]) {
        let mut reader = calcite_protocol::Reader::new(data);
        let (Ok(time), Ok(scale)) = (reader.varlong(), reader.i32()) else {
            return;
        };
        let Some(player) = self.player(id).filter(|player| player.may_use_sun_altars(&self.shared)) else {
            return;
        };
        let world = &self.shared.world;
        let level = &world.levels[player.level_index()];
        if scale == 0 || !config().sun_altar_dimensions.iter().any(|known| *known == *level.name) {
            return;
        }
        if let Some(clock) = level.dimension_type.default_clock.and_then(|name| world.clocks.id_of(name)) {
            let scale = i64::from(scale);
            let floor_mod = |value: i64| ((value % scale) + scale) % scale;
            self.modify_clock(clock, |state| state.total_ticks = state.total_ticks / TICKS_PER_DAY * TICKS_PER_DAY + floor_mod(time) * TICKS_PER_DAY / scale);
        }
    }

    /// The stack a client carries between the two inventory screens: the one it names in creative mode, or the one the
    /// server has on its cursor.
    fn carried_across(&mut self, id: ConnectionId, data: &[u8]) -> Option<ItemStack> {
        let player = self.player_mut(id)?;
        let named = ItemStack::read_optional(&mut calcite_protocol::Reader::new(data)).ok().flatten();
        let held = player.take_menu_carried();
        if player.has_infinite_materials() { named } else { held }.filter(|stack| !stack.is_empty())
    }

    fn open_accessories(&mut self, id: ConnectionId, data: &[u8]) {
        let carried = self.carried_across(id, data);
        self.open_aether_menu(id, MenuKind::Accessories);
        if let Some(stack) = carried
            && let Some(player) = self.player_mut(id)
        {
            player.set_menu_carried(Some(stack.clone()));
            self.send_aether(id, super::play::grab_packet(&stack));
        }
    }

    fn open_vanilla_inventory(&mut self, id: ConnectionId, data: &[u8]) {
        let carried = self.carried_across(id, data);
        self.with_menu(id, |player, commands, shared, scores, followups| player.close_own_menu(commands, shared, scores, followups));
        if let Some(stack) = carried
            && let Some(player) = self.player_mut(id).filter(|player| !player.has_infinite_materials())
        {
            player.set_menu_carried(Some(stack.clone()));
            self.send_aether(id, super::play::grab_packet(&stack));
        }
    }

    fn clear_held_item(&mut self, data: &[u8]) {
        let Ok(entity) = calcite_protocol::Reader::new(data).i32() else {
            return;
        };
        let target = self.in_game().find(|(_, player)| player.entity_id() == entity).map(|(other, _)| other);
        if let Some(player) = target.and_then(|target| self.player_mut(target)) {
            player.set_menu_carried(None);
        }
    }

    /// Runs what a player does with a menu, then what follows from it.
    fn with_menu(&mut self, id: ConnectionId, act: impl FnOnce(&mut PlayListener, &Outbox, &mut Shared, &mut Scores, &mut Vec<Followup>)) {
        let (mut others, mut followups) = (Vec::new(), Vec::new());
        if let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            act(player, commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
        for followup in followups {
            self.follow_up(id, followup);
        }
    }

    pub(super) fn open_aether_menu(&mut self, id: ConnectionId, kind: MenuKind) {
        self.with_menu(id, |player, commands, shared, scores, followups| player.open_aether_menu(kind, commands, shared, scores, followups));
    }

    fn lore_entry_checked(&mut self, id: ConnectionId, data: &[u8]) {
        let mut reader = calcite_protocol::Reader::new(data);
        let (Ok(entity), Ok(_), Ok(exists)) = (reader.i32(), ItemStack::read_optional(&mut reader), reader.bool()) else {
            return;
        };
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        if self.in_game().any(|(_, player)| player.entity_id() == entity && player.level_index() == level)
            && let Some(player) = self.player_mut(id)
        {
            player.set_lore_entry_exists(exists);
        }
    }

    /// What an ice accessory freezes around its wearer, and how that wears it.
    pub(super) fn accessory_freezes(&mut self, level: usize, id: ConnectionId, slot: usize, block: Pos) {
        let frozen = self.shared.world.levels[level].freeze_around_wearer(block);
        self.send_level_events(level);
        self.wear_accessory(level, id, slot, frozen / BLOCKS_PER_WEAR);
    }

    pub(super) fn mob_accessory_freezes(&mut self, level: usize, id: i32, slot: usize, block: Pos) {
        let frozen = self.shared.world.levels[level].freeze_around_wearer(block);
        self.send_level_events(level);
        self.wear_mob_accessory(level, id, slot, frozen / BLOCKS_PER_WEAR);
    }

    /// `ItemStack.hurtAndBreak` on what a mob or an armor stand wears.
    pub(super) fn wear_mob_accessory(&mut self, level: usize, id: i32, slot: usize, amount: i32) {
        let place = &self.shared.world.levels[level];
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let position = entity.body.position;
        let silent = entity.data.boolean(SILENT);
        let Behavior::Mob(mob) = &mut entity.behavior else {
            return;
        };
        let source = mob.sound_source();
        if worn::wear(mob, slot, amount, place) && !silent {
            let pitch = 0.8 + place.random.draw_shared(|random| random.next_float()) * 0.4;
            let sound = calcite_data::entry_id("minecraft:sound_event", "minecraft:entity.item.break").expect("vanilla has the sound");
            self.play_footstep(level, &Footstep { sound: sound.into(), volume: 0.8, pitch, position }, source, None);
        }
    }

    /// `ItemStack.hurtAndBreak` on a player's accessory, with `AccessoriesAPI.breakStack` once it breaks.
    pub(super) fn wear_accessory(&mut self, level: usize, id: ConnectionId, slot: usize, amount: i32) {
        let mut others = Vec::new();
        let broke = amount > 0 && self.with_arena(id, &mut others, |player, arena| player.wear_accessory(slot, amount, arena)) == Some(true);
        self.broadcast_from(id, &others);
        if let Some(position) = self.player(id).map(PlayListener::position).filter(|_| broke) {
            let pitch = 0.8 + self.shared.world.levels[level].random.next_float() * 0.4;
            self.play_sound(level, &ITEM_BREAK, position, 0.8, pitch);
        }
    }

    /// `AetherTime.tick`, at the end of the server's tick.
    pub(super) fn tick_aether_time(&mut self) {
        let world = &mut self.shared.world;
        let (Some(level), Some(clock)) = (world.aether_time_level(), world.clocks.id_of(CLOCK)) else {
            return;
        };
        let advances = world.rules.boolean(ADVANCE_TIME);
        let overworld = world.clocks.id_of(OVERWORLD_CLOCK).map(|id| world.clocks.state(id));
        let Some(time) = &mut world.aether_time else {
            return;
        };
        let mut packets = Vec::new();
        if config().disable_eternal_day && time.eternal_day {
            time.eternal_day = false;
            packets.push(AetherTime::sync_packet("setEternalDay", false));
        }
        let begins = !std::mem::replace(&mut time.started, true) && !config().disable_eternal_day;
        let (winding, waiting, synced) = (time.eternal_day || time.should_wait, time.should_wait, time.synced());
        if begins {
            self.modify_clock(clock, |state| state.total_ticks = NOON);
        }
        let state = self.shared.world.clocks.state(clock);
        if winding {
            if !state.paused {
                self.modify_clock(clock, |state| state.paused = true);
            }
            let mut hour = state.total_ticks.rem_euclid(TICKS_PER_DAY);
            if hour > TICKS_PER_DAY * 3 / 4 {
                hour -= TICKS_PER_DAY;
            }
            let to_noon = NOON - hour;
            if to_noon != 0 && advances {
                let step = (WIND_STEP / day_length_multiplier()).max(1);
                self.modify_clock(clock, |state| state.total_ticks += to_noon.clamp(-step, step));
            }
            let overworld_noon = overworld.is_some_and(|state| state.total_ticks.rem_euclid(TICKS_PER_DAY) == NOON);
            if waiting && (!config().sync_aether_time || to_noon == 0 && overworld_noon) {
                if let Some(time) = &mut self.shared.world.aether_time {
                    time.should_wait = false;
                }
                packets.push(AetherTime::sync_packet("setShouldWait", false));
            }
        } else if synced {
            if let Some(overworld) = overworld.filter(|overworld| (overworld.paused, overworld.rate, overworld.total_ticks) != (state.paused, state.rate, state.total_ticks)) {
                self.modify_clock(clock, |state| (state.paused, state.rate, state.total_ticks) = (overworld.paused, overworld.rate, overworld.total_ticks));
            }
        } else {
            if state.paused {
                self.modify_clock(clock, |state| state.paused = false);
            }
            let rate = 1.0 / day_length_multiplier() as f32;
            if state.rate != rate {
                self.modify_clock(clock, |state| state.rate = rate);
            }
        }
        for packet in packets {
            self.broadcast_in_level(level, &packet);
        }
    }
}

/// The accessories a mob or an armor stand shows to a player who starts seeing it.
pub(super) fn worn_by_mob(entities: &Entities, id: i32) -> Option<Vec<u8>> {
    worn::full_packet(entities.get(id)?)
}
