//! The options in `MinimapProfiledConfigOptions`, option for option and in its order, which is the order profiles list them in. Generated
//! from the decompiled source: the builder calls map onto [`OptionDef`]'s, and the few validators and index getters
//! are written out by hand.

use crate::config::{Kind, OptionDef, Value};
use super::{info_default, radar_default};

pub const DISPLAY_MINIMAP: &str = "display_minimap";
pub const MINIMAP_ITEM: &str = "minimap_item";
pub const SAFE_MODE: &str = "minimap_safe_mode";
pub const UI_SCALE: &str = "minimap_ui_scale";
pub const RADAR_CATEGORIES: &str = "entity_radar_categories";
pub const DISPLAY_RADAR: &str = "display_radar";
pub const RADAR_DOTS_STYLE: &str = "radar_dots_style";
pub const RADAR_SMOOTH_DOTS: &str = "radar_smooth_dots";
pub const RADAR_NAME_SCALE: &str = "radar_name_scale";
pub const RADAR_MAIN_ENTITY: &str = "radar_main_entity";
pub const RADAR_MAIN_DOT_SIZE: &str = "radar_main_dot_size";
pub const RADAR_HIDE_INVISIBLE: &str = "radar_hide_invisible_entities";
pub const ARROW_SCALE: &str = "minimap_arrow_scale";
pub const ARROW_COLOR: &str = "minimap_arrow_color";
pub const ARROW_OPACITY: &str = "minimap_arrow_opacity";
pub const TRACKED_PLAYERS_ON_MINIMAP: &str = "tracked_players_on_minimap";
pub const TRACKED_PLAYERS_IN_WORLD: &str = "tracked_players_in_world";
pub const TRACKED_PLAYER_MINIMAP_ICON_SCALE: &str = "tracked_player_minimap_icon_scale";
pub const TRACKED_PLAYER_WORLD_ICON_SCALE: &str = "tracked_player_world_icon_scale";
pub const TRACKED_PLAYER_WORLD_NAME_SCALE: &str = "tracked_player_world_name_scale";
pub const WAYPOINTS_IN_WORLD: &str = "waypoints_in_world";
pub const WAYPOINTS_ON_MINIMAP: &str = "waypoints_on_minimap";
pub const WAYPOINTS_ALL_SETS: &str = "waypoints_all_sets";
pub const DEATHPOINTS: &str = "deathpoints";
pub const OLD_DEATHPOINTS: &str = "old_deathpoints";
pub const DELETE_REACHED_DEATHPOINTS: &str = "delete_reached_deathpoints";
pub const AUTO_WAYPOINTS_ON_DEATH: &str = "switch_auto_waypoints_on_death";
pub const WAYPOINT_ICON_SCALE_IN_WORLD: &str = "waypoint_icon_scale_in_world";
pub const WAYPOINT_NAME_SCALE_IN_WORLD: &str = "waypoint_name_scale_in_world";
pub const WAYPOINT_CLOSE_SCALE_IN_WORLD: &str = "waypoint_close_scale_in_world";
pub const WAYPOINT_DISTANCE_SCALE_IN_WORLD: &str = "waypoint_distance_scale_in_world";
pub const MULTIPLE_WAYPOINTS_INFO: &str = "multiple_waypoints_info";
pub const WAYPOINT_DISTANCE_IN_WORLD: &str = "waypoint_distance_in_world";
pub const WAYPOINT_DISTANCE_IN_MENU: &str = "waypoint_distance_in_menu";
pub const WAYPOINT_NAME_IN_WORLD: &str = "waypoint_name_in_world";
pub const WAYPOINT_SHORT_DISTANCE_IN_WORLD: &str = "waypoint_short_distance_in_world";
pub const WAYPOINT_VERTICAL_POINTING_ANGLE: &str = "waypoint_vertical_pointing_angle";
pub const WAYPOINT_HORIZONTAL_POINTING_ANGLE: &str = "waypoint_horizontal_pointing_angle";
pub const WAYPOINT_MAX_DISTANCE: &str = "waypoint_max_distance";
pub const WAYPOINT_MAX_DISTANCE_DIMENSION_SCALE: &str = "waypoint_max_distance_dimension_scale";
pub const WAYPOINT_MIN_DISTANCE_IN_WORLD: &str = "waypoint_min_distance_in_world";
pub const WAYPOINT_CONVERT_DISTANCE_TO_KM_AT: &str = "waypoint_convert_distance_to_km_at";
pub const WAYPOINT_DISTANCE_PRECISION: &str = "waypoint_distance_precision";
pub const WAYPOINT_OPACITY_IN_WORLD: &str = "waypoint_opacity_in_world";
pub const WAYPOINT_OPACITY_ON_MINIMAP: &str = "waypoint_opacity_on_minimap";
pub const WAYPOINT_ICON_SCALE_ON_MINIMAP: &str = "waypoint_icon_scale_on_minimap";
pub const TEMPORARY_WAYPOINTS_GLOBAL: &str = "temporary_waypoints_global";
pub const WAYPOINT_DEFAULT_TELEPORT_FORMAT: &str = "default_waypoint_teleport_format";
pub const WAYPOINT_DEFAULT_TELEPORT_ROTATION_FORMAT: &str = "default_waypoint_teleport_rotation_format";
pub const WAYPOINT_TELEPORT_CROSS_DIMENSION: &str = "waypoint_teleport_cross_dimension";
pub const WAYPOINT_PARTIAL_Y_TELEPORT: &str = "waypoint_partial_y_teleport";
pub const NEW_WAYPOINTS_TO_BOTTOM: &str = "new_waypoints_to_bottom";
pub const HIDE_WORLD_NAMES: &str = "hide_world_names";
pub const COMPASS_OVER_EVERYTHING: &str = "minimap_compass_over_everything";
pub const HIDE_WAYPOINT_COORDINATES: &str = "hide_waypoint_coordinates";
pub const COMPASS_LOCATION: &str = "minimap_compass_location";
pub const COMPASS_SHADOW_COLOR: &str = "minimap_compass_shadow_color";
pub const COMPASS_NORTH_SHADOW_COLOR: &str = "minimap_compass_north_shadow_color";
pub const COMPASS_SCALE: &str = "minimap_compass_scale";
pub const BLOCK_COLORS: &str = "minimap_block_colors";
pub const BIOMES_IN_VANILLA_COLORS: &str = "minimap_biomes_in_vanilla_colors";
pub const CAVE_MODE_ALLOWED: &str = "minimap_cave_mode_allowed";
pub const AUTO_CAVE_MODE: &str = "minimap_auto_cave_mode";
pub const CAVE_MODE_ALLOWED_DIMENSIONS: &str = "minimap_cave_mode_allowed_dimensions";
pub const MANUAL_CAVE_MODE_START: &str = "minimap_manual_cave_mode_start";
pub const CAVE_MODE_DEPTH: &str = "minimap_cave_mode_depth";
pub const LEGIBLE_CAVE_MAPS: &str = "minimap_legible_cave_maps";
pub const CAVE_MODE_TOGGLE_TIMER: &str = "minimap_cave_mode_toggle_timer";
pub const BIOME_BLENDING: &str = "minimap_biome_blending";
pub const DISPLAY_WORLD_MAP_CHUNKS: &str = "minimap_display_world_map_chunks";
pub const TERRAIN_DEPTH: &str = "minimap_terrain_depth";
pub const TERRAIN_SLOPES: &str = "minimap_terrain_slopes";
pub const DISPLAY_REDSTONE: &str = "minimap_display_redstone";
pub const DISPLAY_FLOWERS: &str = "minimap_display_flowers";
pub const BLOCK_TRANSPARENCY: &str = "minimap_block_transparency";
pub const DISPLAY_STAINED_GLASS: &str = "minimap_display_stained_glass";
pub const ADJUST_HEIGHT_FOR_SHORT_BLOCKS: &str = "minimap_adjust_height_for_short_blocks";
pub const ANTI_ALIASING: &str = "minimap_anti_aliasing";
pub const SIZE: &str = "minimap_size";
pub const SHAPE: &str = "minimap_shape";
pub const NORTH_LOCKED: &str = "minimap_north_locked";
pub const ZOOM: &str = "minimap_zoom";
pub const FURTHER_ZOOMOUT: &str = "minimap_further_zoomout";
pub const CAVE_ZOOM: &str = "minimap_cave_mode_extra_zoom";
pub const ZOOM_ENLARGED: &str = "minimap_enlarged_zoom";
pub const CENTERED_ENLARGED: &str = "minimap_centered_when_enlarged";
pub const KEEP_ENLARGED_UNLOCKED: &str = "keep_enlarged_minimap_unlocked";
pub const TOGGLED_ENLARGED: &str = "minimap_toggled_enlarged";
pub const LIGHTING: &str = "minimap_lighting";
pub const OPACITY: &str = "minimap_opacity";
pub const FRAME: &str = "minimap_frame";
pub const FRAME_COLOR: &str = "minimap_frame_color";
pub const HIDE_UNDER_SCREEN: &str = "hide_minimap_under_screen";
pub const HIDE_UNDER_F3: &str = "hide_minimap_under_f3";
pub const BOSS_HEALTH_PUSH_BOX: &str = "boss_health_push_box";
pub const POTION_EFFECT_PUSH_BOX: &str = "potion_effect_push_box";
pub const CHUNK_GRID: &str = "minimap_chunk_grid";
pub const CHUNK_GRID_LINE_WIDTH: &str = "minimap_chunk_grid_line_width";
pub const SLIME_CHUNKS: &str = "minimap_slime_chunks";
pub const OPEN_SLIME_CHUNKS_SCREEN: &str = "minimap_open_slime_chunks_screen";
pub const LIGHT_OVERLAY_TYPE: &str = "minimap_light_overlay_type";
pub const LIGHT_OVERLAY_MAX_LIGHT: &str = "minimap_light_overlay_max_light";
pub const LIGHT_OVERLAY_MIN_LIGHT: &str = "minimap_light_overlay_min_light";
pub const LIGHT_OVERLAY_COLOR: &str = "minimap_light_overlay_color";
pub const OPAC_CLAIMS: &str = "minimap_display_opac_claims";
pub const OPAC_CLAIMS_FILL_OPACITY: &str = "minimap_opac_claim_fill_opacity";
pub const OPAC_CLAIMS_BORDER_OPACITY: &str = "minimap_opac_claim_border_opacity";
pub const OPAC_CURRENT_CLAIM: &str = "minimap_display_opac_current_claim";
pub const INFO_DISPLAY_BG_OPACITY: &str = "minimap_info_display_background_opacity";
pub const INFO_DISPLAY_ALIGNMENT: &str = "minimap_info_display_alignment";
pub const INFO_DISPLAY_CONFIG: &str = "info_display_config";
pub const RENDER_LAYER: &str = "hud_render_layer";
pub const UNDISCOVERED_OPACITY: &str = "minimap_undiscovered_opacity";
pub const DISCOVERED_WAYSTONE_WAYPOINTS: &str = "discovered_waystone_waypoints";
pub const OTHER_WAYSTONE_WAYPOINTS: &str = "other_waystone_waypoints";

/// In the order they are registered.
pub fn profiled() -> Vec<OptionDef> {
    vec![
        OptionDef::boolean(DISPLAY_MINIMAP, true).build(),
        OptionDef::plain(MINIMAP_ITEM, Kind::Text(200), Value::Text("-".to_owned())).build(),
        OptionDef::boolean(SAFE_MODE, false).build(),
        OptionDef::range(UI_SCALE, 1, 1, 11).build(),
        OptionDef::plain(RADAR_CATEGORIES, Kind::Radar, radar_default()).save_default(false).overridable(false).skip_reset(true).build(),
        OptionDef::boolean(DISPLAY_RADAR, true).build(),
        OptionDef::range(RADAR_DOTS_STYLE, 0, 0, 1).build(),
        OptionDef::boolean(RADAR_SMOOTH_DOTS, true).build(),
        OptionDef::stepped(RADAR_NAME_SCALE, 1.0, 1.0, 3.0, 0.5).validator(|v| matches!(v, Value::Double(v) if *v > 0.0)).build(),
        OptionDef::range(RADAR_MAIN_ENTITY, 0, 0, 2).build(),
        OptionDef::range(RADAR_MAIN_DOT_SIZE, 2, 1, 4).build(),
        OptionDef::boolean(RADAR_HIDE_INVISIBLE, true).build(),
        OptionDef::stepped(ARROW_SCALE, 1.5, 1.0, 2.0, 0.1).validator(|v| matches!(v, Value::Double(v) if *v >= 0.0)).build(),
        OptionDef::range(ARROW_COLOR, 0, -1, 7).build(),
        OptionDef::range(ARROW_OPACITY, 100, 1, 100).build(),
        OptionDef::boolean(TRACKED_PLAYERS_ON_MINIMAP, true).build(),
        OptionDef::boolean(TRACKED_PLAYERS_IN_WORLD, true).build(),
        OptionDef::range(TRACKED_PLAYER_MINIMAP_ICON_SCALE, 0, 0, 17).build(),
        OptionDef::range(TRACKED_PLAYER_WORLD_ICON_SCALE, 0, 0, 17).build(),
        OptionDef::range(TRACKED_PLAYER_WORLD_NAME_SCALE, 0, 0, 17).build(),
        OptionDef::boolean(WAYPOINTS_IN_WORLD, true).build(),
        OptionDef::boolean(WAYPOINTS_ON_MINIMAP, true).build(),
        OptionDef::boolean(WAYPOINTS_ALL_SETS, false).build(),
        OptionDef::boolean(DEATHPOINTS, true).build(),
        OptionDef::boolean(OLD_DEATHPOINTS, true).build(),
        OptionDef::boolean(DELETE_REACHED_DEATHPOINTS, true).build(),
        OptionDef::boolean(AUTO_WAYPOINTS_ON_DEATH, true).build(),
        OptionDef::range(WAYPOINT_ICON_SCALE_IN_WORLD, 0, 0, 17).build(),
        OptionDef::range(WAYPOINT_NAME_SCALE_IN_WORLD, 0, 0, 17).build(),
        OptionDef::stepped(WAYPOINT_CLOSE_SCALE_IN_WORLD, 1.0, 0.125, 8.0, 0.025).validator(|v| matches!(v, Value::Double(v) if *v > 0.0)).build(),
        OptionDef::range(WAYPOINT_DISTANCE_SCALE_IN_WORLD, 0, 0, 17).build(),
        OptionDef::range(MULTIPLE_WAYPOINTS_INFO, 1, 0, 2).build(),
        OptionDef::range(WAYPOINT_DISTANCE_IN_WORLD, 1, 0, 2).build(),
        OptionDef::boolean(WAYPOINT_DISTANCE_IN_MENU, true).build(),
        OptionDef::boolean(WAYPOINT_NAME_IN_WORLD, true).build(),
        OptionDef::boolean(WAYPOINT_SHORT_DISTANCE_IN_WORLD, false).build(),
        OptionDef::range(WAYPOINT_VERTICAL_POINTING_ANGLE, 180, 1, 180).build(),
        OptionDef::range(WAYPOINT_HORIZONTAL_POINTING_ANGLE, 10, 1, 180).build(),
        OptionDef::indexed(WAYPOINT_MAX_DISTANCE, 0, 0, 20, |i| if i <= 0 { 0 } else { 2f64.powi(2 + i) as i32 }).validator(|v| matches!(v, Value::Int(v) if *v >= 0)).build(),
        OptionDef::boolean(WAYPOINT_MAX_DISTANCE_DIMENSION_SCALE, true).build(),
        OptionDef::stepped(WAYPOINT_MIN_DISTANCE_IN_WORLD, 0.0, 0.0, 100.0, 5.0).range_validator(true).build(),
        OptionDef::indexed(WAYPOINT_CONVERT_DISTANCE_TO_KM_AT, 10000, -1, 10, |i| if i <= 0 { i } else { 10f64.powi(i - 1) as i32 }).build(),
        OptionDef::range(WAYPOINT_DISTANCE_PRECISION, 1, 0, 10).build(),
        OptionDef::range(WAYPOINT_OPACITY_IN_WORLD, 80, 10, 100).build(),
        OptionDef::range(WAYPOINT_OPACITY_ON_MINIMAP, 90, 10, 100).build(),
        OptionDef::range(WAYPOINT_ICON_SCALE_ON_MINIMAP, 0, 0, 17).build(),
        OptionDef::boolean(TEMPORARY_WAYPOINTS_GLOBAL, true).build(),
        OptionDef::plain(WAYPOINT_DEFAULT_TELEPORT_FORMAT, Kind::Text(500), Value::Text("/tp @s {x} {y} {z}".to_owned())).build(),
        OptionDef::plain(WAYPOINT_DEFAULT_TELEPORT_ROTATION_FORMAT, Kind::Text(550), Value::Text("/tp @s {x} {y} {z} {yaw} ~".to_owned())).build(),
        OptionDef::boolean(WAYPOINT_TELEPORT_CROSS_DIMENSION, true).build(),
        OptionDef::boolean(WAYPOINT_PARTIAL_Y_TELEPORT, true).build(),
        OptionDef::boolean(NEW_WAYPOINTS_TO_BOTTOM, false).build(),
        OptionDef::range(HIDE_WORLD_NAMES, 1, 0, 2).build(),
        OptionDef::boolean(COMPASS_OVER_EVERYTHING, true).build(),
        OptionDef::boolean(HIDE_WAYPOINT_COORDINATES, false).build(),
        OptionDef::range(COMPASS_LOCATION, 1, 0, 2).build(),
        OptionDef::range(COMPASS_SHADOW_COLOR, 9, 0, 15).build(),
        OptionDef::range(COMPASS_NORTH_SHADOW_COLOR, -1, -1, 15).build(),
        OptionDef::range(COMPASS_SCALE, 0, 0, 17).build(),
        OptionDef::range(BLOCK_COLORS, 0, 0, 1).build(),
        OptionDef::boolean(BIOMES_IN_VANILLA_COLORS, false).build(),
        OptionDef::boolean(CAVE_MODE_ALLOWED, true).build(),
        OptionDef::range(AUTO_CAVE_MODE, 2, 0, 3).build(),
        OptionDef::plain(CAVE_MODE_ALLOWED_DIMENSIONS, Kind::IdSet, Value::IdSet(Vec::new())).overridable(false).build(),
        OptionDef::indexed(MANUAL_CAVE_MODE_START, i32::MAX, 0, 48, |i| if i <= 0 { i32::MAX } else { -65 + i * 8 }).validator(|_| true).build(),
        OptionDef::range(CAVE_MODE_DEPTH, 30, 0, 64).build(),
        OptionDef::boolean(LEGIBLE_CAVE_MAPS, false).build(),
        OptionDef::stepped(CAVE_MODE_TOGGLE_TIMER, 1000.0, 0.0, 10000.0, 100.0).range_validator(true).build(),
        OptionDef::boolean(BIOME_BLENDING, true).build(),
        OptionDef::boolean(DISPLAY_WORLD_MAP_CHUNKS, true).build(),
        OptionDef::boolean(TERRAIN_DEPTH, true).build(),
        OptionDef::range(TERRAIN_SLOPES, 2, 0, 3).build(),
        OptionDef::boolean(DISPLAY_REDSTONE, true).build(),
        OptionDef::boolean(DISPLAY_FLOWERS, true).build(),
        OptionDef::boolean(BLOCK_TRANSPARENCY, true).build(),
        OptionDef::boolean(DISPLAY_STAINED_GLASS, true).build(),
        OptionDef::boolean(ADJUST_HEIGHT_FOR_SHORT_BLOCKS, true).build(),
        OptionDef::boolean(ANTI_ALIASING, true).build(),
        OptionDef::indexed(SIZE, 0, 0, 196, |i| if i == 0 { 0 } else { i + 54 }).build(),
        OptionDef::range(SHAPE, 0, 0, 1).build(),
        OptionDef::boolean(NORTH_LOCKED, false).build(),
        OptionDef::range(ZOOM, 1, 1, 6).build(),
        OptionDef::boolean(FURTHER_ZOOMOUT, false).build(),
        OptionDef::range(CAVE_ZOOM, 2, 1, 4).build(),
        OptionDef::range(ZOOM_ENLARGED, 0, 0, 6).build(),
        OptionDef::boolean(CENTERED_ENLARGED, false).build(),
        OptionDef::boolean(KEEP_ENLARGED_UNLOCKED, false).build(),
        OptionDef::boolean(TOGGLED_ENLARGED, false).build(),
        OptionDef::boolean(LIGHTING, true).build(),
        OptionDef::range(OPACITY, 100, 30, 100).build(),
        OptionDef::range(FRAME, 0, 0, 3).build(),
        OptionDef::range(FRAME_COLOR, 9, 0, 15).build(),
        OptionDef::boolean(HIDE_UNDER_SCREEN, true).build(),
        OptionDef::boolean(HIDE_UNDER_F3, true).build(),
        OptionDef::range(BOSS_HEALTH_PUSH_BOX, 1, 0, 2).build(),
        OptionDef::range(POTION_EFFECT_PUSH_BOX, 1, 0, 2).build(),
        OptionDef::range(CHUNK_GRID, -1, -1, 15).validator(|v| matches!(v, Value::Int(v) if *v >= -16 && *v < 16)).range_validator(false).build(),
        OptionDef::range(CHUNK_GRID_LINE_WIDTH, 1, 1, 8).build(),
        OptionDef::boolean(SLIME_CHUNKS, false).build(),
        OptionDef::boolean(OPEN_SLIME_CHUNKS_SCREEN, true).build(),
        OptionDef::range(LIGHT_OVERLAY_TYPE, 0, 0, 3).validator(|v| matches!(v, Value::Int(v) if *v >= -3 && *v <= 3)).range_validator(false).build(),
        OptionDef::range(LIGHT_OVERLAY_MAX_LIGHT, 7, 0, 15).build(),
        OptionDef::range(LIGHT_OVERLAY_MIN_LIGHT, 0, 0, 15).build(),
        OptionDef::range(LIGHT_OVERLAY_COLOR, 13, 0, 15).build(),
        OptionDef::boolean(OPAC_CLAIMS, true).build(),
        OptionDef::range(OPAC_CLAIMS_FILL_OPACITY, 46, 1, 100).build(),
        OptionDef::range(OPAC_CLAIMS_BORDER_OPACITY, 80, 1, 100).build(),
        OptionDef::boolean(OPAC_CURRENT_CLAIM, true).build(),
        OptionDef::range(INFO_DISPLAY_BG_OPACITY, 40, 1, 100).build(),
        OptionDef::range(INFO_DISPLAY_ALIGNMENT, 0, 0, 2).build(),
        OptionDef::plain(INFO_DISPLAY_CONFIG, Kind::InfoDisplays, info_default()).save_default(false).overridable(false).build(),
        OptionDef::range(RENDER_LAYER, 1, 0, 100).build(),
        OptionDef::range(UNDISCOVERED_OPACITY, 50, 0, 100).build(),
        OptionDef::boolean(DISCOVERED_WAYSTONE_WAYPOINTS, true).build(),
        OptionDef::boolean(OTHER_WAYSTONE_WAYPOINTS, true).build(),
    ]
}
