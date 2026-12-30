//! Flying up from the Overworld into the Aether, which neither The Aether nor Immersive Aircraft has: a ridden aircraft
//! or a player gliding on an elytra that climbs high enough goes on in the Aether, and flies on as it falls back down.
//! `config/aether-climb.toml` has its settings.

use std::path::Path;
use std::sync::OnceLock;

use super::Game;
use super::entities::{Arriving, Crossing, aircraft};
use super::play::{Arrival, Relatives, Transition};
use crate::messages::ConnectionId;
use crate::modded::{aether, aircraft as aircraft_mod};
use crate::physics::Aabb;

const FILE: &str = "config/aether-climb.toml";
const DEFAULT_CLIMB: i32 = 400;
/// Well below the islands, which start a little above 0, and as far above where things fall out.
const DEFAULT_ARRIVAL: i32 = -64;
/// What falls out of the Aether comes in at the top of the Overworld. The climb starts at least this far above it, so
/// nothing goes straight back up.
const ABOVE_THE_TOP: i32 = 16;
/// Nothing arrives closer than this to the height it would fall out at.
const ABOVE_THE_BOTTOM: i32 = 16;
/// The top of the Overworld, unless a data pack moves it.
const OVERWORLD_TOP: i32 = 320;
const AETHER_BOTTOM: i32 = -128;
const AETHER_TOP: i32 = 256;

static CONFIG: OnceLock<Config> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Config {
    enabled: bool,
    climb_height: i32,
    arrival_height: i32,
}

/// The open space something needs around it, in blocks.
struct Room {
    around: f64,
    below: f64,
    above: f64,
}

/// An aircraft sinks where the pilot's jar, an older one, starts its engine again from nothing, and balloons reach above their hulls.
const AIRCRAFT_ROOM: Room = Room { around: 2.0, below: 24.0, above: 6.0 };
const GLIDER_ROOM: Room = Room { around: 2.0, below: 8.0, above: 2.0 };

impl Default for Config {
    fn default() -> Config {
        Config { enabled: true, climb_height: DEFAULT_CLIMB, arrival_height: DEFAULT_ARRIVAL }
    }
}

impl Config {
    fn text(self) -> String {
        format!(
            "# Whether ridden aircraft and players gliding on an elytra fly up from the Overworld into the Aether.\n\
             enabled = {}\n\
             \n\
             # The height in the Overworld at which they go. At least {}: what falls out of the Aether arrives at {OVERWORLD_TOP}.\n\
             climb_height = {}\n\
             \n\
             # The height in the Aether at which they arrive, or the first above it with nothing in the way. From {} to {}.\n\
             # The islands start a little above 0, and what gets down to {AETHER_BOTTOM} falls back to the Overworld.\n\
             # With an Immersive Aircraft jar from before 2026-12-29 an airship sinks about 20 blocks first, and a warship about 40.\n\
             arrival_height = {}\n",
            self.enabled,
            OVERWORLD_TOP + ABOVE_THE_TOP,
            self.climb_height,
            AETHER_BOTTOM + ABOVE_THE_BOTTOM,
            AETHER_TOP,
            self.arrival_height,
        )
    }

    /// The settings of a file, and what is wrong with it.
    fn read(text: &str) -> (Config, Vec<String>) {
        let mut config = Config::default();
        let mut wrong = Vec::new();
        let table = match text.parse::<toml::Table>() {
            Ok(table) => table,
            Err(error) => return (config, vec![format!("it does not read, so the defaults are used: {}", error.message())]),
        };
        match table.get("enabled").map(toml::Value::as_bool) {
            Some(Some(enabled)) => config.enabled = enabled,
            Some(None) => wrong.push("enabled is neither true nor false, so it is true".to_owned()),
            None => {}
        }
        let mut height = |name: &str, least: i32, most: i32, setting: &mut i32| {
            let Some(value) = table.get(name) else {
                return;
            };
            match value.as_integer().and_then(|value| i32::try_from(value).ok()).filter(|value| (least..=most).contains(value)) {
                Some(value) => *setting = value,
                None if most == i32::MAX => wrong.push(format!("{name} is {value}, but must be a whole number of at least {least}, so it is {setting}")),
                None => wrong.push(format!("{name} is {value}, but must be a whole number from {least} to {most}, so it is {setting}")),
            }
        };
        height("climb_height", OVERWORLD_TOP + ABOVE_THE_TOP, i32::MAX, &mut config.climb_height);
        height("arrival_height", AETHER_BOTTOM + ABOVE_THE_BOTTOM, AETHER_TOP, &mut config.arrival_height);
        (config, wrong)
    }
}

/// Reads the settings, or writes the defaults where there are none.
pub fn load(directory: &Path) {
    let file = directory.join(FILE);
    let config = match std::fs::read_to_string(&file) {
        Ok(text) => {
            let (config, wrong) = Config::read(&text);
            for problem in wrong {
                crate::log::warn(&format!("{FILE}: {problem}"));
            }
            config
        }
        Err(_) => {
            let config = Config::default();
            let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, config.text()));
            if let Err(error) = written {
                crate::log::warn(&format!("Couldn't write {FILE}: {error}"));
            }
            config
        }
    };
    let _ = CONFIG.set(config);
}

fn config() -> Config {
    CONFIG.get().copied().unwrap_or_default()
}

/// Whether aircraft and gliders fly between the Overworld and the Aether, and so keep their speed on the way down too.
pub(super) fn flies_across() -> bool {
    aether::present() && config().enabled
}

/// The lowest layer from `start` up that has only open layers from `below` under it to `above` over it.
fn open_height(start: i32, (below, above): (i32, i32), mut blocked: impl FnMut(i32) -> bool) -> i32 {
    let mut clear_from = start - below;
    let mut layer = clear_from;
    while layer <= clear_from + below + above {
        if blocked(layer) {
            clear_from = layer + 1;
        }
        layer += 1;
    }
    clear_from + below
}

impl Game {
    /// The level to climb from and the one to arrive in, with the height to climb to.
    fn aether_climb(&self) -> Option<(usize, usize, f64)> {
        if !flies_across() {
            return None;
        }
        let dimensions = aether::config::config();
        let world = &self.shared.world;
        let from = world.level_index(&dimensions.portal_return_dimension)?;
        let to = world.level_index(&dimensions.portal_destination_dimension).filter(|to| *to != from)?;
        let least = world.levels[from].max_y() + 1 + ABOVE_THE_TOP;
        Some((from, to, f64::from(config().climb_height.max(least))))
    }

    /// The height at which something with this box around it arrives: the box, as it is where it left.
    fn aether_arrival(&mut self, to: usize, area: &Aabb, height: f64, room: &Room) -> f64 {
        let columns = |axis: usize| ((area.min[axis] - room.around).floor() as i32, (area.max[axis] + room.around).floor() as i32);
        let ((west, east), (north, south)) = (columns(0), columns(2));
        let below = (height - area.min[1] + room.below).ceil() as i32;
        let above = (area.max[1] - height + room.above).ceil() as i32;
        let world = &mut self.shared.world;
        let start = config().arrival_height.max(world.levels[to].min_y() + ABOVE_THE_BOTTOM);
        let blocked = |y: i32| (west..=east).any(|x| (north..=south).any(|z| !world.block_state_loading(to, [x, y, z]).is_air()));
        f64::from(open_height(start, (below, above), blocked))
    }

    /// A player gliding on an elytra who is high enough. Whether they went.
    pub(super) fn player_climbs_to_aether(&mut self, id: ConnectionId) -> bool {
        let Some((from, to, height)) = self.aether_climb() else {
            return false;
        };
        let Some(player) = self.player(id).filter(|player| player.level_index() == from && player.position()[1] >= height && player.vehicle().is_none() && player.fall_flying()) else {
            return false;
        };
        let ([x, y, z], rotation, delta) = (player.position(), player.rotation(), player.own_known_movement());
        let area = player.dimensions(&self.shared).area([x, y, z]);
        let position = [x, self.aether_arrival(to, &area, y, &GLIDER_ROOM), z];
        let transition = Transition {
            level: to,
            position,
            rotation,
            relatives: Relatives::NONE,
            missing_respawn_block: false,
            delta: Some(delta),
            arrival: Arrival::Quiet,
        };
        if let Some(player) = self.player_mut(id) {
            player.set_portal_cooldown();
        }
        self.change_player_dimension(id, &transition, None);
        true
    }

    /// An aircraft with someone aboard that is high enough. Whether it went.
    pub(super) fn aircraft_climbs_to_aether(&mut self, level: usize, id: i32) -> bool {
        if !aircraft_mod::present() {
            return false;
        }
        let Some((from, to, height)) = self.aether_climb().filter(|(from, ..)| *from == level) else {
            return false;
        };
        let climbs = |entity: &&super::entities::Entity| {
            aircraft::state(entity).is_some() && !entity.removed && entity.body.position[1] >= height && entity.vehicle.is_none() && !entity.passengers.is_empty()
        };
        let Some(entity) = self.entities[from].get(id).filter(climbs) else {
            return false;
        };
        if !aircraft_mod::config::config().valid_dimension(&self.shared.world.levels[to].name) {
            return false;
        }
        let ([x, y, z], rotation, area) = (entity.body.position, entity.body.rotation, aircraft::reach_box(entity));
        let position = [x, self.aether_arrival(to, &area, y, &AIRCRAFT_ROOM), z];
        let crossing = Crossing { level: to, position, rotation, relatives: Relatives::NONE, arriving: Arriving::Command, delta: None };
        self.fly_across(from, id, crossing);
        true
    }

    /// Moves something out of this dimension into another. An aircraft flies on with its speed, its throttle and
    /// everyone in their seats.
    pub(super) fn fly_across(&mut self, from: usize, id: i32, mut crossing: Crossing) {
        let Some(entity) = self.entities[from].get_mut(id) else {
            return;
        };
        entity.portal_cooldown = entity.dimension_changing_delay();
        let pilot = aircraft::pilot(entity).filter(|pilot| pilot.player).map(|pilot| pilot.id);
        let mut underway = aircraft::underway(entity).filter(|_| flies_across());
        // A player's own client flies the aircraft: its last move says how fast.
        let steered = pilot.and_then(|pilot| self.entities[from].player_connection(pilot)).and_then(|pilot| self.player(pilot)).map(|pilot| pilot.own_known_movement());
        if let (Some(underway), Some(steered)) = (&mut underway, steered) {
            underway.speed = steered;
        }
        if let Some(underway) = &underway {
            crossing.delta = Some(underway.speed);
        }
        let moved = self.move_underway_across(from, id, &crossing, underway.as_ref());
        if let (Some(underway), Some(entity)) = (underway, moved.and_then(|id| self.entities[crossing.level].get_mut(id))) {
            aircraft::keep_seats(entity, &underway);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_at_the_first_height_with_room() {
        let islands = |layers: &'static [i32]| move |y: i32| layers.contains(&y);
        assert_eq!(open_height(48, (24, 4), islands(&[])), 48);
        assert_eq!(open_height(48, (24, 4), islands(&[23, 53])), 48);
        assert_eq!(open_height(48, (24, 4), islands(&[24])), 49);
        assert_eq!(open_height(48, (24, 4), islands(&[52])), 77);
        // The gap between the two is too small.
        assert_eq!(open_height(48, (24, 4), islands(&[40, 60, 100])), 85);
    }

    #[test]
    fn defaults_read_back() {
        assert_eq!(Config::read(&Config::default().text()), (Config::default(), Vec::new()));
    }

    #[test]
    fn heights_that_would_bounce_are_refused() {
        let (config, wrong) = Config::read("enabled = false\nclimb_height = 321\narrival_height = -120\n");
        assert_eq!(config, Config { enabled: false, ..Config::default() });
        assert_eq!(wrong.len(), 2);
        assert!(wrong[0].contains("climb_height is 321") && wrong[1].contains("arrival_height is -120"));
        assert_eq!(Config::read("climb_height = 336\narrival_height = 100").0, Config { enabled: true, climb_height: 336, arrival_height: 100 });
        assert_eq!(Config::read("climb_height = \"high\"").0, Config::default());
        assert_eq!(Config::read("no toml").1.len(), 1);
    }
}
