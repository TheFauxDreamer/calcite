use super::Game;
use super::entities::aircraft::additional_shapes;
use super::entities::pickable;
use crate::messages::ConnectionId;
use crate::physics::Aabb;

const SEARCH_MARGIN: f64 = 1.0;
const WING_REACH: f64 = 16.0;

impl Game {
    pub(super) fn brush_pickables(&self, id: ConnectionId) -> Vec<Aabb> {
        let Some(player) = self.player(id).filter(|player| player.holds_brush()) else {
            return Vec::new();
        };
        let level = player.level_index();
        let reach = player.block_interaction_range() + SEARCH_MARGIN;
        let area = player.bounding_box(&self.shared).inflate([reach; 3]);
        let store = &self.entities[level];
        let others = self
            .in_game()
            .filter(|(connection, other)| *connection != id && other.level_index() == level && other.is_alive() && !other.is_spectator())
            .map(|(_, other)| other.bounding_box(&self.shared));
        let entities = store.search(&area).into_iter().filter_map(|entity| store.get(entity)).filter(|entity| pickable(entity)).map(|entity| entity.bounding_box());
        let around = area.inflate([WING_REACH; 3]);
        let wings = store.aircraft_in(&around).filter(|entity| pickable(entity)).flat_map(additional_shapes);
        others.chain(entities).chain(wings).collect()
    }
}
