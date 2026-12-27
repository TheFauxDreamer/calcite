use calcite_ai::{BeggarView, CombatView, Combatant, LlamaWaryView, NeutralView, Owner, TamableView};
use calcite_data::entity_data_ids::{LLAMA_DATA_STRENGTH_ID, TAMABLE_ANIMAL_DATA_FLAGS_ID};
use calcite_data::{BlockState, ShapeRule, entity_is};
use calcite_pathfinding::{NodeEvaluator, PathType};
use calcite_protocol::play::EntityValue;

use super::super::view::MobCtx;
use super::anger::{Anger, NO_ANGER_END_TIME, anger_ticks, end_time, is_angry};
use super::pet::{self, Pet};
use super::wolf;
use crate::game::entities::wire_values::long_value;
use crate::physics::{Aabb, Fluids, no_collision, no_entity_collision};

const FLIES_TO_OWNER: &str = "Parrot";
const CREEPER: &str = "Creeper";
const GHAST: &str = "Ghast";
const ARMOR_STAND: &str = "ArmorStand";
const WOLF_CLASS: &str = "Wolf";
const TAMABLE_CLASS: &str = "TamableAnimal";

pub struct PetCtx<'a> {
    pub pet: &'a mut Pet,
    pub owner: Option<Owner>,
    pub leashed: bool,
}

pub struct AngerCtx<'a> {
    pub anger: &'a mut Anger,
    pub slot: Option<u8>,
    pub forget_hurt_by: bool,
    pub calm_kin: Option<Aabb>,
}

impl MobCtx<'_> {
    fn pet_ctx(&self) -> Option<&PetCtx<'_>> {
        self.pet.as_ref()
    }

    pub(in crate::game::entities::mob) fn pending(&self, slot: u8) -> &EntityValue {
        self.synched.iter().rev().find(|(pending, _)| *pending == slot).map_or_else(|| self.data.get(slot), |(_, value)| value)
    }

    pub(in crate::game::entities::mob) fn pending_tame(&self) -> bool {
        matches!(self.pending(TAMABLE_ANIMAL_DATA_FLAGS_ID), EntityValue::Byte(flags) if flags & 4 != 0)
    }

    pub(super) fn anger_end(&self) -> Option<i64> {
        let anger = self.anger.as_ref()?;
        let Some(slot) = anger.slot else {
            return Some(anger.anger.end);
        };
        Some(match self.pending(slot) {
            value @ EntityValue::Raw(..) => crate::game::entities::wire_values::long_of(value),
            _ => end_time(self.data, slot),
        })
    }

    pub(super) fn set_anger_end(&mut self, end: i64) {
        let Some(anger) = self.anger.as_mut() else {
            return;
        };
        match anger.slot {
            Some(slot) => self.synched.push((slot, long_value(end))),
            None => anger.anger.end = end,
        }
    }

    pub fn angry(&self) -> bool {
        let game_time = self.me.world.levels[self.me.level].game_time();
        self.anger_end().is_some_and(|end| is_angry(end, game_time))
    }

    pub fn start_anger_timer(&mut self) {
        if self.anger.as_ref().is_some_and(|anger| anger.anger.endless) {
            return self.set_anger_end(i64::MAX);
        }
        let game_time = self.me.world.levels[self.me.level].game_time();
        let ticks = anger_ticks(self.random);
        self.set_anger_end(game_time + ticks);
    }

    pub fn stop_being_angry(&mut self) {
        self.last_hurt_by = None;
        if let Some(anger) = self.anger.as_mut() {
            anger.forget_hurt_by = true;
            anger.anger.target = None;
        }
        self.target = None;
        self.enderman_aim(None);
        self.set_anger_end(NO_ANGER_END_TIME);
    }

    pub fn uuid_of(&self, id: i32) -> Option<u128> {
        self.keepers.iter().find(|keeper| keeper.id == id).map(|keeper| keeper.uuid).or_else(|| self.store.get(id).map(|entity| entity.uuid))
    }

    pub fn valid_player_target(&self, target: &Combatant) -> bool {
        target.player && !target.creative_or_spectator && !self.peaceful()
    }
}

impl TamableView for MobCtx<'_> {
    fn tame(&self) -> bool {
        self.pending_tame()
    }

    fn ordered_to_sit(&self) -> bool {
        self.pet_ctx().is_some_and(|pet| pet.pet.ordered_to_sit)
    }

    fn set_in_sitting_pose(&mut self, sitting: bool) {
        let EntityValue::Byte(flags) = *self.pending(TAMABLE_ANIMAL_DATA_FLAGS_ID) else {
            return;
        };
        let flags = if sitting { flags | 1 } else { flags & !1 };
        self.synched.push((TAMABLE_ANIMAL_DATA_FLAGS_ID, EntityValue::Byte(flags)));
        if calcite_data::entity_types()[self.kind].name == wolf::WOLF {
            self.me.head_x_limit = sitting.then_some(wolf::SITTING_HEAD_X_ROT);
        }
    }

    fn owner(&self) -> Option<Owner> {
        self.pet_ctx()?.owner
    }

    fn passenger_or_leashed(&self) -> bool {
        self.passenger || self.pet_ctx().is_some_and(|pet| pet.leashed)
    }

    fn wants_to_attack(&self, target: i32, owner: &Owner) -> bool {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == target) {
            let Some(keeper) = self.players.iter().find(|seen| seen.glimpse.id == owner.glimpse.id) else {
                return true;
            };
            let harmable = self.me.world.player_can_harm_player(keeper.uuid, player.uuid);
            return player.glimpse.id != keeper.glimpse.id && harmable;
        }
        let Some(entity) = self.store.get(target) else {
            return true;
        };
        if [CREEPER, GHAST, ARMOR_STAND].iter().any(|class| entity_is(entity.kind, class)) {
            return false;
        }
        if entity_is(entity.kind, WOLF_CLASS) {
            let owner_uuid = self.uuid_of(owner.glimpse.id);
            return !pet::is_tame(&entity.data) || pet::owner(&entity.data).is_none() || pet::owner(&entity.data) != owner_uuid;
        }
        !(entity_is(entity.kind, TAMABLE_CLASS) && pet::is_tame(&entity.data))
    }

    fn can_teleport_to(&mut self, block: [i32; 3]) -> bool {
        let walkable = self.navigate_own(|_, view, cache, walker| NodeEvaluator::static_path_type(view, Some(cache), walker, block)) == PathType::Walkable;
        if !walkable {
            return false;
        }
        let below: BlockState = self.me.world.block_state(self.me.level, [block[0], block[1] - 1, block[2]]);
        if !entity_is(self.kind, FLIES_TO_OWNER) && below.block().shape_rule() == ShapeRule::Leaves {
            return false;
        }
        let here = self.me.body.block_position();
        let delta = [0, 1, 2].map(|axis| f64::from(block[axis] - here[axis]));
        let area = self.me.body.area(self.me.size).moved(delta);
        no_collision(self.me.world, self.me.level, area, Fluids::Pass) && no_entity_collision(&area, &self.me.body.colliders)
    }

    fn snap_to(&mut self, position: [f64; 3]) {
        self.me.body.position = position;
        self.me.living.old_position = position;
    }
}

impl NeutralView for MobCtx<'_> {
    fn forget_current_target_and_refresh_anger(&mut self) {
        self.stop_being_angry();
        self.start_anger_timer();
    }

    fn refresh_anger_of_kin(&mut self, [x0, y0, z0, x1, y1, z1]: [f64; 6]) {
        if let Some(anger) = self.anger.as_mut() {
            anger.calm_kin = Some(Aabb::new([x0, y0, z0], [x1, y1, z1]));
        }
    }
}

impl BeggarView for MobCtx<'_> {
    fn interesting(&self, item: u32) -> bool {
        item != 0 && (wolf::is_bone(item) || wolf::is_food(item))
    }

    fn set_interested(&mut self, interested: bool) {
        self.synched.push(wolf::interested_value(interested));
    }
}

impl LlamaWaryView for MobCtx<'_> {
    fn llama_strength(&self, llama: i32) -> i32 {
        self.store.get(llama).map_or(0, |entity| entity.data.int(LLAMA_DATA_STRENGTH_ID))
    }
}

pub fn angry_at(ctx: &MobCtx<'_>, target: &Combatant) -> bool {
    if ctx.anger.is_none() {
        return false;
    }
    if !calcite_ai::can_attack(ctx, target) {
        return false;
    }
    let anger_target = ctx.anger.as_ref().and_then(|anger| anger.anger.target);
    if ctx.valid_player_target(target) && ctx.universal_anger() && ctx.angry() && anger_target.is_none() {
        return true;
    }
    anger_target.is_some_and(|uuid| ctx.uuid_of(target.glimpse.id) == Some(uuid))
}

pub fn owned_by(ctx: &MobCtx<'_>, target: i32) -> bool {
    ctx.pet_ctx().and_then(|pet| pet.owner).is_some_and(|owner| owner.glimpse.id == target)
}

fn resolved_owner(ctx: &MobCtx<'_>, data: &crate::game::entities::data::SynchedData) -> Option<i32> {
    let uuid = pet::owner(data)?;
    ctx.keepers.iter().find(|keeper| keeper.uuid == uuid).map(|keeper| keeper.id).or_else(|| ctx.store.entity_with_uuid(uuid))
}

pub fn alert_allowed(ctx: &MobCtx<'_>, other: i32, hurt_by: i32) -> bool {
    if ctx.panda.is_some() {
        return ctx.aggressive_panda(other);
    }
    if ctx.bear_warning.is_some() {
        return ctx.store.get(other).and_then(super::super::state).is_some_and(|bear| !bear.baby());
    }
    if ctx.pet.is_none() {
        return true;
    }
    let Some(entity) = ctx.store.get(other) else {
        return false;
    };
    let mine = ctx.pet_ctx().and_then(|pet| pet.owner).map(|owner| owner.glimpse.id);
    let theirs = resolved_owner(ctx, &entity.data);
    mine == theirs && !(pet::is_tame(&entity.data) && theirs == Some(hurt_by))
}

pub fn may_mate(ctx: &MobCtx<'_>, partner: i32) -> bool {
    let name = calcite_data::entity_types()[ctx.kind].name;
    if name != wolf::WOLF && name != super::cat::CAT {
        return true;
    }
    let Some(other) = ctx.store.get(partner) else {
        return false;
    };
    let both_tame = ctx.pending_tame() && pet::is_tame(&other.data);
    both_tame && (name == super::cat::CAT || !pet::in_sitting_pose(&other.data))
}
