use std::sync::Arc;

use calcite_nbt::Tag;

use super::combat::Culprit;

#[derive(Clone)]
pub struct Attacker {
    pub uuid: u128,
    pub kind: usize,
    pub player: bool,
    pub plainly_named: bool,
    pub name: Arc<Tag>,
    pub held_name: Option<Arc<Tag>>,
}

#[derive(Default)]
pub struct Attackers {
    pub mob: Option<(Attacker, bool)>,
    pub player: Option<Attacker>,
    pub tracked: Vec<Attacker>,
}

impl From<&Culprit> for Attacker {
    fn from(culprit: &Culprit) -> Attacker {
        Attacker {
            uuid: culprit.uuid,
            kind: culprit.kind,
            player: culprit.player,
            plainly_named: false,
            name: Arc::new(culprit.name.clone()),
            held_name: culprit.held_name.clone().map(Arc::new),
        }
    }
}

impl Attacker {
    fn has_same_names(&self, other: &Attacker) -> bool {
        let same_held = match (&self.held_name, &other.held_name) {
            (None, None) => true,
            (Some(held), Some(other)) => Arc::ptr_eq(held, other),
            _ => false,
        };
        same_held && self.uuid == other.uuid && Arc::ptr_eq(&self.name, &other.name)
    }
}

impl Attackers {
    pub fn is_empty(&self) -> bool {
        self.mob.is_none() && self.player.is_none() && self.tracked.is_empty()
    }

    pub fn plainly_named(&self, uuid: u128) -> Option<&Attacker> {
        let blamed = self.mob.iter().map(|(mob, _)| mob).chain(&self.player);
        blamed.chain(&self.tracked).find(|attacker| attacker.plainly_named && attacker.uuid == uuid)
    }

    pub fn tracks_same_names(&self, other: &Attackers) -> bool {
        self.tracked.len() == other.tracked.len() && self.tracked.iter().zip(&other.tracked).all(|(tracked, other)| tracked.has_same_names(other))
    }
}
