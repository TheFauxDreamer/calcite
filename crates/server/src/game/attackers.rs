use calcite_items::ItemStack;

use super::Game;
use super::entities::mob;
use super::play::{Attacker, Attackers, Culprit};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn refresh_attackers(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let (last, credited, tracked) = (player.last_attacker(), player.last_player_attacker(), player.tracked_attackers());
        if last.is_none() && credited.is_none() && tracked.is_empty() && player.attackers().is_empty() {
            return;
        }
        self.peers.deal();
        let Some(player) = self.player(id) else {
            return;
        };
        let known = player.attackers();
        let found = Attackers {
            mob: last.and_then(|uuid| self.attacker(uuid, known)),
            player: credited.and_then(|uuid| self.attacker(uuid, known)).map(|(attacker, _)| attacker).filter(|attacker| attacker.player),
            tracked: tracked.into_iter().filter_map(|uuid| self.attacker(uuid, known)).map(|(attacker, _)| attacker).collect(),
        };
        if let Some(player) = self.player_mut(id) {
            player.set_attackers(found);
        }
    }

    fn attacker(&self, uuid: u128, known: &Attackers) -> Option<(Attacker, bool)> {
        let teamless = self.scoreboard.team_count() == 0;
        if !self.peers.lack_player(uuid)
            && let Some((_, player)) = self.in_game().find(|(_, player)| player.uuid() == uuid && !player.is_removed()) {
            let plain = teamless && !names_its_holder(player.main_hand());
            let attacker = reused(known, uuid, plain).unwrap_or_else(|| named(&player.culprit(&self.scoreboard), plain));
            return Some((attacker, player.is_alive()));
        }
        self.entities.iter().enumerate().find_map(|(level, store)| {
            let id = store.entity_with_uuid(uuid)?;
            let entity = store.get(id)?;
            let alive = mob::state(entity).is_none_or(|_| mob::health(&entity.data) > 0.0);
            let plain = teamless && entity.is_named_after_its_type() && !names_its_holder(mob::main_hand(entity));
            let attacker = match reused(known, uuid, plain) {
                Some(attacker) => attacker,
                None => named(&self.mob_culprit(level, id)?, plain),
            };
            Some((attacker, alive))
        })
    }

    pub(super) fn found_attacker(&self, uuid: u128) -> Option<Attacker> {
        self.attacker(uuid, &Attackers::default()).map(|(attacker, _)| attacker)
    }
}

fn names_its_holder(held: Option<&ItemStack>) -> bool {
    held.is_some_and(|stack| !stack.is_empty() && stack.has_custom_name())
}

fn reused(known: &Attackers, uuid: u128, plain: bool) -> Option<Attacker> {
    if plain { known.plainly_named(uuid).cloned() } else { None }
}

fn named(culprit: &Culprit, plain: bool) -> Attacker {
    Attacker { plainly_named: plain, ..Attacker::from(culprit) }
}
