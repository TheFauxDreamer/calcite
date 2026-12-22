//! Friends & Foes' moobloom (`MoobloomEntity`): an `AbstractCow` wearing one of the moobloom variants' flowers.
//!
//! - **Variant:** a string in the entity data, chosen on spawn from the variants whose biome tag holds the biome, or
//!   any of them, and kept by name. Feeding it another variant's flower turns it into that variant.
//! - **Bowl:** suspicious stew with the effects of its flower.
//! - **Shears:** F&F's own `transformToCow`, which copies less than vanilla's conversion, and five of its flowers.
//! - **Flowers:** an adult on grass now and then plants its flower where it stands.

use std::sync::LazyLock;

use calcite_data::{Block, BlockState, WillDestroyRule, data_serializers, entity_data_layout, entity_type_id, tags};
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::Animal;
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is, sheared_by, stack_of};
use super::super::offspring::Inherit;
use crate::game::entities::data::{CUSTOM_NAME, CUSTOM_NAME_VISIBLE, SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::{Effect, Heard};
use crate::game::play::body::Footstep;
use crate::game::sounds::{NEUTRAL, PLAYERS, sound_id};
use crate::modded::friendsandfoes::config::config;
use crate::modded::friendsandfoes::moobloom_variants::{Variant, default_variant, variants};

pub const MOOBLOOM: &str = "friendsandfoes:moobloom";
pub const COW: &str = "minecraft:cow";
const VARIANT_KEY: &str = "Variant";
const FLOWER_KEY: &str = "Flower";
const VARIANT_OWNER: &str = "MoobloomEntity";
const VARIANT_FIELD: &str = "VARIANT";
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const BOWL: &str = "minecraft:bowl";
const SHEARS: &str = "minecraft:shears";
const SUSPICIOUS_STEW: &str = "minecraft:suspicious_stew";
const STEW_COMPONENT: &str = "minecraft:suspicious_stew_effects";
const MILK_SOUND: &str = "minecraft:entity.mooshroom.milk";
const SUSPICIOUS_MILK_SOUND: &str = "minecraft:entity.mooshroom.suspicious_milk";
const CONVERT_SOUND: &str = "friendsandfoes:entity.moobloom.convert";
pub const SHEAR_SOUND: &str = "friendsandfoes:entity.moobloom.shear";
/// `MoobloomEntity.mobInteract` plays its conversion and milking sounds at this volume.
const LOUD: f32 = 2.0;
const PITCH: f32 = 1.0;
pub const EXPLOSION: &str = "minecraft:explosion";
pub const HALF: f64 = 0.5;
/// `dropShearedItems`: five of the flower, each its own item.
pub const SHEARED_FLOWERS: usize = 5;
/// `aiStep`: the chance each tick that an adult plants its flower.
const PLANT_CHANCE: f32 = 1.6666666E-4;
const GRASS_BLOCK: &str = "minecraft:grass_block";
const BUTTERCUP: &str = "friendsandfoes:buttercup";
const DANDELION: &str = "minecraft:dandelion";
const SUNFLOWER: &str = "minecraft:sunflower";
/// `setBlockAndUpdate`.
const UPDATE_ALL: u32 = 3;

#[derive(Default)]
pub struct Moobloom {
    pub animal: Animal,
}

fn kind() -> Option<usize> {
    entity_type_id(MOOBLOOM)
}

/// The variant's place in the moobloom's entity data, found by name: the data ids are a modpack build's own.
fn variant_slot() -> u8 {
    static SLOT: LazyLock<u8> = LazyLock::new(|| {
        let kind = kind().expect("a moobloom exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == VARIANT_OWNER && slot.field == VARIANT_FIELD);
        position.expect("the moobloom has a variant in its entity data") as u8
    });
    *SLOT
}

/// `getVariant`: the variant the data names, or the buttercup if no variant has that name.
pub fn variant(data: &SynchedData) -> Variant {
    let name = match data.get(variant_slot()) {
        EntityValue::Text(_, name) => name.as_str(),
        _ => "",
    };
    by_name(name).unwrap_or_else(default_variant)
}

fn by_name(name: &str) -> Option<Variant> {
    variants().into_iter().find(|variant| variant.name == name)
}

fn set_variant(data: &mut SynchedData, variant: &Variant) {
    data.set(variant_slot(), EntityValue::Text(i32::from(data_serializers::STRING), variant.name.clone()));
}

fn flower_item(variant: &Variant) -> Option<u32> {
    let items = calcite_data::registry("minecraft:item")?;
    items.id_of(&variant.flower).map(|id| id as u32)
}

/// `Block.getName().toString()`: how F&F saves the flower, as the Java text of its translatable name.
fn flower_name(variant: &Variant) -> String {
    let (namespace, path) = variant.flower.split_once(':').unwrap_or(("minecraft", variant.flower.as_str()));
    format!("translation{{key='block.{namespace}.{}', args=[]}}", path.replace('/', "."))
}

impl Moobloom {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        let variant = variant(data);
        put(VARIANT_KEY, Tag::String(variant.name.clone()));
        put(FLOWER_KEY, Tag::String(flower_name(&variant)));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        let name = tag.string(VARIANT_KEY).map_or_else(|| variant(data).name, str::to_owned);
        set_variant(data, &by_name(&name).unwrap_or_else(default_variant));
    }
}

fn in_biome_tag(biome: u32, tag: &str) -> bool {
    tags().get(BIOME_REGISTRY, tag).is_some_and(|biomes| biomes.contains(&biome))
}

/// `finalizeSpawn`'s own part: a variant whose biome tag holds the biome, or else any variant, both drawn from the
/// level's random.
pub fn finalize_spawn(data: &mut SynchedData, biome: Option<u32>, random: &mut impl RandomSource) {
    let all = variants();
    let fitting: Vec<&Variant> = all.iter().filter(|variant| biome.is_some_and(|biome| in_biome_tag(biome, &variant.biomes))).collect();
    let chosen = if fitting.is_empty() {
        all[random.next_int_bounded(all.len() as i32) as usize].clone()
    } else {
        fitting[random.next_int_bounded(fitting.len() as i32) as usize].clone()
    };
    set_variant(data, &chosen);
}

/// `getBreedOffspring`: the calf takes this moobloom's variant, or its partner's.
pub fn pass_on(child: &mut SynchedData, mother: &SynchedData, father: &SynchedData, inherit: Inherit) {
    let parent = if inherit == Inherit::Father { father } else { mother };
    set_variant(child, &variant(parent));
}

fn sound(name: &str, volume: f32, position: [f64; 3]) -> Footstep {
    Footstep { sound: sound_id(name).into(), volume, pitch: PITCH, position }
}

/// `Entity.playSound`: heard from the moobloom, unless it is silent.
fn voiced(entity: &Entity, sound: Footstep) -> Vec<Effect> {
    if entity.data.boolean(SILENT) { Vec::new() } else { vec![Effect::Sound(sound, NEUTRAL)] }
}

/// `mobInteract`, before `AbstractCow`'s milking and `Animal`'s feeding.
pub fn interact(entity: &mut Entity, baby: bool, player: &Interactor) -> Option<Interacted> {
    let position = entity.body.position;
    let current = variant(&entity.data);
    let offered = (!player.held.is_empty()).then(|| variants().into_iter().find(|variant| flower_item(variant) == Some(player.held.item))).flatten();
    if let Some(offered) = offered.filter(|offered| *offered != current) {
        set_variant(&mut entity.data, &offered);
        return Some(Interacted {
            swing: Some(Swing::Predicted),
            held: Held::Consumed,
            effects: voiced(entity, sound(CONVERT_SOUND, LOUD, position)),
        });
    }
    if held_is(player.held, BOWL) && !baby {
        let effects = flower_item(&current).and_then(calcite_data::suspicious_effects);
        let mut stew = stack_of(SUSPICIOUS_STEW);
        let milk = match effects {
            Some(effects) => {
                let entries = effects.iter().map(|effect| Value::Record(vec![Value::Reference(effect.effect), Value::Int(effect.duration)])).collect();
                stew.set_component(STEW_COMPONENT, Value::List(entries));
                SUSPICIOUS_MILK_SOUND
            }
            None => MILK_SOUND,
        };
        return Some(Interacted {
            swing: Some(Swing::Predicted),
            held: Held::Filled { result: stew, limit_creative: false },
            effects: voiced(entity, sound(milk, LOUD, position)),
        });
    }
    if held_is(player.held, SHEARS) && !baby {
        let mut effects = shear_effects(entity, PLAYERS);
        effects.push(sheared_by(entity, player));
        return Some(Interacted { swing: Some(Swing::Predicted), held: Held::Worn, effects });
    }
    None
}

/// `shear`: the shearing sound from the moobloom, then `transformToCow` and `dropShearedItems`.
pub fn shear_effects(entity: &Entity, source: i32) -> Vec<Effect> {
    let [x, y, z] = entity.body.position;
    let height = f64::from(entity.size().height);
    let heard = Heard { sound: sound(SHEAR_SOUND, PITCH, entity.body.position), source, entity: true, except: None };
    let flower = flower_item(&variant(&entity.data)).map(|item| ItemStack::new(item, 1, Default::default()));
    let mut effects = vec![Effect::Heard(heard), Effect::ParticleAbove(EXPLOSION, height * HALF), Effect::MoobloomToCow];
    effects.extend(flower.into_iter().flat_map(|stack| std::iter::repeat_n(stack, SHEARED_FLOWERS)).map(|stack| Effect::Loose(stack, [x, y + height, z])));
    effects
}

/// The moobloom part of `aiStep`, after `Animal`'s: an adult on grass, with room where it stands, now and then plants
/// its flower there. It looks below where `(int)` casts of its position point, which round towards zero, but plants at
/// its block position.
pub fn ai_step(entity: &mut Entity, baby: bool, block: impl Fn([i32; 3]) -> BlockState) -> Vec<Effect> {
    if !config().enable_moobloom {
        return vec![Effect::Discard];
    }
    if baby || entity.random.next_float() > PLANT_CHANCE {
        return Vec::new();
    }
    let [x, y, z] = entity.body.position;
    let underneath = [x as i32, y as i32 - 1, z as i32];
    let here = entity.body.position.map(|value| value.floor() as i32);
    if block(underneath).block().name() != GRASS_BLOCK || !block(here).is_air() {
        return Vec::new();
    }
    let above = [here[0], here[1] + 1, here[2]];
    let all = variants();
    let flower = |name: &str| Block::from_name(name).map(Block::default_state);
    if all.len() == 1 {
        let chance = entity.random.next_int_between_inclusive(1, 100);
        return match chance {
            1..40 => flower(BUTTERCUP).map(|state| vec![Effect::SetBlock(here, state, UPDATE_ALL)]).unwrap_or_default(),
            40..80 => flower(DANDELION).map(|state| vec![Effect::SetBlock(here, state, UPDATE_ALL)]).unwrap_or_default(),
            _ => flower(SUNFLOWER).map(|state| double_plant(state, here, above)).unwrap_or_default(),
        };
    }
    let Some(state) = flower(&variant(&entity.data).flower) else {
        return Vec::new();
    };
    if state.block().will_destroy_rule() == WillDestroyRule::DoublePlant {
        double_plant(state, here, above)
    } else {
        vec![Effect::SetBlock(here, state, UPDATE_ALL)]
    }
}

/// The lower half where the moobloom stands, then the upper half above it.
fn double_plant(state: BlockState, here: [i32; 3], above: [i32; 3]) -> Vec<Effect> {
    let half = |value: &str| state.with_named("half", value).unwrap_or(state);
    vec![Effect::SetBlock(here, half("lower"), UPDATE_ALL), Effect::SetBlock(above, half("upper"), UPDATE_ALL)]
}

/// `transformToCow`'s cow: a plain cow, never finalized, given the moobloom's health, place and turn, name,
/// persistence and invulnerability.
pub fn cow_from(moobloom: &Entity, cow: &mut Entity) {
    cow.body.position = moobloom.body.position;
    cow.body.rotation = moobloom.body.rotation;
    cow.body.head = moobloom.body.head;
    if let (Behavior::Mob(from), Behavior::Mob(to)) = (&moobloom.behavior, &mut cow.behavior) {
        to.living.old_position = moobloom.body.position;
        to.living.y_rot_o = moobloom.body.rotation[0];
        to.living.x_rot_o = moobloom.body.rotation[1];
        to.living.y_body_rot = from.living.y_body_rot;
        to.living.y_body_rot_o = from.living.y_body_rot_o;
        to.living.y_head_rot_o = from.living.y_head_rot_o;
        super::super::living::set_health(&mut cow.data, &to.living, super::super::living::health(&moobloom.data));
        if from.persistence_required {
            to.persistence_required = true;
        }
    }
    if moobloom.custom_name.is_some() {
        cow.custom_name = moobloom.custom_name.clone();
        cow.name_settled = false;
        for slot in [CUSTOM_NAME, CUSTOM_NAME_VISIBLE] {
            cow.data.set(slot, moobloom.data.get(slot).clone());
        }
    }
    cow.invulnerable = moobloom.invulnerable;
}

impl crate::game::Game {
    /// `transformToCow`, after its particle: the moobloom is discarded, then a new cow, made from it, joins the level.
    pub(in crate::game) fn moobloom_to_cow(&mut self, level: usize, id: i32) {
        let Some(moobloom) = self.entities[level].take(id) else {
            return;
        };
        if moobloom.removed {
            self.entities[level].restore(moobloom);
            return;
        }
        let cow = entity_type_id(COW).and_then(|kind| crate::game::entities::create_entity(kind, self.shared.next_entity_id()));
        let cow = cow.map(|mut cow| {
            cow_from(&moobloom, &mut cow);
            cow
        });
        self.entities[level].restore(moobloom);
        self.discard_entity(level, id);
        if let Some(cow) = cow {
            self.spawn_entity(level, cow);
        }
    }
}
