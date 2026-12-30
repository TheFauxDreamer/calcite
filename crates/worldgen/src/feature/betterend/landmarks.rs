//! What Better End makes of the End's pillars and its exit portal (`SpikeFeatureMixin`, `EndSpikeMixin`,
//! `EndPodiumFeatureMixin`). Both stand on the ground, at heights the mod keeps with the world.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::fill;
use crate::chunk::{ChunkEntity, HeightmapKind};
use crate::feature::blocks::block;
use crate::feature::defs::SpikeDef;
use crate::feature::kinds::end::{Crystal, cage_bars, crystal_data};
use crate::feature::traits::can_be_replaced;
use crate::template::geometry::{Mirror, Rotation};
use crate::template::{PlaceSettings, SettingsRandom, Target, TemplateLevel, place_in_world, template, template_id};

const UPDATE_CLIENTS: u32 = 2;
/// The pillars this close to the middle keep the height they once had.
const KEPT_DISTANCE: i64 = 100;
const HEIGHT_BASE: i32 = 64;
/// What the mod takes for the ground below a pillar it hasn't built yet.
const UNKNOWN_GROUND: i32 = 65;
const MIDDLE_OFFSET: i32 = 54;
const BASE_DEPTH: i32 = 3;
const PLAIN_DEPTH: i32 = 15;
const CRYING_CHANCE: i32 = 24;

/// The settings the mod has for them.
#[derive(Clone, Copy, Debug)]
pub struct EndChanges {
    pub pillars: bool,
    pub replaces_pillars: bool,
    pub portal: bool,
    pub replaces_portal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    Pillar { x: i32, z: i32, ground: i32 },
    Portal([i32; 3]),
}

/// Told about every landmark whose height is found, to save it.
pub type Keeper = Box<dyn FnMut(Landmark) + Send>;

#[derive(Default)]
struct Landmarks {
    pillars: HashMap<(i32, i32), i32>,
    portal: Option<[i32; 3]>,
    keeper: Option<Keeper>,
}

impl Landmarks {
    fn note(&mut self, landmark: Landmark) {
        match landmark {
            Landmark::Pillar { x, z, ground } => {
                self.pillars.insert((x, z), ground);
            }
            Landmark::Portal(position) => self.portal = Some(position),
        }
    }

    fn keep(&mut self, landmark: Landmark) {
        self.note(landmark);
        if let Some(keeper) = &mut self.keeper {
            keeper(landmark);
        }
    }
}

static CHANGES: OnceLock<EndChanges> = OnceLock::new();
static LANDMARKS: Mutex<Option<Landmarks>> = Mutex::new(None);

pub fn change_end(changes: EndChanges) {
    CHANGES.set(changes).expect("the settings are read once");
}

/// Starts over with what a world has saved.
pub fn load_landmarks(saved: impl IntoIterator<Item = Landmark>, keeper: Keeper) {
    let mut landmarks = Landmarks::default();
    for landmark in saved {
        landmarks.note(landmark);
    }
    landmarks.keeper = Some(keeper);
    *lock() = Some(landmarks);
}

fn lock() -> MutexGuard<'static, Option<Landmarks>> {
    LANDMARKS.lock().expect("no thread panics while it holds the landmarks")
}

pub(in crate::feature) fn changes() -> Option<&'static EndChanges> {
    CHANGES.get()
}

/// `EndSpike.getHeight`, for whoever isn't building the pillar.
pub fn spike_height(spike: &SpikeDef) -> i32 {
    if changes().is_none() {
        return spike.height;
    }
    let ground = lock().as_ref().and_then(|landmarks| landmarks.pillars.get(&(spike.x, spike.z)).copied());
    ground.unwrap_or(UNKNOWN_GROUND) + spike.height - MIDDLE_OFFSET
}

fn ground_below<L: TemplateLevel>(level: &L, spike: &SpikeDef) -> i32 {
    let surface = || level.height(HeightmapKind::WorldSurface, spike.x, spike.z) - 1;
    let (x, z) = (i64::from(spike.x), i64::from(spike.z));
    if x * x + z * z >= KEPT_DISTANCE * KEPT_DISTANCE {
        return surface();
    }
    let mut landmarks = lock();
    let landmarks = landmarks.get_or_insert_default();
    if let Some(&ground) = landmarks.pillars.get(&(spike.x, spike.z)) {
        return ground;
    }
    let ground = surface();
    landmarks.keep(Landmark::Pillar { x: spike.x, z: spike.z, ground });
    ground
}

fn place_template<L: TemplateLevel>(name: &str, position: impl FnOnce([i32; 3]) -> [i32; 3], level: &mut L, random: &mut L::Random) -> (i32, i32) {
    let id = template_id(&format!("betterend:{name}"));
    let size = template(id).size;
    let position = position(size);
    let settings = PlaceSettings {
        mirror: Mirror::None,
        rotation: Rotation::None,
        pivot: [0; 3],
        ignore_entities: false,
        bounding_box: None,
        apply_waterlogging: true,
        known_shape: false,
        finalize_entities: false,
        processors: Vec::new(),
    };
    let mut target = Target { level, random, settings_random: SettingsRandom::Positional, spawning: None };
    place_in_world(id, position, position, &settings, &mut target, UPDATE_CLIENTS);
    (position[1], size[1])
}

/// Fills a round column where nothing solid stands.
fn fill_column<L: TemplateLevel>(level: &mut L, random: &mut L::Random, spike: &SpikeDef, radius: i32, heights: std::ops::Range<i32>, mut state: impl FnMut(&mut L::Random, bool) -> BlockState) {
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx * dx + dz * dz > radius * radius + 1 {
                continue;
            }
            for y in heights.clone() {
                let position = [spike.x + dx, y, spike.z + dz];
                if can_be_replaced(level.block(position)) {
                    let state = state(random, dx.abs() == radius || dz.abs() == radius);
                    fill::set(level, random, position, state);
                }
            }
        }
    }
}

pub(in crate::feature) fn place_spike<L: TemplateLevel>(changes: &EndChanges, level: &mut L, random: &mut L::Random, spike: &SpikeDef, crystal: Crystal) {
    let ground = ground_below(level, spike);
    let top = ground + spike.height - HEIGHT_BASE;
    let obsidian = block("minecraft:obsidian").default_state();
    if changes.replaces_pillars && (2..6).contains(&spike.radius) {
        let radius = spike.radius - 1;
        let cage = if spike.guarded { "_cage" } else { "" };
        let centered = |[width, _, depth]: [i32; 3], y| [spike.x - (width >> 1), y, spike.z - (depth >> 1)];
        // Both sizes are asked for before either is placed, but neither changes the other.
        let (base, height) = place_template(&format!("pillars/pillar_base_{radius}"), |size| centered(size, ground - BASE_DEPTH), level, random);
        place_template(&format!("pillars/pillar_top_{radius}{cage}"), |size| centered(size, top), level, random);
        let crying = block("minecraft:crying_obsidian").default_state();
        fill_column(level, random, spike, radius, base + height..top, |random, edge| {
            if edge && random.next_int_bounded(CRYING_CHANCE) == 0 { crying } else { obsidian }
        });
        return;
    }
    fill_column(level, random, spike, spike.radius, ground - PLAIN_DEPTH..top, |_, _| obsidian);
    fill::set(level, random, [spike.x, top, spike.z], block("minecraft:bedrock").default_state());
    let yaw = random.next_float() * 360.0;
    let position = [f64::from(spike.x) + 0.5, f64::from(top + 1), f64::from(spike.z) + 0.5];
    level.add_entity(ChunkEntity { kind: "minecraft:end_crystal", position, rotation: [yaw, 0.0], data: crystal_data(crystal) });
    if spike.guarded {
        for ([dx, dy, dz], state) in cage_bars(block("minecraft:iron_bars").default_state()) {
            fill::set(level, random, [spike.x + dx, top + dy, spike.z + dz], state);
        }
    }
}

/// `be_updatePortalPos`: a portal on the lowest layer of all is looked for again every time.
fn portal_position<L: TemplateLevel>(level: &L) -> [i32; 3] {
    let mut landmarks = lock();
    let landmarks = landmarks.get_or_insert_default();
    if let Some(known) = landmarks.portal.filter(|[_, y, _]| *y != 0) {
        return known;
    }
    let position = [0, level.height(HeightmapKind::WorldSurface, 0, 0), 0];
    landmarks.keep(Landmark::Portal(position));
    position
}

/// Where the exit portal goes, if it isn't built already.
pub(in crate::feature) fn place_podium<L: TemplateLevel>(changes: &EndChanges, level: &mut L, random: &mut L::Random, active: bool) -> Result<bool, [i32; 3]> {
    if !changes.portal {
        return Ok(false);
    }
    let [x, y, z] = portal_position(level);
    if !changes.replaces_portal {
        return Err([x, y, z]);
    }
    let name = if active { "portal/end_portal_active" } else { "portal/end_portal_inactive" };
    place_template(name, |[width, _, depth]| [x - (width >> 1), y - BASE_DEPTH, z - (depth >> 1)], level, random);
    Ok(true)
}
