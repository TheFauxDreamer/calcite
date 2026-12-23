use calcite_data::data_serializers::HUMANOID_ARM;
use calcite_data::entity_data_ids::{
    AVATAR_DATA_PLAYER_MAIN_HAND, AVATAR_DATA_PLAYER_MODE_CUSTOMISATION, MANNEQUIN_DATA_DESCRIPTION, MANNEQUIN_DATA_IMMOVABLE,
    MANNEQUIN_DATA_PROFILE,
};
use calcite_items::{ItemStack, Stored, Value, decode_component, encode_component};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::MobKind;
use super::voice::{Voice, sound_id};
use crate::config::avatar_poses;
use crate::game::component::{self, Component, Contents, Decoding};
use crate::game::entities::data::{SynchedData, empty_profile, profile_component, profile_value};
use crate::game::entities::entity::{Behavior, Entity};
use crate::physics::Dimensions;

pub const MANNEQUIN: &str = "minecraft:mannequin";
const HURT_SOUND: &str = "minecraft:entity.generic.hurt";
const DEATH_SOUND: &str = "minecraft:entity.generic.death";
const DESCRIPTION_KEY: &str = "entity.minecraft.mannequin.label";
const LAYERS: [&str; 7] = ["cape", "jacket", "left_sleeve", "right_sleeve", "left_pants_leg", "right_pants_leg", "hat"];
const ALL_LAYERS: u8 = (1 << LAYERS.len()) - 1;
const ARMS: [&str; 2] = ["left", "right"];
const RIGHT_ARM: i32 = 1;
const STANDING: i32 = 0;
const FALL_FLYING: i32 = 1;
const SLEEPING: i32 = 2;
const SWIMMING: i32 = 3;
const SPIN_ATTACK: i32 = 4;
const CROUCHING: i32 = 5;
const DYING: i32 = 7;
const SAVED_POSES: [(&str, i32); 5] =
    [("standing", STANDING), ("crouching", CROUCHING), ("swimming", SWIMMING), ("fall_flying", FALL_FLYING), ("sleeping", SLEEPING)];

pub fn saves_pose(pose: i32) -> bool {
    SAVED_POSES.iter().any(|(_, saved)| *saved == pose)
}

const PROFILE: &str = "minecraft:profile";

pub fn apply_stack_profile(entity: &mut Entity, stack: &ItemStack) {
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let MobKind::Mannequin(mannequin) = &mut mob.kind
        && let Some(profile) = stack.component(PROFILE)
    {
        mannequin.set_profile(&mut entity.data, profile.clone());
    }
}

pub struct Mannequin {
    profile: Value,
    description: Component,
    hide_description: bool,
    /// Friends & Foes' `MannequinMixin`: a player's illusion from a totem of illusion.
    pub fnf: super::friendsandfoes::player_illusion::PlayerIllusion,
}

impl Mannequin {
    pub fn new() -> Mannequin {
        Mannequin { profile: empty_profile(), description: default_description(), hide_description: false, fnf: Default::default() }
    }

    pub fn profile(&self) -> &Value {
        &self.profile
    }

    pub fn saved_profile(&self) -> Tag {
        encode_component(profile_component(), &self.profile)
    }

    pub fn immovable(data: &SynchedData) -> bool {
        data.boolean(MANNEQUIN_DATA_IMMOVABLE)
    }

    pub fn constructed(data: &mut SynchedData) {
        data.set(AVATAR_DATA_PLAYER_MODE_CUSTOMISATION, EntityValue::Byte(ALL_LAYERS));
    }

    pub fn set_profile(&mut self, data: &mut SynchedData, profile: Value) {
        data.set(MANNEQUIN_DATA_PROFILE, profile_value(&profile));
        self.profile = profile;
    }

    fn update_description(&self, data: &mut SynchedData) {
        let shown = (!self.hide_description).then(|| component::encode(&self.description));
        data.set(MANNEQUIN_DATA_DESCRIPTION, EntityValue::Name(shown));
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("profile", self.saved_profile());
        put("hidden_layers", Tag::List(hidden_layers(data).into_iter().map(|name| Tag::String(name.to_owned())).collect()));
        put("main_hand", Tag::String(ARMS[usize::from(main_arm(data) != 0)].to_owned()));
        if let Some((name, _)) = SAVED_POSES.iter().find(|(_, pose)| *pose == data.pose()) {
            put("pose", Tag::String((*name).to_owned()));
        }
        put("immovable", Tag::Byte(i8::from(Mannequin::immovable(data))));
        if self.hide_description {
            put("hide_description", Tag::Byte(1));
        } else if self.description != default_description() {
            put("description", component::encode(&self.description));
        }
        self.fnf.save(put);
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        if let Some(profile) = tag.get("profile").and_then(|saved| decode_component(&Stored, profile_component(), saved).result_or_partial()) {
            self.set_profile(data, profile);
        }
        data.set(AVATAR_DATA_PLAYER_MODE_CUSTOMISATION, EntityValue::Byte(read_layers(tag)));
        let arm = named(tag, "main_hand", &ARMS.map(|name| (name, i32::from(name == ARMS[1])))).unwrap_or(RIGHT_ARM);
        data.set(AVATAR_DATA_PLAYER_MAIN_HAND, EntityValue::Id(i32::from(HUMANOID_ARM), arm));
        data.set_pose(named(tag, "pose", &SAVED_POSES).unwrap_or(STANDING));
        data.set(MANNEQUIN_DATA_IMMOVABLE, EntityValue::Bool(tag.boolean("immovable").unwrap_or(false)));
        self.hide_description = tag.boolean("hide_description").unwrap_or(false);
        self.description = tag
            .get("description")
            .and_then(|saved| component::decode(&Decoding::new(), saved).into_result().ok())
            .unwrap_or_else(default_description);
        self.update_description(data);
        self.fnf.load(tag);
    }
}

pub fn dimensions(data: &SynchedData) -> Dimensions {
    let poses = avatar_poses();
    match data.pose() {
        SLEEPING => poses.sleeping,
        FALL_FLYING => poses.fall_flying,
        SWIMMING => poses.swimming,
        SPIN_ATTACK => poses.spin_attack,
        CROUCHING => poses.crouching,
        DYING => poses.dying,
        _ => poses.standing,
    }
}

pub fn dying(data: &SynchedData) -> bool {
    data.pose() == DYING
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Hurt => Some(sound_id(HURT_SOUND)),
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        Voice::Ambient | Voice::Eat | Voice::Step => None,
    }
}

fn default_description() -> Component {
    Component::from(Contents::Translatable { key: DESCRIPTION_KEY.to_owned(), fallback: None, args: Vec::new() })
}

fn main_arm(data: &SynchedData) -> i32 {
    match data.get(AVATAR_DATA_PLAYER_MAIN_HAND) {
        EntityValue::Id(_, arm) => *arm,
        _ => RIGHT_ARM,
    }
}

fn hidden_layers(data: &SynchedData) -> Vec<&'static str> {
    let shown = match data.get(AVATAR_DATA_PLAYER_MODE_CUSTOMISATION) {
        EntityValue::Byte(mask) => *mask,
        _ => ALL_LAYERS,
    };
    LAYERS.iter().enumerate().filter(|(bit, _)| shown & 1 << bit == 0).map(|(_, name)| *name).collect()
}

fn read_layers(tag: &Compound) -> u8 {
    let Some(parts) = tag.list("hidden_layers") else {
        return ALL_LAYERS;
    };
    parts.iter().fold(ALL_LAYERS, |mask, part| match part {
        Tag::String(name) => LAYERS.iter().position(|layer| layer == name).map_or(mask, |bit| mask & !(1 << bit)),
        _ => mask,
    })
}

fn named(tag: &Compound, key: &str, names: &[(&str, i32)]) -> Option<i32> {
    let Some(Tag::String(saved)) = tag.get(key) else {
        return None;
    };
    names.iter().find(|(name, _)| name == saved).map(|(_, id)| *id)
}
