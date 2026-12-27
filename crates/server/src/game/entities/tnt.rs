use calcite_math::JavaFloat;
use calcite_data::game_rule_ids::TNT_EXPLODES;
use calcite_data::{Block, BlockState};
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;

use super::data::{SILENT, SynchedData};
use super::entity::{Behavior, Entity};
use super::load_codecs::uuid;
use super::states::{block_state, encode_state};
use crate::game::value_input::Input;
use super::tick::Effect;
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::body::Place;
use crate::modded::aircraft::config::config;
use crate::world::World;
use crate::world::explosion::Calculator;
use crate::world::tnt::{DEFAULT_FUSE, Primed};

const FUSE: u8 = 8;
const BLOCK_STATE: u8 = 9;
const GRAVITY: f64 = 0.04;
const AIR_DRAG: f32 = 0.98;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const LANDING_DAMPING: [f64; 3] = [0.7, -0.5, 0.7];
const DEFAULT_POWER: f32 = 4.0;
const MAX_POWER: f32 = 128.0;
const TNT: &str = "minecraft:tnt";
/// Immersive Aircraft's, from a bomb bay.
pub const TINY_TNT: &str = "immersive_aircraft:tiny_tnt";
const TINY_AIR_DRAG: f64 = 0.98;
const TINY_LANDED_FUSE: i32 = 5;
/// The Aether's `TntPresent`, a primed TNT with a small blast and no block to show.
pub const TNT_PRESENT: &str = "aether:tnt_present";
const PRESENT_FUSE: i32 = 10;
const PRESENT_POWER: f32 = 1.0;
const PRESENT_PUSH: f64 = 0.02;
const PRESENT_LIFT: f64 = 0.2;
const CENTER_HEIGHT: f64 = 0.0625;

pub struct TntState {
    explosion_power: f32,
    owner: Option<u128>,
    requires_precise_position: bool,
    used_portal: bool,
    tiny: bool,
    present: bool,
}

impl TntState {
    pub fn new() -> (TntState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::Int(DEFAULT_FUSE));
        data.define(EntityValue::BlockState(i32::from(tnt().id())));
        let state = TntState {
            explosion_power: DEFAULT_POWER,
            owner: None,
            requires_precise_position: false,
            used_portal: false,
            tiny: false,
            present: false,
        };
        (state, data)
    }

    pub fn tiny() -> (TntState, SynchedData) {
        let (state, data) = TntState::new();
        (TntState { tiny: true, ..state }, data)
    }

    pub fn present() -> (TntState, SynchedData) {
        let mut data = SynchedData::base();
        data.define(EntityValue::Int(DEFAULT_FUSE));
        let state = TntState { explosion_power: PRESENT_POWER, owner: None, requires_precise_position: false, used_portal: false, tiny: false, present: true };
        (state, data)
    }

    pub fn is_present(&self) -> bool {
        self.present
    }


    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) {
        if self.present {
            let fuse = i32::from(input.short_or("Fuse", data.int(FUSE) as i16));
            data.set(FUSE, EntityValue::Int(fuse));
            return;
        }
        let fuse = i32::from(input.short_or("fuse", DEFAULT_FUSE as i16));
        data.set(FUSE, EntityValue::Int(fuse));
        let state = input.read("block_state", block_state).unwrap_or_else(tnt);
        data.set(BLOCK_STATE, EntityValue::BlockState(i32::from(state.id())));
        self.explosion_power = input.float_or("explosion_power", DEFAULT_POWER).java_clamp(0.0, MAX_POWER);
        self.owner = input.read("owner", uuid);
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if self.present {
            put("Fuse", Tag::Short(data.int(FUSE) as i16));
            return;
        }
        put("fuse", Tag::Short(data.int(FUSE) as i16));
        let state = match data.get(BLOCK_STATE) {
            EntityValue::BlockState(id) => BlockState::from_id(*id as u16).unwrap_or_else(tnt),
            _ => tnt(),
        };
        put("block_state", encode_state(state));
        if self.explosion_power != DEFAULT_POWER {
            put("explosion_power", Tag::Float(self.explosion_power));
        }
        if let Some(owner) = self.owner {
            put("owner", Tag::from_uuid(owner));
        }
    }

    pub fn owner(&self) -> Option<u128> {
        self.owner
    }

    pub fn requires_precise_position(&self) -> bool {
        self.requires_precise_position
    }
}

/// `new TntPresent`, on the short fuse a treasure chest's comes with.
pub fn prime_present(entity: &mut Entity, position: [f64; 3], turn: f64) {
    entity.body.position = position;
    let angle = turn * f64::from(std::f32::consts::TAU);
    entity.body.delta = [-calcite_math::sin(angle) * PRESENT_PUSH, PRESENT_LIFT, -calcite_math::cos(angle) * PRESENT_PUSH];
    entity.data.set(FUSE, EntityValue::Int(PRESENT_FUSE));
}

pub fn note_teleport(entity: &mut Entity) {
    if let Behavior::Tnt(tnt) = &mut entity.behavior {
        tnt.used_portal = true;
    }
}

pub fn prime(entity: &mut Entity, primed: &Primed) {
    entity.body.position = primed.position;
    entity.body.delta = primed.delta;
    entity.data.set(FUSE, EntityValue::Int(primed.fuse));
    state(entity).owner = primed.owner;
}

fn explosion(entity: &Entity) -> Explosion {
    let Behavior::Tnt(tnt) = &entity.behavior else {
        unreachable!("only primed tnt explodes as tnt");
    };
    let [x, y, z] = entity.body.position;
    let height = f64::from(entity.size().height);
    Explosion {
        center: [x, y + height * CENTER_HEIGHT, z],
        radius: tnt.explosion_power,
        fire: false,
        interaction: Interaction::Tnt,
        calculator: if tnt.used_portal { Calculator::UsedPortal } else { Calculator::Default },
        source: Some(Source::of(entity)),
        owner: tnt.owner,
        damage: None,
        silent: entity.data.boolean(SILENT),
        wind: None,
        shaped: None,
    }
}

fn tnt() -> BlockState {
    Block::from_name(TNT).expect("vanilla has tnt").default_state()
}

fn state(entity: &mut Entity) -> &mut TntState {
    match &mut entity.behavior {
        Behavior::Tnt(tnt) => tnt,
        _ => unreachable!("only primed tnt ticks as tnt"),
    }
}

pub fn tick(entity: &mut Entity, world: &mut World, level: usize) -> Vec<Effect> {
    if state(entity).tiny {
        return tick_tiny(entity, world, level);
    }
    let mut effects = Vec::new();
    let present = state(entity).present;
    if !present {
        entity.handle_portal(world, level, &mut effects);
    }
    let old_position = entity.body.position;
    entity.apply_gravity(entity.gravity(GRAVITY));
    let size = entity.size();
    let physique = physique(entity);
    let delta = entity.body.delta;
    entity.body.move_by(&Place { world, level, size }, &physique, delta);
    if !present {
        entity.apply_block_effects(world, level, old_position, &mut effects);
    }
    entity.body.delta = entity.body.delta.map(|value| value * f64::from(AIR_DRAG));
    if entity.body.on_ground {
        entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * LANDING_DAMPING[axis]);
    }
    let fuse = entity.data.int(FUSE) - 1;
    entity.data.set(FUSE, EntityValue::Int(fuse));
    if fuse <= 0 {
        effects.push(Effect::Discard);
        if present || world.rules.boolean(TNT_EXPLODES) {
            effects.push(Effect::Explode(Box::new(explosion(entity))));
        }
    } else {
        entity.update_fluid_interaction(&world.levels[level], &mut effects);
    }
    let [vertical, horizontal] = entity.body.collisions();
    state(entity).requires_precise_position = !present && (horizontal || vertical);
    effects
}

/// `TinyTNT.tick`, which knows no portals, block effects or explosion rule.
fn tick_tiny(entity: &mut Entity, world: &World, level: usize) -> Vec<Effect> {
    let mut effects = Vec::new();
    entity.apply_gravity(entity.gravity(GRAVITY));
    let (size, physique, delta) = (entity.size(), physique(entity), entity.body.delta);
    entity.body.move_by(&Place { world, level, size }, &physique, delta);
    entity.body.delta = entity.body.delta.map(|value| value * TINY_AIR_DRAG);
    let landed = entity.body.on_ground;
    if landed {
        entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * LANDING_DAMPING[axis]);
    }
    let fuse = entity.data.int(FUSE) - if landed { TINY_LANDED_FUSE } else { 1 };
    entity.data.set(FUSE, EntityValue::Int(fuse));
    if fuse <= 0 {
        effects.push(Effect::Discard);
        let interaction = if config().weapons_are_destructive { Interaction::Tnt } else { Interaction::Inert };
        effects.push(Effect::Explode(Box::new(Explosion { radius: DEFAULT_POWER, calculator: Calculator::Default, interaction, ..explosion(entity) })));
    } else {
        entity.update_fluid_interaction(&world.levels[level], &mut effects);
    }
    effects
}

pub fn physique(entity: &Entity) -> crate::game::play::body::Physique {
    super::landing::inert_physique(entity, GRAVITY, MOVEMENT_OFFSET)
}
