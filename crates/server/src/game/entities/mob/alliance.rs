use calcite_ai::PlayerGlimpse;
use calcite_ai::brain::keys::LIKED_PLAYER;
use calcite_data::entity_is;

use super::hostile::Hostile;
use super::raider::{illager_friend, is_evoker, is_illager, raider};
use super::state;
use super::view::MobCtx;
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::world::loot_world::ScoreMirror;

const TAMABLE: &str = "TamableAnimal";
const OWNER_CHAIN: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stance {
    pub uuid: u128,
    pub team: Option<String>,
    pub player: bool,
    pub owner: Option<u128>,
    pub liked: Option<u128>,
    pub illager: bool,
    pub evoker: bool,
    pub illager_friend: bool,
    pub vex_owner: Option<u128>,
    pub kind: usize,
}

impl Stance {
    pub fn of_player(uuid: u128, teams: &ScoreMirror) -> Stance {
        Stance { uuid, team: teams.entity_team(uuid), player: true, kind: crate::game::entities::player_kind(), ..Stance::default() }
    }

    pub fn of_entity(entity: &Entity, team: Option<String>) -> Stance {
        let raider = state(entity).and_then(raider);
        Stance {
            uuid: entity.uuid,
            team,
            player: false,
            owner: crate::game::entities::tame_owner(entity),
            liked: super::allay::liked_player(entity),
            illager: raider.is_some_and(is_illager),
            evoker: raider.is_some_and(is_evoker),
            illager_friend: illager_friend(entity.kind),
            vex_owner: super::hostile::vex_owner(entity),
            kind: entity.kind,
        }
    }

    pub fn among(uuid: u128, store: &Entities, players: &[PlayerGlimpse], teams: &ScoreMirror) -> Option<Stance> {
        if players.iter().any(|player| player.uuid == uuid) {
            return Some(Stance::of_player(uuid, teams));
        }
        store.entity_with_uuid(uuid).and_then(|id| store.get(id)).map(|entity| Stance::of_entity(entity, crate::game::entities::mirrored_team(entity, store, teams)))
    }
}

pub fn allied(one: &Stance, other: &Stance, find: &dyn Fn(u128) -> Option<Stance>) -> bool {
    one.uuid == other.uuid || considers_ally(one, other, find, OWNER_CHAIN) || considers_ally(other, one, find, OWNER_CHAIN)
}

fn team(who: &Stance, find: &dyn Fn(u128) -> Option<Stance>) -> Option<String> {
    if who.team.is_some() {
        return who.team.clone();
    }
    let mut owner = who.owner.and_then(find)?;
    for _ in 0..OWNER_CHAIN {
        let Some(next) = owner.owner else {
            return owner.team;
        };
        owner = find(next)?;
    }
    None
}

fn illager_considers(who: &Stance, other: &Stance, find: &dyn Fn(u128) -> Option<Stance>) -> bool {
    let (mine, theirs) = (team(who, find), team(other, find));
    let shares_team = mine.is_some() && mine == theirs;
    shares_team || who.illager && other.illager_friend && mine.is_none() && theirs.is_none()
}

fn considers_ally(who: &Stance, other: &Stance, find: &dyn Fn(u128) -> Option<Stance>, chain: usize) -> bool {
    if chain > 0
        && let Some(owner) = who.owner.and_then(find)
    {
        return owner.uuid == other.uuid || considers_ally(&owner, other, find, chain - 1);
    }
    if other.player && who.liked == Some(other.uuid) {
        return true;
    }
    if illager_considers(who, other, find) {
        return true;
    }
    if super::friendsandfoes::wildfire::allied(who.kind, other.kind, team(who, find).is_none() && team(other, find).is_none()) {
        return true;
    }
    who.evoker && other.vex_owner.and_then(find).is_some_and(|root| root.uuid == who.uuid || illager_considers(who, &root, find))
}

impl MobCtx<'_> {
    fn stance(&self) -> Stance {
        let raider = self.raider.as_deref();
        let owner = if entity_is(self.kind, TAMABLE) && self.pending_tame() { super::fauna::pet_owner(self.data) } else { None };
        Stance {
            uuid: self.uuid,
            team: crate::game::entities::mirrored_team_of(self.uuid, owner, self.store, &self.me.world.loot.scores),
            player: false,
            owner,
            liked: self.mind.as_deref().and_then(|mind| mind.memories.get_copy(LIKED_PLAYER)),
            illager: raider.is_some_and(is_illager),
            evoker: raider.is_some_and(is_evoker),
            illager_friend: illager_friend(self.kind),
            vex_owner: match self.hostile.as_deref() {
                Some(Hostile::Vex(vex)) => vex.owner,
                _ => None,
            },
            kind: self.kind,
        }
    }

    pub(super) fn allied_with(&self, target: i32) -> bool {
        self.uuid_of(target).is_some_and(|uuid| self.allied_uuids(self.uuid, uuid))
    }

    pub(super) fn on_same_team(&self, target: i32) -> bool {
        let me = self.stance();
        let find = |uuid: u128| self.stance_of(&me, uuid);
        let Some(mine) = team(&me, &find) else {
            return false;
        };
        self.uuid_of(target).and_then(find).and_then(|other| team(&other, &find)).is_some_and(|theirs| theirs == mine)
    }

    pub(super) fn allied_ids(&self, one: i32, other: i32) -> bool {
        match (self.uuid_of(one), self.uuid_of(other)) {
            (Some(one), Some(other)) => self.allied_uuids(one, other),
            _ => false,
        }
    }

    fn allied_uuids(&self, one: u128, other: u128) -> bool {
        let me = self.stance();
        let find = |uuid: u128| self.stance_of(&me, uuid);
        match (find(one), find(other)) {
            (Some(one), Some(other)) => allied(&one, &other, &find),
            _ => false,
        }
    }

    fn stance_of(&self, me: &Stance, uuid: u128) -> Option<Stance> {
        if uuid == me.uuid { Some(me.clone()) } else { Stance::among(uuid, self.store, self.players, &self.me.world.loot.scores) }
    }
}
