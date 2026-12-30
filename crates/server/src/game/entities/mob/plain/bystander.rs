use std::cell::Cell;

use calcite_ai::{Bystander, Fact, PlayerGlimpse, Prey, Threats, checks_goals};
use calcite_data::attribute_ids::{FOLLOW_RANGE, TEMPT_RANGE};
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_items::EquipmentSlot;
use calcite_pathfinding::NavigationKind;
use calcite_random::LegacyRandom;

use super::super::ageable::Animal;
use super::super::hopper_view::threat_class;
use super::super::hostile::Hostile;
use super::super::monster::{BRIGHT, magic_value_at};
use super::super::view::MobCtx;
use super::super::{MobKind, MobState, hostile, mob_mut, state};
use super::glance::may_glance;
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::game::entities::kind_set::KindSet;
use crate::game::entities::player_kind;
use crate::game::spawning::is_village_poi;
use crate::physics::Dimensions;
use crate::world::{Level, World};

#[derive(Clone, Copy)]
pub(in crate::game) struct Scene<'a> {
    pub store: &'a Entities,
    pub world: &'a World,
    pub level: usize,
    pub players: &'a [PlayerGlimpse],
}

pub(in crate::game) struct Lull {
    random: LegacyRandom,
    worn: [u32; 2],
}

struct Watch<'a> {
    entity: &'a Entity,
    mob: &'a MobState,
    scene: Scene<'a>,
    size: Dimensions,
    idle: i32,
    nearest: Cell<Option<f64>>,
}

impl Watch<'_> {
    fn level(&self) -> &Level {
        &self.scene.world.levels[self.scene.level]
    }

    fn any_within(&self, kinds: KindSet, inflate: [f64; 3]) -> bool {
        let area = self.entity.body.area(self.size).inflate(inflate);
        !self.scene.store.search_kinds(&area, kinds).is_empty()
    }

    fn burdened_by_sun(&self) -> bool {
        self.bright_outside()
            && self.mob.equipment.get(EquipmentSlot::Head).is_none()
            && matches!(self.mob.navigation.path.kind(), NavigationKind::Ground | NavigationKind::WallClimber | NavigationKind::Warden)
    }
}

impl Bystander for Watch<'_> {
    fn holds(&self, fact: Fact) -> bool {
        let Watch { entity, mob, .. } = self;
        match fact {
            Fact::Target => mob.target.is_some(),
            Fact::Hurt => mob.combat.hurt_by_mob.is_some(),
            Fact::Panicked => mob.combat.recent_damage(self.game_time()).is_some(),
            Fact::InLove => mob.kind.animal().is_some_and(Animal::is_in_love),
            Fact::Young => mob.kind.animal().is_some_and(|animal| animal.ageable.age < 0),
            Fact::Burning => entity.on_fire(),
            Fact::SunOnHead => self.burdened_by_sun(),
            Fact::Afloat => !entity.wetness.contact.is_clear(),
            Fact::Swelling => mob.target.is_some() || matches!(&mob.kind, MobKind::Hostile(Hostile::Creeper(_))) && hostile::creeper_swell_dir(&entity.data) > 0,
            Fact::Walled => entity.body.horizontal_collision(),
            Fact::Walking => mob.navigation.path.is_in_progress(),
        }
    }

    fn idle_ticks(&self) -> i32 {
        self.idle
    }

    fn game_time(&self) -> i64 {
        self.level().game_time()
    }

    fn position(&self) -> [f64; 3] {
        self.entity.body.position
    }

    fn players(&self) -> &[PlayerGlimpse] {
        self.scene.players
    }

    fn nearest_player_sqr(&self) -> f64 {
        if let Some(nearest) = self.nearest.get() {
            return nearest;
        }
        let position = self.position();
        let nearest = self.scene.players.iter().map(|player| player.glimpse.distance_to_sqr(position)).fold(f64::INFINITY, f64::min);
        self.nearest.set(Some(nearest));
        nearest
    }

    fn follow_range(&self) -> f64 {
        self.mob.living.attributes.value(FOLLOW_RANGE)
    }

    fn tempt_range(&self) -> f64 {
        self.mob.living.attributes.value(TEMPT_RANGE)
    }

    fn mob_griefing(&self) -> bool {
        self.scene.world.rules.boolean(MOB_GRIEFING)
    }

    fn bright_outside(&self) -> bool {
        self.level().is_bright_outside()
    }

    fn shaded(&self) -> bool {
        magic_value_at(self.scene.world, self.scene.level, self.position(), self.size.eye_height) < BRIGHT
    }

    fn sections_to_village(&self) -> i32 {
        let [x, y, z] = self.entity.body.block_position().map(|axis| axis >> 4);
        self.level().poi.borrow().sections_to_village((x, y, z), &is_village_poi)
    }

    fn prey_within(&self, prey: Prey, range: f64) -> bool {
        match prey {
            Prey::Players => self.player_within(range),
            Prey::Kinds(kinds) => self.any_within(KindSet::named(kinds), [range; 3]),
            Prey::Class(class) => self.any_within(KindSet::of_class(class).without(player_kind()), [range; 3]),
            Prey::LivingExcept(_) | Prey::Mod(_) => true,
        }
    }

    fn threat_within(&self, threats: Threats, inflate: [f64; 3]) -> bool {
        threat_class(threats).is_none_or(|class| self.any_within(KindSet::of_class(class).without(player_kind()), inflate))
    }
}

pub(super) fn may_survey(id: i32, tick_count: i32, mob: &mut MobState) -> bool {
    if !may_glance(mob) {
        return false;
    }
    if !checks_goals(id, tick_count) {
        return mob.selectors.rests_between_checks();
    }
    mob.selectors.survey::<MobCtx>();
    true
}

pub(super) fn lull(entity: &Entity, tick_count: i32, scene: Scene, (size, idle): (Dimensions, i32), mut random: LegacyRandom) -> Option<Lull> {
    if !checks_goals(entity.id, tick_count) {
        return Some(Lull { random, worn: [0; 2] });
    }
    let mob = state(entity)?;
    let watch = Watch { entity, mob, scene, size, idle, nearest: Cell::new(None) };
    let worn = mob.selectors.overlooks::<MobCtx>(&watch, &mut random)?;
    Some(Lull { random, worn })
}

pub(super) fn pass(entity: &mut Entity, Lull { random, worn }: Lull, game_time: i64) {
    entity.random = random;
    mob_mut(&mut entity.behavior).selectors.wear(worn, game_time);
}
