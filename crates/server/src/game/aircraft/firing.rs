//! Firing an aircraft's weapons.

use calcite_data::entity_type_id;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use crate::game::Game;
use crate::game::enchanted::{item_scene, weapon_value};
use crate::game::enchanted_conditions::tool_checks;
use crate::game::entities::aircraft::{self, Fired, Shot};
use crate::game::entities::arrow::{ArrowKind, Pickup, set_pierce_level};
use crate::game::entities::{Behavior, Effect, Entity, TINY_TNT, create_entity, load_tree, projectile};
use crate::game::play::body::Footstep;
use crate::game::sounds::{NEUTRAL, sound_id};
use crate::game::text::Text;
use crate::messages::ConnectionId;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::messages::fire_response;
use crate::modded::aircraft::{Weapon, item_name};

const BULLET: &str = "immersive_aircraft:bullet";
const CANNON: &str = "immersive_aircraft:cannon";
const CROSSBOW_SHOOT: &str = "minecraft:item.crossbow.shoot";
const OUT_OF_AMMO: &str = "immersive_aircraft.out_of_ammo";
const BULLET_VELOCITY: f32 = 4.0;
const BULLET_INACCURACY: f32 = 1.0;
const ARROW_LIFT: f32 = 0.1;
const PIERCING: &str = "minecraft:projectile_piercing";
const DEFAULT_BOMB: &str = "minecraft:tnt";
const BOMB_FUSE: i32 = 80;
const SMOKE_SPEED: f32 = 0.25;

/// Who fires.
#[derive(Clone, Copy)]
struct Operator {
    id: i32,
    uuid: u128,
}

impl Game {
    pub(super) fn fire_aircraft(&mut self, origin: ConnectionId, (slot, index): (i32, i32), direction: [f32; 3]) {
        let Some((level, id)) = self.aircraft_of(origin, true).filter(|_| direction.iter().all(|axis| axis.is_finite())) else {
            return;
        };
        let Some((operator, creative)) = self.player(origin).map(|player| (Operator { id: player.entity_id(), uuid: player.uuid() }, player.is_creative())) else {
            return;
        };
        self.adopt_viewed_cargo(level, id);
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let Some(gun) = aircraft::gun(entity, operator.id, slot, index) else {
            return;
        };
        let fired = aircraft::fire(entity, gun, creative, direction);
        self.share_aircraft_cargo(level, id);
        match fired {
            Fired::Nothing => {}
            Fired::OutOfAmmo => self.overlay(origin, Text::translatable(OUT_OF_AMMO, Vec::new())),
            Fired::Shot(shot) => self.launch_from_aircraft((level, id), &shot, operator, direction),
        }
    }

    fn launch_from_aircraft(&mut self, (level, id): (usize, i32), shot: &Shot, operator: Operator, direction: [f32; 3]) {
        let projectile = match shot.weapon {
            Weapon::RotaryCannon => self.cannon_bullet(shot, operator, direction),
            Weapon::HeavyCrossbow => self.crossbow_bolt(level, shot, operator, direction),
            Weapon::BombBay => self.bomb(shot),
            Weapon::Telescope => None,
        };
        let Some(mut projectile) = projectile else {
            return;
        };
        projectile.body.delta = [0, 1, 2].map(|axis| projectile.body.delta[axis] + shot.speed[axis]);
        self.spawn_entity(level, projectile);
        let smoke = [0, 1, 2].map(|axis| direction[axis] * SMOKE_SPEED + shot.speed[axis] as f32);
        self.send_to_level(level, &fire_response(shot.position, smoke), |_| true);
        let Some(position) = self.entities[level].get(id).filter(|entity| !entity.silent()).map(|entity| entity.body.position) else {
            return;
        };
        let pitch = self.shared.world.levels[level].sound_seeds.borrow_mut().next_float() * 0.2 + 0.9;
        let sound = if shot.weapon == Weapon::RotaryCannon { CANNON } else { CROSSBOW_SHOOT };
        let step = Footstep { sound: sound_id(sound).into(), volume: 1.0, pitch, position };
        self.apply_entity_effects(level, id, position, vec![Effect::Sound(step, NEUTRAL)]);
    }

    fn cannon_bullet(&self, shot: &Shot, operator: Operator, direction: [f32; 3]) -> Option<Entity> {
        let mut bullet = create_entity(entity_type_id(BULLET)?, self.shared.next_entity_id())?;
        bullet.body.position = shot.position.map(f64::from);
        if let Behavior::Projectile(state) = &mut bullet.behavior {
            state.damage = config().rotary_cannon_damage;
            state.owner = Some(operator.uuid);
            state.owner_id = Some(operator.id);
        }
        projectile::shoot(&mut bullet, direction.map(f64::from), BULLET_VELOCITY, BULLET_INACCURACY);
        Some(bullet)
    }

    fn crossbow_bolt(&self, level: usize, shot: &Shot, operator: Operator, [x, y, z]: [f32; 3]) -> Option<Entity> {
        let mut arrow = create_entity(ArrowKind::Arrow.entity(), self.shared.next_entity_id())?;
        arrow.body.position = shot.position.map(f64::from);
        if let Behavior::Arrow(state) = &mut arrow.behavior {
            if let Some(ammo) = &shot.ammo {
                state.set_item(&mut arrow.data, ammo);
                state.pick_up_components(ammo);
            }
            // The mod forbids picking it up, and then giving it a player for an owner allows it again.
            state.pickup = Pickup::Disallowed;
            state.set_player_owner(operator.uuid, operator.id);
            state.weapon = Some(shot.stack.clone());
            let item = state.item.clone();
            let place = &self.shared.world.levels[level];
            let pierce = weapon_value(&shot.stack, PIERCING, &item_scene(item.item), &mut tool_checks(place, &item), 0.0) as i32;
            if pierce > 0 {
                set_pierce_level(&mut arrow.data, pierce as u8);
            }
        }
        projectile::shoot(&mut arrow, [x, y + ARROW_LIFT, z].map(f64::from), shot.velocity, 0.0);
        Some(arrow)
    }

    /// Whatever the config drops for the ammunition: tiny TNT, unless it says otherwise.
    fn bomb(&mut self, shot: &Shot) -> Option<Entity> {
        let ammo = shot.ammo.as_ref().map_or(DEFAULT_BOMB, |ammo| item_name(ammo.item));
        let name = config().bomb_bay_entity.get(ammo).map_or(TINY_TNT, String::as_str);
        let name = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
        let mut tag = Compound::new();
        tag.insert("id".to_owned(), Tag::String(name.clone()));
        tag.insert("Fuse".to_owned(), Tag::Int(BOMB_FUSE));
        let difficulty = self.shared.difficulty();
        let mut bomb = load_tree(entity_type_id(&name)?, &tag, None, &mut self.shared, difficulty)?.into_iter().next()?;
        bomb.body.position = shot.position.map(f64::from);
        bomb.body.delta = [0.0; 3];
        Some(bomb)
    }
}
