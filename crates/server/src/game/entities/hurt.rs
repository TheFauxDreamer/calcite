use calcite_data::damage_tags::{BYPASSES_INVULNERABILITY, IS_FIRE};

use super::entity::{Behavior, Entity};
use super::tick::Effect;
use crate::game::play::DamageSource;

impl Entity {
    pub(in crate::game) fn invulnerable_to_base(&self, source: &DamageSource) -> bool {
        let invulnerable = self.invulnerable || self.invulnerable_time > 0;
        self.removed
            || invulnerable && !source.is(BYPASSES_INVULNERABILITY) && !source.is_creative_player()
            || source.is(IS_FIRE) && self.fire_immune()
    }

    pub fn hurt_object(&mut self, source: &DamageSource, amount: f32) -> bool {
        let invulnerable = self.invulnerable_to_base(source);
        match &mut self.behavior {
            Behavior::Item(_) | Behavior::Orb(_) if invulnerable => false,
            Behavior::Item(item) if !item.stack.can_be_hurt_by(source.kind as u32) => false,
            Behavior::Item(item) => {
                self.sync_velocity = true;
                item.health = (item.health as f32 - amount) as i32;
                if item.health <= 0 {
                    item.spilled = item.stack.take_destroyed_contents();
                    self.removed = true;
                }
                true
            }
            Behavior::Orb(orb) => {
                self.sync_velocity = true;
                orb.health = (orb.health as f32 - amount) as i32;
                if orb.health <= 0 {
                    self.removed = true;
                }
                true
            }
            Behavior::Tnt(tnt) if tnt.is_present() => {
                if !invulnerable {
                    self.sync_velocity = true;
                }
                false
            }
            Behavior::Falling(_) => {
                if !invulnerable {
                    self.sync_velocity = true;
                }
                false
            }
            Behavior::Hook(_) | Behavior::Arrow(_) => {
                if !invulnerable {
                    self.sync_velocity = true;
                }
                false
            }
            Behavior::Projectile(projectile) => {
                if !invulnerable && !projectile.throwable.accelerates() {
                    self.sync_velocity = true;
                }
                false
            }
            Behavior::Crystal => super::crystal::hurt(self, source, invulnerable),
            Behavior::Tnt(_) | Behavior::Mob(_) | Behavior::Cloud(_) | Behavior::Lightning(_) | Behavior::Knot(_) | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Aircraft(_) | Behavior::Eye(_) | Behavior::Cushion(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_) | Behavior::Fnf(_) | Behavior::Chair | Behavior::Seat => false,
            Behavior::Aether(_) => {
                if !invulnerable {
                    self.sync_velocity = true;
                }
                false
            }
        }
    }

    pub fn hurt_object_noting(&mut self, source: &DamageSource, amount: f32, effects: &mut Vec<Effect>) -> bool {
        let hurt = self.hurt_object(source, amount);
        if hurt && matches!(self.behavior, Behavior::Item(_)) {
            effects.push(super::attributed_event(self, super::ENTITY_DAMAGE, source));
        }
        hurt
    }

    pub fn push(&mut self, impulse: [f64; 3]) {
        let unpushable = match &self.behavior {
            Behavior::Projectile(projectile) => projectile.throwable.wind_charge(),
            Behavior::Arrow(_) => super::arrow::in_ground(&self.data),
            Behavior::Mob(_) => super::mob::creaking_frozen(self) || super::mob::aether::rooted(self),
            _ => false,
        };
        if !unpushable {
            self.body.push(impulse);
        }
    }
}
