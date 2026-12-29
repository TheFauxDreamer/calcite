use calcite_ai::brain::behaviors::SpeedEffects;
use calcite_ai::brain::{BrainBody, BrainMob, Category, Seer, targetable, DamageTag, Hurt, Living, ManhattanBox, MemoryKind, MemoryValue};
use calcite_ai::{CombatView, Glimpse, PlayerGlimpse};
use calcite_data::damage_tags::{PANIC_CAUSES, PANIC_ENVIRONMENTAL_CAUSES};
use calcite_data::effect_ids::{SLOWNESS, SPEED};
use calcite_data::damage_types;
use calcite_data::game_rule_ids::FORGIVE_DEAD_PLAYERS;
use calcite_java::mth;

use super::view::{MobCtx, entity_glimpse, glimpsed_alive};
use super::{MobKind, state};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::physics::Aabb;

const PLAYER_EYE_HEIGHT_FALLBACK: f64 = 1.62;
const WATER_REACH_XZ: i32 = 5;
const WATER_REACH_Y: i32 = 1;
const WIDE_MOB: i32 = 2;
const FOLLOWABLE_FRIENDLY_MOBS: &str = "minecraft:followable_friendly_mobs";

pub struct Remembered {
    pub other: i32,
    pub kind: MemoryKind,
    pub value: Option<MemoryValue>,
    pub time_to_live: Option<i64>,
}

fn category_of(name: &str) -> Category {
    match name {
        "monster" => Category::Monster,
        "creature" => Category::Creature,
        "ambient" => Category::Ambient,
        "axolotls" => Category::Axolotls,
        "underground_water_creature" => Category::UndergroundWaterCreature,
        "water_creature" => Category::WaterCreature,
        "water_ambient" => Category::WaterAmbient,
        _ => Category::Misc,
    }
}

pub fn player_living(player: &PlayerGlimpse) -> Living {
    let eye_height = player.glimpse.eye_y - player.glimpse.position[1];
    Living {
        glimpse: player.glimpse,
        kind: calcite_data::entity_type_id("minecraft:player").map_or(0, |kind| kind as u32),
        category: Category::Misc,
        seen_by_anyone: player.seen_by_anyone,
        visibility: player.visibility,
        spectator: player.spectator,
        eye_height: if eye_height > 0.0 { eye_height } else { PLAYER_EYE_HEIGHT_FALLBACK },
        baby: false,
        panicking: false,
    }
}

pub fn mob_living(entity: &Entity, viewer: Option<usize>) -> Option<Living> {
    let mob = state(entity)?;
    let glimpse = entity_glimpse(entity);
    Some(Living {
        glimpse,
        kind: entity.kind as u32,
        category: category_of(entity.definition().category),
        seen_by_anyone: glimpse.alive,
        visibility: super::visibility::visibility_percent(entity, mob, viewer),
        spectator: false,
        eye_height: glimpse.eye_y - glimpse.position[1],
        baby: mob.baby(),
        panicking: mob.panicking,
    })
}

fn is_water(ctx: &MobCtx, block: [i32; 3]) -> bool {
    ctx.me.world.block_state(ctx.me.level, block).fluid().is_water()
}

impl MobCtx<'_> {
    fn player(&self, id: i32) -> Option<&PlayerGlimpse> {
        self.players.iter().find(|player| player.glimpse.id == id)
    }

    fn body_box(glimpse: &Glimpse) -> Aabb {
        Aabb::of_body(glimpse.position, glimpse.size[0], glimpse.size[1])
    }
}

impl BrainBody for MobCtx<'_> {
    fn position(&self) -> [f64; 3] {
        self.me.body.position
    }

    fn baby(&self) -> bool {
        self.baby
    }

    fn dimension(&self) -> String {
        self.me.world.levels[self.me.level].name.clone()
    }
}

impl Seer for MobCtx<'_> {
    fn me(&self) -> i32 {
        self.id
    }

    fn remember_for(&mut self, other: i32, kind: MemoryKind, value: Option<MemoryValue>) {
        self.effects.push(Effect::Remember(Box::new(Remembered { other, kind, value, time_to_live: None })));
    }

    fn living(&self, id: i32) -> Option<Living> {
        if let Some(player) = self.player(id) {
            return Some(player_living(player));
        }
        match self.store.get(id) {
            Some(entity) => mob_living(entity, Some(self.kind)),
            None => self.store.departed(id),
        }
    }

    fn position_of(&self, id: i32) -> Option<[f64; 3]> {
        if let Some(player) = self.player(id) {
            return Some(player.glimpse.position);
        }
        match self.store.get(id) {
            Some(entity) => state(entity).map(|_| entity.body.position),
            None => self.store.departed(id).map(|living| living.glimpse.position),
        }
    }

    fn kind_of(&self, id: i32) -> Option<u32> {
        if let Some(player) = self.player(id) {
            return Some(player_living(player).kind);
        }
        match self.store.get(id) {
            Some(entity) => Some(entity.kind as u32),
            None => self.store.departed(id).map(|living| living.kind),
        }
    }

    fn has_passenger(&self, id: i32) -> bool {
        match self.player(id) {
            Some(player) => player.vehicle == Some(self.id),
            None => self.store.get(id).is_some_and(|entity| entity.vehicle == Some(self.id)),
        }
    }

    fn sees(&mut self, target: &Living) -> bool {
        targetable(self, target)
    }
}

impl BrainMob for MobCtx<'_> {
    fn kind(&self) -> u32 {
        self.kind as u32
    }

    fn damage_is(&self, damage_type: u32, tag: DamageTag) -> bool {
        let tag = match tag {
            DamageTag::PanicCauses => PANIC_CAUSES,
            DamageTag::PanicEnvironmentalCauses => PANIC_ENVIRONMENTAL_CAUSES,
        };
        damage_types()[damage_type as usize].is(tag)
    }

    fn panic_water(&self) -> Option<[i32; 3]> {
        let origin = self.me.body.position.map(|axis| axis.floor() as i32);
        let state = self.me.world.block_state(self.me.level, origin);
        if !calcite_physics::block_collision_shape(state, &self.me.world.levels[self.me.level], origin).is_empty() {
            return None;
        }
        let wide = mth::ceil(self.me.size.width) == WIDE_MOB;
        ManhattanBox::new(origin, WATER_REACH_XZ, WATER_REACH_Y, WATER_REACH_XZ).find(|&[x, y, z]| {
            is_water(self, [x, y, z]) && (!wide || is_water(self, [x, y, z + 1]) && is_water(self, [x + 1, y, z]) && is_water(self, [x + 1, y, z + 1]))
        })
    }

    fn tempting(&self, item: u32) -> bool {
        (self.tempted_by)(item)
    }

    fn followable_friendly(&self, kind: u32) -> bool {
        super::hurt::in_entity_tag(kind as usize, FOLLOWABLE_FRIENDLY_MOBS)
    }

    fn holding_usable_ranged_weapon(&self) -> bool {
        super::nether::piglin_holds_non_melee_weapon(self)
    }

    fn ranged_weapon_range(&self) -> Option<i32> {
        super::nether::piglin_ranged_range(self)
    }

    fn living_by_uuid(&self, uuid: u128) -> Option<(Living, bool)> {
        if let Some(player) = self.players.iter().find(|player| player.uuid == uuid) {
            return Some((player_living(player), true));
        }
        let id = self.store.entity_with_uuid(uuid)?;
        Some((mob_living(self.store.get(id)?, Some(self.kind))?, false))
    }

    fn forgive_dead_players(&self) -> bool {
        self.me.world.rules.boolean(FORGIVE_DEAD_PLAYERS)
    }

    fn sensor_range(&self) -> f64 {
        self.me.world.sensor_range.get()
    }

    fn living_near(&self, inflate: f64) -> Vec<i32> {
        let area = self.nearby_box([inflate; 3]);
        self.store
            .search_with_players(&area)
            .into_iter()
            .filter(|&id| match self.player(id) {
                Some(player) => player.glimpse.alive && MobCtx::body_box(&player.glimpse).intersects(&area),
                None => self.store.get(id).is_some_and(|entity| state(entity).is_some() && glimpsed_alive(entity)),
            })
            .collect()
    }

    fn last_damage(&self) -> Option<Hurt> {
        let (damage_type, attacker) = self.recent_hurt?;
        Some(Hurt { damage_type: damage_type as u32, attacker })
    }

    fn path_to_block(&mut self, target: [i32; 3], accuracy: i32) -> Option<bool> {
        let created = self.navigate(|path, view, cache, walker| path.create_path_to(view, Some(cache), walker, target, accuracy));
        let reaches = created.as_ref().map(|path| path.can_reach());
        self.navigation.created = created;
        reaches
    }

    fn path_to_point(&mut self, target: [f64; 3], accuracy: i32) -> Option<bool> {
        let created = self.navigate(|path, view, cache, walker| path.create_path_to_point(view, Some(cache), walker, target, accuracy));
        let reaches = created.as_ref().map(|path| path.can_reach());
        self.navigation.created = created;
        reaches
    }

    fn follow_found_path(&mut self, speed: f64) -> bool {
        CombatView::follow_created_path(self, speed)
    }

    fn path_id(&self) -> Option<u64> {
        self.navigation.path.path().map(calcite_pathfinding::Path::id)
    }

    fn found_path_id(&self) -> Option<u64> {
        self.navigation.created.as_ref().map(calcite_pathfinding::Path::id)
    }

    fn remember_path(&mut self, id: Option<u64>) {
        self.navigation.path.remember(id);
    }

    fn navigation_stuck(&self) -> bool {
        self.navigation.path.is_stuck()
    }

    fn fluid_at(&self, block: [i32; 3]) -> bool {
        !self.me.world.block_state(self.me.level, block).fluid().is_empty()
    }
}

pub fn kind_tempts(kind: &MobKind) -> fn(u32) -> bool {
    match kind {
        MobKind::Armadillo(_) => super::armadillo::is_food,
        MobKind::Fnf(fnf) => fnf.food_rule(),
        MobKind::BetterEnd(own) => own.food_rule(),
        MobKind::Goat(_) => super::goat::is_food,
        MobKind::Frog(_) => super::frog::is_food,
        MobKind::Axolotl(_) => super::axolotl::is_food,
        MobKind::Sniffer(_) => super::sniffer::is_food,
        MobKind::Nautilus(_) => super::nautilus::tempts,
        kind if super::aquatic::is_tadpole(kind) => super::frog::is_food,
        _ => |_| false,
    }
}

impl SpeedEffects for MobCtx<'_> {
    fn effect_levels(&self) -> (i32, i32) {
        let level = |effect| self.me.living.effects.amplifier(effect).map_or(0, |amplifier| amplifier + 1);
        (level(SPEED), level(SLOWNESS))
    }
}
