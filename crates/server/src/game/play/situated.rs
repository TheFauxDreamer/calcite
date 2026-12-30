use crate::outbox::Outbox;
use calcite_data::game_rule_ids::{ELYTRA_MOVEMENT_CHECK, PLAYER_MOVEMENT_CHECK};

use super::PlayListener;
use super::body::{Physique, Place};
use super::movement::{Movement, Situation};
use crate::game::Shared;
use crate::log::Journal;
use crate::physics::Dimensions;
use crate::world::World;

#[derive(Clone, Copy)]
struct Conditions {
    level: usize,
    size: Dimensions,
    physique: Physique,
    game_mode: u8,
    sleeping: bool,
    impulse_grace: bool,
    first_tick: bool,
    may_fly: bool,
    allow_flight: bool,
    movement_check: bool,
    elytra_movement_check: bool,
    runs_normally: bool,
    passenger: bool,
    dying: bool,
    spinning: bool,
}

impl Conditions {
    fn situation<'a>(self, world: &'a World, name: &'a str, commands: &'a Outbox, journal: &'a Journal) -> Situation<'a> {
        Situation {
            place: Place { world, level: self.level, size: self.size },
            physique: self.physique,
            game_mode: self.game_mode,
            sleeping: self.sleeping,
            impulse_grace: self.impulse_grace,
            first_tick: self.first_tick,
            may_fly: self.may_fly,
            allow_flight: self.allow_flight,
            movement_check: self.movement_check,
            elytra_movement_check: self.elytra_movement_check,
            runs_normally: self.runs_normally,
            passenger: self.passenger,
            dying: self.dying,
            spinning: self.spinning,
            name,
            commands,
            journal,
        }
    }
}

impl PlayListener {
    fn conditions(&self, shared: &Shared) -> Conditions {
        Conditions {
            level: self.level,
            size: self.dimensions(shared),
            physique: self.physique(shared),
            game_mode: self.game_mode,
            sleeping: self.is_sleeping(),
            impulse_grace: self.in_impulse_grace(),
            first_tick: self.in_first_tick(),
            may_fly: self.abilities.may_fly(),
            allow_flight: shared.properties.allow_flight,
            movement_check: !shared.players.is_owner(self.profile.id) && shared.world.rules.boolean(PLAYER_MOVEMENT_CHECK),
            elytra_movement_check: shared.world.rules.boolean(ELYTRA_MOVEMENT_CHECK),
            runs_normally: shared.tick_rate.runs_normally(),
            passenger: self.vehicle.is_some(),
            dying: self.dead_or_dying(),
            spinning: self.entity_data.spin_attack(),
        }
    }

    pub(super) fn situated<R>(
        &mut self,
        shared: &Shared,
        commands: &Outbox,
        act: impl FnOnce(&mut Movement, &Situation) -> R,
    ) -> R {
        let conditions = self.conditions(shared);
        let journal = Journal::default();
        let result = act(&mut self.movement, &conditions.situation(&shared.world, &self.profile.name, commands, &journal));
        journal.flush();
        result
    }

    pub(super) fn situated_loading<R>(
        &mut self,
        shared: &mut Shared,
        commands: &Outbox,
        act: impl Fn(&mut Movement, &Situation) -> R,
    ) -> R {
        let conditions = self.conditions(shared);
        let memos = self.movement.body.lend_memos();
        let before = self.movement.clone();
        self.movement.body.return_memos(memos);
        let (name, movement) = (&self.profile.name, &mut self.movement);
        let mut retries = false;
        let (result, journal, outbox) = shared.world.reading_loaded(conditions.level, |world| {
            if std::mem::replace(&mut retries, true) {
                movement.clone_from(&before);
            }
            let journal = Journal::default();
            let sender = Outbox::new();
            let result = act(movement, &conditions.situation(world, name, &sender, &journal));
            (result, journal, sender)
        });
        journal.flush();
        for command in outbox.take() {
            let _ = commands.send(command);
        }
        result
    }
}
