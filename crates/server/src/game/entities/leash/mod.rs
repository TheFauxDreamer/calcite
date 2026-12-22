mod holder;
mod spring;
mod tick;

use calcite_nbt::{Compound, Tag};

use super::entity::{Behavior, Entity};
use super::mob::uuid_of;

pub use holder::{Holder, alive, known_movement};
pub use tick::{Around, Reach, Unleashed, tick_held};

pub const SNAP_DISTANCE: f64 = 12.0;
pub const ELASTIC_DISTANCE: f64 = 6.0;
pub const AREA: f64 = 32.0;
const SAVED_KEY: &str = "leash";
const UUID_KEY: &str = "UUID";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Uuid(u128),
    Knot([i32; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tether {
    Held { id: i32, anchor: Anchor },
    Delayed(Anchor),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leash {
    pub tether: Tether,
    pub angular_momentum: f64,
}

impl Leash {
    pub fn held(id: i32, anchor: Anchor) -> Leash {
        Leash { tether: Tether::Held { id, anchor }, angular_momentum: 0.0 }
    }

    pub fn holder(&self) -> Option<i32> {
        match self.tether {
            Tether::Held { id, .. } => Some(id),
            Tether::Delayed(_) => None,
        }
    }

    pub fn delayed(&self) -> Option<Anchor> {
        match self.tether {
            Tether::Delayed(anchor) => Some(anchor),
            Tether::Held { .. } => None,
        }
    }

    pub fn hold(&mut self, id: i32, anchor: Anchor) {
        self.tether = Tether::Held { id, anchor };
    }

    pub fn leashed_to(&self, id: i32) -> bool {
        self.holder() == Some(id)
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        let anchor = match self.tether {
            Tether::Held { anchor, .. } | Tether::Delayed(anchor) => anchor,
        };
        let tag = match anchor {
            Anchor::Uuid(uuid) => {
                let mut compound = Compound::new();
                compound.insert(UUID_KEY.to_owned(), Tag::from_uuid(uuid));
                Tag::Compound(compound)
            }
            Anchor::Knot(pos) => Tag::IntArray(pos.to_vec()),
        };
        put(SAVED_KEY, tag);
    }

    pub fn load(tag: &Compound) -> Option<Leash> {
        let anchor = match tag.get(SAVED_KEY)? {
            Tag::Compound(compound) => Anchor::Uuid(uuid_of(compound.get(UUID_KEY))?),
            Tag::IntArray(pos) => match pos[..] {
                [x, y, z] => Anchor::Knot([x, y, z]),
                _ => return None,
            },
            _ => return None,
        };
        Some(Leash { tether: Tether::Delayed(anchor), angular_momentum: 0.0 })
    }
}

pub fn leashed_to(entity: &Entity, holder: i32) -> bool {
    entity.leash.is_some_and(|leash| leash.leashed_to(holder))
}

pub fn drop_leash(entity: &mut Entity, packet: bool, lead: bool) -> Option<Unleashed> {
    let holder = entity.leash?.holder()?;
    entity.leash = None;
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.home = None;
    }
    Some(Unleashed { holder, lead_at: lead.then_some(entity.body.position), packet })
}

pub fn attach(entity: &mut Entity, holder: i32, anchor: Anchor) -> Option<i32> {
    let previous = entity.leash.and_then(|leash| leash.holder());
    match entity.leash.as_mut() {
        Some(leash) => leash.hold(holder, anchor),
        None => entity.leash = Some(Leash::held(holder, anchor)),
    }
    previous.filter(|previous| *previous != holder)
}

pub fn can_be_leashed(entity: &Entity, store: &super::Entities, game_time: i64) -> bool {
    match &entity.behavior {
        Behavior::Mob(mob) => {
            mob.can_be_leashed()
                && super::mob::equine::can_be_leashed(entity, store)
                && super::mob::nautilus::can_be_leashed(entity, store)
                && !super::mob::fauna::refuses_leash(entity, game_time)
                && !super::mob::friendsandfoes::tuff_golem::refuses_leash(entity)
        }
        Behavior::Boat(_) => true,
        _ => false,
    }
}

pub fn within_snap(entity: &Entity, holder_center: [f64; 3]) -> bool {
    let center = entity.bounding_box().center();
    let distance = (0..3).map(|axis| (holder_center[axis] - center[axis]) * (holder_center[axis] - center[axis])).sum::<f64>().sqrt();
    distance <= snap_distance(entity)
}

pub fn snap_distance(entity: &Entity) -> f64 {
    if long_leashed(entity) { super::mob::HAPPY_GHAST_LEASH_SNAP } else { SNAP_DISTANCE }
}

pub fn elastic_distance(entity: &Entity) -> f64 {
    if long_leashed(entity) { super::mob::HAPPY_GHAST_LEASH_ELASTIC } else { ELASTIC_DISTANCE }
}

fn long_leashed(entity: &Entity) -> bool {
    super::mob::is_happy_ghast(entity) || super::mob::nether::is_ghast(entity)
}

pub fn supports_quad(entity: &Entity) -> bool {
    super::boat::state(entity).is_some() || super::mob::is_sniffer(entity) || super::mob::equine::equine(entity).is_some_and(|equine| !equine.breed.llama())
}

pub fn holds_quad(entity: &Entity) -> bool {
    super::mob::is_happy_ghast(entity) || super::mob::nether::is_ghast(entity)
}
