use calcite_ai::{Combatant, PlayerGlimpse};

use super::super::hostility::mob_combatant;
use super::super::hurt::dead_or_dying;
use super::super::golem::{Golem, player_created};
use super::super::zombified_piglin::aim;
use super::super::hostile::{Hostile, aim_enderman};
use super::super::{MobKind, mob_mut, state};
use super::Fauna;
use super::anger::{Anger, NO_ANGER_END_TIME, anger_ticks, end_time, is_angry, set_end_time};
use super::keeper::Keeper;
use super::pet;
use crate::game::entities::Entities;
use crate::game::entities::entity::{Behavior, Entity};

const PEACEFUL: u8 = 0;
const CREEPER: &str = "minecraft:creeper";

pub struct Temperament<'a> {
    pub store: &'a Entities,
    pub players: &'a [PlayerGlimpse],
    pub keepers: &'a [Keeper],
    pub strays: &'a [PlayerGlimpse],
    pub game_time: i64,
    pub difficulty: u8,
}

impl Temperament<'_> {
    fn combatant(&self, id: i32) -> Option<Combatant> {
        match self.players.iter().find(|player| player.glimpse.id == id) {
            Some(player) => Some(Combatant::of_player(player)),
            None => self.store.get(id).and_then(|entity| mob_combatant(entity, None)).or_else(|| self.stray(id).map(Combatant::of_player)),
        }
    }

    fn stray(&self, id: i32) -> Option<&PlayerGlimpse> {
        self.strays.iter().find(|stray| stray.glimpse.id == id)
    }

    fn stray_with_uuid(&self, uuid: u128) -> Option<&PlayerGlimpse> {
        self.strays.iter().find(|stray| stray.uuid == uuid)
    }

    fn uuid_of(&self, id: i32) -> Option<u128> {
        match self.keepers.iter().find(|keeper| keeper.id == id) {
            Some(keeper) => Some(keeper.uuid),
            None => self.store.get(id).map(|entity| entity.uuid).or_else(|| self.stray(id).map(|stray| stray.uuid)),
        }
    }

    fn id_with_uuid(&self, uuid: u128) -> Option<i32> {
        match self.keepers.iter().find(|keeper| keeper.uuid == uuid) {
            Some(keeper) => Some(keeper.id),
            None => self.store.entity_with_uuid(uuid).or_else(|| self.stray_with_uuid(uuid).map(|stray| stray.glimpse.id)),
        }
    }

    fn player_with_uuid(&self, uuid: u128) -> Option<&PlayerGlimpse> {
        match self.keepers.iter().find(|keeper| keeper.uuid == uuid) {
            Some(keeper) => self.players.iter().find(|player| player.glimpse.id == keeper.id),
            None => self.stray_with_uuid(uuid),
        }
    }

    fn valid_player_target(&self, target: &Combatant) -> bool {
        target.player && !target.creative_or_spectator && self.difficulty != PEACEFUL
    }
}

#[derive(Clone, Copy)]
enum Clock {
    Synched(u8),
    Kept,
}

fn anger_clock(entity: &Entity) -> Option<Clock> {
    match &state(entity)?.kind {
        MobKind::Fauna(Fauna::Wolf(_)) => Some(Clock::Synched(super::wolf::ANGER_SLOT)),
        MobKind::Fauna(Fauna::Bee(_)) => Some(Clock::Synched(super::bee::ANGER_SLOT)),
        MobKind::Golem(Golem::Iron(_)) | MobKind::Fauna(Fauna::PolarBear(_)) | MobKind::Hostile(Hostile::Enderman(_)) => Some(Clock::Kept),
        MobKind::Zombie(zombie) if zombie.piglin.is_some() => Some(Clock::Kept),
        MobKind::Fnf(fnf) if fnf.mauler().is_some() => Some(Clock::Synched(crate::game::entities::mob::friendsandfoes::mauler::anger_slot())),
        MobKind::Aether(aether) => aether.anger().map(|_| Clock::Kept),
        _ => None,
    }
}

fn held(entity: &mut Entity) -> Option<&mut Anger> {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return None;
    };
    match &mut mob.kind {
        MobKind::Fauna(Fauna::Wolf(wolf)) => Some(&mut wolf.anger),
        MobKind::Fauna(Fauna::Bee(bee)) => Some(&mut bee.anger),
        MobKind::Fauna(Fauna::PolarBear(bear)) => Some(&mut bear.anger),
        MobKind::Hostile(Hostile::Enderman(enderman)) => Some(&mut enderman.anger),
        MobKind::Golem(golem) => golem.anger_mut(),
        MobKind::Zombie(zombie) => zombie.piglin.as_deref_mut().map(|piglin| &mut piglin.anger),
        MobKind::Fnf(fnf) => fnf.mauler_mut().map(|mauler| &mut mauler.anger),
        MobKind::Aether(aether) => aether.anger_mut(),
        _ => None,
    }
}

fn anger_target(entity: &mut Entity) -> Option<&mut Option<u128>> {
    held(entity).map(|anger| &mut anger.target)
}

fn clock_end(entity: &Entity, clock: Clock) -> i64 {
    match clock {
        Clock::Synched(slot) => end_time(&entity.data, slot),
        Clock::Kept => match &state(entity).map(|mob| &mob.kind) {
            Some(MobKind::Golem(Golem::Iron(iron))) => iron.anger.end,
            Some(MobKind::Fauna(Fauna::PolarBear(bear))) => bear.anger.end,
            Some(MobKind::Hostile(Hostile::Enderman(enderman))) => enderman.anger.end,
            Some(MobKind::Zombie(zombie)) => zombie.piglin.as_deref().map_or(NO_ANGER_END_TIME, |piglin| piglin.anger.end),
            Some(MobKind::Aether(aether)) => aether.anger().map_or(NO_ANGER_END_TIME, |anger| anger.end),
            _ => NO_ANGER_END_TIME,
        },
    }
}

fn set_clock_end(entity: &mut Entity, clock: Clock, end: i64) {
    match clock {
        Clock::Synched(slot) => set_end_time(&mut entity.data, slot, end),
        Clock::Kept => {
            if let Some(anger) = held(entity) {
                anger.end = end;
            }
        }
    }
}

pub fn stop_being_angry(entity: &mut Entity, slot: u8) {
    calm(entity, Clock::Synched(slot));
}

fn calm(entity: &mut Entity, clock: Clock) {
    let tick_count = entity.tick_count;
    let mob = mob_mut(&mut entity.behavior);
    mob.combat.forget_hurt_by_mob(tick_count);
    mob.target = None;
    aim_enderman(entity, false);
    if let Some(target) = anger_target(entity) {
        *target = None;
    }
    set_clock_end(entity, clock, NO_ANGER_END_TIME);
}

fn start_anger_timer(entity: &mut Entity, clock: Clock, game_time: i64) {
    if kept(entity).is_some_and(|anger| anger.endless) {
        return set_clock_end(entity, clock, i64::MAX);
    }
    let mauler = crate::game::entities::mob::friendsandfoes::mauler::is_mauler(entity);
    let ticks = if mauler { crate::game::entities::mob::friendsandfoes::mauler::anger_ticks(entity) } else { anger_ticks(&mut entity.random) };
    set_clock_end(entity, clock, game_time + ticks);
}

pub fn forget_and_refresh(entity: &mut Entity, game_time: i64) {
    let Some(clock) = anger_clock(entity) else {
        return;
    };
    calm(entity, clock);
    start_anger_timer(entity, clock, game_time);
}

fn valid_target(entity: &Entity, around: &Temperament, target: i32) -> Option<Combatant> {
    let combatant = around.combatant(target)?;
    if combatant.player && combatant.creative_or_spectator {
        return None;
    }
    let attackable = !(combatant.player && around.difficulty == PEACEFUL) && combatant.seen_as_enemy;
    let tamable = state(entity).and_then(|mob| mob.kind.pet()).is_some();
    let owner = tamable && pet::owner(&entity.data).is_some_and(|owner| around.uuid_of(target) == Some(owner));
    (attackable && !owner && !golem_spares(entity, around, &combatant)).then_some(combatant)
}

fn golem_spares(entity: &Entity, around: &Temperament, target: &Combatant) -> bool {
    if !matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Golem(Golem::Iron(_)))) {
        return false;
    }
    if target.player {
        return player_created(&entity.data);
    }
    around.store.get(target.glimpse.id).is_some_and(|other| other.definition().name == CREEPER)
}

pub fn anger_unsettled(entity: &Entity) -> bool {
    anger_clock(entity).is_some() && kept(entity).is_some_and(|anger| anger.unsettled.is_some())
}

pub fn settle_loaded_anger(entity: &mut Entity, around: &Temperament) {
    let Some(clock) = anger_clock(entity) else {
        return;
    };
    let Some(unsettled) = held(entity).and_then(|anger| anger.unsettled.take()) else {
        return;
    };
    if let Some(anger_time) = unsettled.anger_time {
        set_clock_end(entity, clock, around.game_time + anger_time);
    }
    let resolved = anger_target_of(entity).and_then(|uuid| around.id_with_uuid(uuid));
    let target = resolved.and_then(|id| valid_target(entity, around, id)).map(|target| target.glimpse.id);
    let previous = state(entity).and_then(|mob| mob.target).and_then(|id| valid_target(entity, around, id));
    match target {
        Some(id) if previous.is_none() => aim(entity, id),
        _ => mob_mut(&mut entity.behavior).target = target,
    }
    aim_enderman(entity, target.is_some());
}

pub fn forgive_dead_player(entity: &mut Entity, player: u128) {
    let Some(clock) = anger_clock(entity) else {
        return;
    };
    if anger_target_of(entity) == Some(player) {
        calm(entity, clock);
    }
}

fn kept(entity: &Entity) -> Option<&Anger> {
    match &state(entity)?.kind {
        MobKind::Fauna(Fauna::Wolf(wolf)) => Some(&wolf.anger),
        MobKind::Fauna(Fauna::Bee(bee)) => Some(&bee.anger),
        MobKind::Fauna(Fauna::PolarBear(bear)) => Some(&bear.anger),
        MobKind::Hostile(Hostile::Enderman(enderman)) => Some(&enderman.anger),
        MobKind::Golem(Golem::Iron(iron)) => Some(&iron.anger),
        MobKind::Zombie(zombie) => zombie.piglin.as_deref().map(|piglin| &piglin.anger),
        MobKind::Fnf(fnf) => fnf.mauler().map(|mauler| &mauler.anger),
        MobKind::Aether(aether) => aether.anger(),
        _ => None,
    }
}

fn slain_mob_target(around: &Temperament, target: i32, anger: Option<u128>) -> bool {
    let Some(entity) = around.store.get(target) else {
        return false;
    };
    state(entity).is_some_and(|mob| mob.kind.is_mob()) && dead_or_dying(entity) && anger == Some(entity.uuid)
}

pub trait AngerHost {
    fn slain_held_target(&self) -> bool;

    fn valid_target(&self) -> Option<(Combatant, Option<u128>)>;

    fn held_anger(&self) -> Option<u128>;

    fn hold_anger(&mut self, uuid: Option<u128>);

    fn restart_anger_timer(&mut self);

    fn still_angry(&self) -> bool;

    fn calm_down(&mut self);

    fn attackable_player(&self, target: &Combatant) -> bool;

    fn held_player_calm(&self, uuid: u128) -> bool;
}

pub fn update_anger(host: &mut impl AngerHost, stay_angry_if_target_present: bool) {
    if host.slain_held_target() {
        return host.calm_down();
    }
    let anger = host.held_anger();
    let target = host.valid_target();
    if let Some((_, uuid)) = &target {
        let new_target = anger.is_none() || anger != *uuid;
        if new_target {
            host.hold_anger(*uuid);
        }
        if new_target || stay_angry_if_target_present {
            host.restart_anger_timer();
        }
    }
    let unheld = target.as_ref().is_none_or(|(target, _)| !host.attackable_player(target)) || !stay_angry_if_target_present;
    if anger.is_some() && !host.still_angry() && unheld {
        host.calm_down();
    }
    if anger.is_some_and(|uuid| host.held_player_calm(uuid)) {
        host.calm_down();
    }
}

struct EntityAnger<'a> {
    entity: &'a mut Entity,
    around: &'a Temperament<'a>,
    clock: Clock,
}

impl AngerHost for EntityAnger<'_> {
    fn slain_held_target(&self) -> bool {
        let previous = state(self.entity).and_then(|mob| mob.target);
        let anger = anger_target_of(self.entity);
        previous.is_some_and(|target| slain_mob_target(self.around, target, anger))
    }

    fn valid_target(&self) -> Option<(Combatant, Option<u128>)> {
        let previous = state(self.entity).and_then(|mob| mob.target)?;
        let target = valid_target(self.entity, self.around, previous)?;
        let uuid = self.around.uuid_of(target.glimpse.id);
        Some((target, uuid))
    }

    fn held_anger(&self) -> Option<u128> {
        anger_target_of(self.entity)
    }

    fn hold_anger(&mut self, uuid: Option<u128>) {
        if let Some(stored) = anger_target(self.entity) {
            *stored = uuid;
        }
    }

    fn restart_anger_timer(&mut self) {
        start_anger_timer(self.entity, self.clock, self.around.game_time);
    }

    fn still_angry(&self) -> bool {
        is_angry(clock_end(self.entity, self.clock), self.around.game_time)
    }

    fn calm_down(&mut self) {
        calm(self.entity, self.clock);
    }

    fn attackable_player(&self, target: &Combatant) -> bool {
        self.around.valid_player_target(target)
    }

    fn held_player_calm(&self, uuid: u128) -> bool {
        self.around.player_with_uuid(uuid).is_some_and(|player| player.creative || player.spectator || self.around.difficulty == PEACEFUL)
    }
}

fn anger_target_of(entity: &Entity) -> Option<u128> {
    match &state(entity)?.kind {
        MobKind::Fauna(Fauna::Wolf(wolf)) => wolf.anger.target,
        MobKind::Fauna(Fauna::Bee(bee)) => bee.anger.target,
        MobKind::Golem(Golem::Iron(iron)) => iron.anger.target,
        MobKind::Fauna(Fauna::PolarBear(bear)) => bear.anger.target,
        MobKind::Hostile(Hostile::Enderman(enderman)) => enderman.anger.target,
        MobKind::Zombie(zombie) => zombie.piglin.as_deref().and_then(|piglin| piglin.anger.target),
        MobKind::Fnf(fnf) => fnf.mauler().and_then(|mauler| mauler.anger.target),
        MobKind::Aether(aether) => aether.anger().and_then(|anger| anger.target),
        _ => None,
    }
}

pub fn update_persistent_anger(entity: &mut Entity, around: &Temperament) {
    let Some(clock) = anger_clock(entity) else {
        return;
    };
    update_anger(&mut EntityAnger { entity, around, clock }, true);
}
