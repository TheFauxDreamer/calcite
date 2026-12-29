//! The dragonfly and the silk moth, and the moth's way home.

use std::sync::LazyLock;

use calcite_ai::{AirView, BreedGoal, DragonflyWanderGoal, EndFlierView, FloatGoal, FollowParentGoal, MoveStyle, ReturnToHiveGoal, SilkHome, SilkMothView, SilkMothWanderGoal, TemptGoal};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};

use super::super::MobState;
use super::super::ageable::Animal;
use super::super::navigation::Navigation;
use super::super::view::MobCtx;
use super::super::voice::sound_id;
use crate::game::entities::load_codecs;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::BLOCKS;
use crate::world::blocks::UPDATE_ALL;
use crate::world::interaction::{facing, value, with};

pub const SILK_MOTH: &str = "betterend:silk_moth";
const NEST: &str = "betterend:silk_moth_nest";
const HIVE: &str = "betterend:silk_moth_hive";
const BLOSSOM_BERRY: &str = "betterend:blossom_berry";
const FULLNESS: &str = "fullness";
const HIVE_POS: &str = "HivePos";
const HIVE_WORLD: &str = "HiveWorld";
const ENTER_SOUND: &str = "minecraft:block.beehive.enter";
const MAX_TURN: i32 = 20;
const DRAGONFLY_SPEED: f64 = 1.0;
const MOTH_BREED_SPEED: f64 = 1.0;
const MOTH_SPEED: f64 = 1.25;
const CENTER: f64 = 0.5;

/// Where a silk moth lives: the block, and its level by name.
pub struct Hive {
    pub pos: [i32; 3],
    pub level: String,
}

#[derive(Default)]
pub struct SilkMoth {
    pub animal: Animal,
    pub hive: Option<Hive>,
}

impl SilkMoth {
    pub(super) fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        if let Some(hive) = &self.hive {
            put(HIVE_POS, Tag::IntArray(hive.pos.to_vec()));
            put(HIVE_WORLD, Tag::String(hive.level.clone()));
        }
    }

    pub(super) fn load(&mut self, tag: &Compound) {
        let Some(pos) = tag.get(HIVE_POS).and_then(|pos| load_codecs::block_pos(pos).result_or_partial()) else {
            return;
        };
        let level = tag.string(HIVE_WORLD).unwrap_or_default();
        let level = if level.contains(':') { level.to_owned() } else { format!("minecraft:{level}") };
        self.hive = Some(Hive { pos, level });
    }
}

pub fn silk_moth_eats(item: u32) -> bool {
    static BERRY: LazyLock<Option<u32>> = LazyLock::new(|| calcite_data::entry_id("minecraft:item", BLOSSOM_BERRY));
    *BERRY == Some(item)
}

fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Flutter, &mob.living);
    mob.navigation.path.set_can_open_doors(false);
    // Off at first, then on with the goal that floats.
    mob.navigation.path.set_can_float(true);
    mob.controls.movement.style = MoveStyle::Flying { max_turn: MAX_TURN, hovers_in_place: true };
    for path_type in [PathType::Water, PathType::FireInNeighbor] {
        mob.navigation.malus.set(path_type, -1.0);
    }
}

pub(super) fn dragonfly_constructed(mob: &mut MobState) {
    constructed(mob);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(BreedGoal::new(DRAGONFLY_SPEED)));
    goals.add_goal(3, Box::new(FollowParentGoal::new(DRAGONFLY_SPEED)));
    goals.add_goal(4, Box::new(DragonflyWanderGoal));
}

pub(super) fn silk_moth_constructed(mob: &mut MobState) {
    constructed(mob);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(ReturnToHiveGoal::default()));
    goals.add_goal(2, Box::new(BreedGoal::new(MOTH_BREED_SPEED)));
    goals.add_goal(3, Box::new(TemptGoal::new(MOTH_SPEED, Box::new(silk_moth_eats), false)));
    goals.add_goal(5, Box::new(FollowParentGoal::new(MOTH_SPEED)));
    goals.add_goal(8, Box::new(SilkMothWanderGoal));
    goals.add_goal(9, Box::new(FloatGoal::new()));
}

impl AirView for MobCtx<'_> {
    fn is_empty_block(&self, block: [i32; 3]) -> bool {
        self.me.block(block).is_air()
    }
}

impl EndFlierView for MobCtx<'_> {
    fn travel_to(&mut self, block: [i32; 3], reach: i32, speed: f64) {
        self.navigate(|path, view, cache, walker| {
            let created = path.create_path_to(view, Some(cache), walker, block, reach);
            path.move_to(view, walker, created, speed)
        });
    }
}

impl SilkMothView for MobCtx<'_> {
    fn hive(&self) -> Option<[i32; 3]> {
        let hive = self.silk_moth.as_deref()?.as_ref()?;
        (hive.level == self.me.world.levels[self.me.level].name).then_some(hive.pos)
    }

    fn forget_hive(&mut self) {
        if let Some(hive) = self.silk_moth.as_deref_mut() {
            *hive = None;
        }
    }

    fn silk_home(&self, block: [i32; 3]) -> Option<SilkHome> {
        let state = self.me.block(block);
        let built = match state.block().name() {
            HIVE => true,
            NEST => false,
            _ => return None,
        };
        let entrance = facing(state)?.relative(block);
        let fullness = value(state, FULLNESS)?.parse().ok()?;
        Some(SilkHome { entrance, fullness, built })
    }

    fn fill_silk_home(&mut self, block: [i32; 3], fullness: i32) {
        let filled = with(self.me.block(block), FULLNESS, &fullness.to_string());
        self.effects.push(Effect::SetBlock(block, filled, UPDATE_ALL));
    }

    fn enter_silk_home(&mut self, entrance: [i32; 3]) {
        let position = entrance.map(|axis| f64::from(axis) + CENTER);
        self.effects.push(Effect::Sound(Footstep { sound: sound_id(ENTER_SOUND).into(), volume: 1.0, pitch: 1.0, position }, BLOCKS));
        self.effects.push(Effect::Discard);
    }
}
