//! The boss bars mods show, each a `ServerBossEvent` of the mod's own: never saved, gone with the server.

use std::collections::HashMap;
use std::sync::Mutex;

use calcite_mod_api::{BossBar, BossBarColor};

use crate::game::mods::text_tag;
use crate::messages::ConnectionId;
use crate::world::boss_event::{BossEvent, CREATE_WORLD_FOG, DARKEN_SCREEN, Outbox, PLAY_BOSS_MUSIC, ServerBossEvent};

/// `BossBarOverlay.PROGRESS`.
const PROGRESS: i32 = 0;

static BARS: Mutex<Option<HashMap<u128, ServerBossEvent<ConnectionId>>>> = Mutex::new(None);

fn color(color: BossBarColor) -> i32 {
    match color {
        BossBarColor::Pink => 0,
        BossBarColor::Blue => 1,
        BossBarColor::Red => 2,
        BossBarColor::Green => 3,
        BossBarColor::Yellow => 4,
        BossBarColor::Purple => 5,
        BossBarColor::White => 6,
    }
}

fn properties(bar: &BossBar) -> u8 {
    (if bar.darken_screen { DARKEN_SCREEN } else { 0 }) | (if bar.play_music { PLAY_BOSS_MUSIC } else { 0 }) | (if bar.create_fog { CREATE_WORLD_FOG } else { 0 })
}

/// Makes the bar the first time, then sends what its visibility, viewers, name and progress change, in that order.
pub fn show(id: u128, bar: &BossBar, viewers: &[(Option<ConnectionId>, bool)], out: &mut Outbox) {
    let mut bars = BARS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let event = bars.get_or_insert_with(HashMap::new).entry(id).or_insert_with(|| {
        let mut event = ServerBossEvent::new(BossEvent::new(id, text_tag(&bar.name), color(bar.color), PROGRESS, 0));
        let mut ignored = Vec::new();
        event.set_properties(properties(bar), &mut ignored);
        event
    });
    if bar.visible != event.visible() {
        event.set_visible(bar.visible, out);
    }
    for (connection, add) in viewers {
        let Some(connection) = connection else {
            continue;
        };
        if *add {
            event.add_player(*connection, out);
        } else {
            event.remove_player(*connection, out);
        }
    }
    event.set_name(text_tag(&bar.name), out);
    event.set_progress(bar.progress, out);
}

pub fn remove(id: u128, out: &mut Outbox) {
    let mut bars = BARS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(mut event) = bars.get_or_insert_with(HashMap::new).remove(&id) {
        event.remove_all_players(out);
    }
}
