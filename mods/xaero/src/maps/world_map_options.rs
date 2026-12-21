//! The options in `WorldMapProfiledConfigOptions`, option for option and in its order, which is the order profiles list them in. Generated
//! from the decompiled source: the builder calls map onto [`OptionDef`]'s, and the few validators and index getters
//! are written out by hand.

use crate::config::{Kind, OptionDef, Value};

pub const LIGHTING: &str = "lighting";
pub const BLOCK_COLORS: &str = "block_colors";
pub const LOAD_NEW_CHUNKS: &str = "load_new_chunks";
pub const UPDATE_CHUNKS: &str = "update_chunks";
pub const TERRAIN_DEPTH: &str = "terrain_depth";
pub const TERRAIN_SLOPES: &str = "terrain_slopes";
pub const FOOTSTEPS: &str = "footsteps";
pub const COORDINATES: &str = "display_coordinates";
pub const WAYPOINTS: &str = "waypoints";
pub const RENDER_WAYPOINTS: &str = "render_waypoints";
pub const WAYPOINT_BACKGROUNDS: &str = "waypoint_backgrounds";
pub const WAYPOINT_SCALE: &str = "waypoint_scale";
pub const BIOME_BLENDING: &str = "biome_blending";
pub const BIOME_COLORS_IN_VANILLA: &str = "biome_colors_in_vanilla";
pub const MIN_ZOOM_LOCAL_WAYPOINTS: &str = "minimum_zoom_for_local_waypoints";
pub const ADJUST_HEIGHT_FOR_SHORT_BLOCKS: &str = "adjust_height_for_short_blocks";
pub const FLOWERS: &str = "display_flowers";
pub const STAINED_GLASS: &str = "display_stained_glass";
pub const CAVE_MODE_ALLOWED: &str = "cave_mode_allowed";
pub const CAVE_MODE_ALLOWED_DIMENSIONS: &str = "cave_mode_allowed_dimensions";
pub const CAVE_MODE_DEPTH: &str = "cave_mode_depth";
pub const LEGIBLE_CAVE_MAPS: &str = "legible_cave_maps";
pub const AUTO_CAVE_MODE: &str = "auto_cave_mode";
pub const CAVE_MODE_TOGGLE_TIMER: &str = "cave_mode_toggle_timer";
pub const DEFAULT_CAVE_MODE_TYPE: &str = "default_cave_mode_type";
pub const DISPLAY_CAVE_MODE_START: &str = "display_cave_mode_start";
pub const WRITING_DISTANCE: &str = "map_writing_distance";
pub const ARROW: &str = "display_player_as_arrow";
pub const OPENING_ANIMATION: &str = "opening_animation";
pub const ARROW_COLOR: &str = "arrow_color";
pub const DISPLAY_ZOOM: &str = "display_zoom";
pub const DISPLAY_HOVERED_BIOME: &str = "display_hovered_biome";
pub const ZOOM_BUTTONS: &str = "zoom_buttons";
pub const DETECT_AMBIGUOUS_Y: &str = "detect_ambiguous_y";
pub const DEFAULT_MAP_TELEPORT_FORMAT: &str = "default_map_teleport_command_format";
pub const DEFAULT_MAP_TELEPORT_DIMENSION_FORMAT: &str = "default_map_teleport_command_dimension_format";
pub const DEFAULT_PLAYER_TELEPORT_FORMAT: &str = "default_player_teleport_command_format";
pub const MAP_TELEPORT_ALLOWED: &str = "map_teleport_allowed";
pub const PARTIAL_Y_TELEPORT: &str = "partial_y_teleport";
pub const OPAC_CLAIMS: &str = "display_opac_claims";
pub const OPAC_CLAIMS_BORDER_OPACITY: &str = "opac_claims_border_opacity";
pub const OPAC_CLAIMS_FILL_OPACITY: &str = "opac_claims_fill_opacity";
pub const MAP_ITEM: &str = "map_item";
pub const MINIMAP_RADAR: &str = "display_minimap_radar";
pub const DISPLAY_TRACKED_PLAYERS: &str = "display_tracked_players";
pub const UNLIMITED_ZOOM_IN: &str = "unlimited_zoom_in";
pub const UNLIMITED_ZOOM_OUT: &str = "unlimited_zoom_out";
pub const SKIP_WORLD_RENDER: &str = "skip_world_render";
pub const SERVER_CHUNK_RADIUS: &str = "display_server_chunk_radius";
pub const FORCE_FAST_WRITING: &str = "force_fast_map_writing";
pub const DISTANCES: &str = "display_map_distances";
pub const DISTANCE_TO_KM_AT: &str = "convert_map_distances_to_km_at";
pub const DISTANCE_PRECISION: &str = "map_distance_precision";

/// In the order they are registered.
pub fn profiled() -> Vec<OptionDef> {
    vec![
        OptionDef::boolean(LIGHTING, true).build(),
        OptionDef::range(BLOCK_COLORS, 0, 0, 1).build(),
        OptionDef::boolean(LOAD_NEW_CHUNKS, true).build(),
        OptionDef::boolean(UPDATE_CHUNKS, true).build(),
        OptionDef::boolean(TERRAIN_DEPTH, true).build(),
        OptionDef::range(TERRAIN_SLOPES, 2, 0, 3).build(),
        OptionDef::boolean(FOOTSTEPS, true).build(),
        OptionDef::boolean(COORDINATES, true).build(),
        OptionDef::boolean(WAYPOINTS, true).build(),
        OptionDef::boolean(RENDER_WAYPOINTS, true).build(),
        OptionDef::boolean(WAYPOINT_BACKGROUNDS, true).build(),
        OptionDef::stepped(WAYPOINT_SCALE, 1.0, 0.5, 5.0, 0.5).range_validator(true).build(),
        OptionDef::boolean(BIOME_BLENDING, true).build(),
        OptionDef::boolean(BIOME_COLORS_IN_VANILLA, false).build(),
        OptionDef::stepped(MIN_ZOOM_LOCAL_WAYPOINTS, 0.0, 0.0, 3.0, 0.01).range_validator(true).build(),
        OptionDef::boolean(ADJUST_HEIGHT_FOR_SHORT_BLOCKS, true).build(),
        OptionDef::boolean(FLOWERS, true).build(),
        OptionDef::boolean(STAINED_GLASS, true).build(),
        OptionDef::boolean(CAVE_MODE_ALLOWED, true).build(),
        OptionDef::plain(CAVE_MODE_ALLOWED_DIMENSIONS, Kind::IdSet, Value::IdSet(Vec::new())).overridable(false).build(),
        OptionDef::range(CAVE_MODE_DEPTH, 30, 1, 64).build(),
        OptionDef::boolean(LEGIBLE_CAVE_MAPS, false).build(),
        OptionDef::range(AUTO_CAVE_MODE, -1, -1, 3).build(),
        OptionDef::stepped(CAVE_MODE_TOGGLE_TIMER, 1.0, 0.0, 10.0, 0.1).build(),
        OptionDef::range(DEFAULT_CAVE_MODE_TYPE, 1, 0, 2).build(),
        OptionDef::boolean(DISPLAY_CAVE_MODE_START, true).build(),
        OptionDef::range(WRITING_DISTANCE, -1, -1, 32).build(),
        OptionDef::boolean(ARROW, true).build(),
        OptionDef::boolean(OPENING_ANIMATION, true).build(),
        OptionDef::range(ARROW_COLOR, -2, -2, 7).build(),
        OptionDef::boolean(DISPLAY_ZOOM, true).build(),
        OptionDef::boolean(DISPLAY_HOVERED_BIOME, true).build(),
        OptionDef::boolean(ZOOM_BUTTONS, true).build(),
        OptionDef::boolean(DETECT_AMBIGUOUS_Y, true).build(),
        OptionDef::plain(DEFAULT_MAP_TELEPORT_FORMAT, Kind::Text(500), Value::Text("/tp @s {x} {y} {z}".to_owned())).build(),
        OptionDef::plain(DEFAULT_MAP_TELEPORT_DIMENSION_FORMAT, Kind::Text(500), Value::Text("/execute as @s in {d} run tp {x} {y} {z}".to_owned())).build(),
        OptionDef::plain(DEFAULT_PLAYER_TELEPORT_FORMAT, Kind::Text(500), Value::Text("/tp @s {name}".to_owned())).build(),
        OptionDef::boolean(MAP_TELEPORT_ALLOWED, true).build(),
        OptionDef::boolean(PARTIAL_Y_TELEPORT, true).build(),
        OptionDef::boolean(OPAC_CLAIMS, true).build(),
        OptionDef::range(OPAC_CLAIMS_BORDER_OPACITY, 80, 1, 100).build(),
        OptionDef::range(OPAC_CLAIMS_FILL_OPACITY, 46, 1, 100).build(),
        OptionDef::plain(MAP_ITEM, Kind::Text(200), Value::Text("-".to_owned())).build(),
        OptionDef::boolean(MINIMAP_RADAR, true).build(),
        OptionDef::boolean(DISPLAY_TRACKED_PLAYERS, true).build(),
        OptionDef::boolean(UNLIMITED_ZOOM_IN, false).build(),
        OptionDef::boolean(UNLIMITED_ZOOM_OUT, false).build(),
        OptionDef::boolean(SKIP_WORLD_RENDER, true).build(),
        OptionDef::boolean(SERVER_CHUNK_RADIUS, false).build(),
        OptionDef::boolean(FORCE_FAST_WRITING, false).build(),
        OptionDef::boolean(DISTANCES, true).build(),
        OptionDef::indexed(DISTANCE_TO_KM_AT, 10000, -1, 10, |i| if i <= 0 { i } else { 10f64.powi(i - 1) as i32 }).build(),
        OptionDef::range(DISTANCE_PRECISION, 1, 0, 10).build(),
    ]
}
