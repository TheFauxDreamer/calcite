//! What The Aether keeps with a player: `AetherPlayerAttachment` and `AccessoryInventory`, Fabric data attachments saved
//! with the player, and the packets that tell clients about them.

use calcite_items::{ItemStack, item_tag};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::PacketWriter;
use calcite_data::packets::play::clientbound;

pub const ATTACHMENTS: &str = "fabric:attachments";
const PLAYER: &str = "aether:aether_player";
const ACCESSORIES: &str = "aether:accessories";
const SYNC_CHANNEL: &str = "aether:sync_aether_player_attachment";
const ACCESSORIES_CHANNEL: &str = "aether:set_accessories";
const MAX_NAME: usize = 32767;
const ITEMS: &str = "minecraft:item";

pub const SLOTS: usize = 8;
pub const PENDANT: usize = 0;
pub const CAPE: usize = 1;
pub const SHIELD: usize = 2;
pub const RINGS: [usize; 2] = [3, 4];
pub const GLOVES: usize = 5;
pub const MISCELLANEOUS: [usize; 2] = [6, 7];
/// The item tag each slot takes, in `AccessorySlot`'s order.
const SLOT_TAGS: [&str; SLOTS] = [
    "aether:accessories_pendants",
    "aether:accessories_capes",
    "aether:accessories_shields",
    "aether:accessories_rings",
    "aether:accessories_rings",
    "aether:accessories_gloves",
    "aether:accessories_miscellaneous",
    "aether:accessories_miscellaneous",
];

/// The entities that can wear accessories (`AccessoryInventory.canWearAccessories`).
pub const WEARERS: [&str; 8] = [
    "minecraft:armor_stand",
    "minecraft:zombie",
    "minecraft:zombie_villager",
    "minecraft:husk",
    "minecraft:skeleton",
    "minecraft:stray",
    "minecraft:piglin",
    "minecraft:zombified_piglin",
];

pub fn can_wear(kind: &str) -> bool {
    WEARERS.contains(&kind)
}

/// Whether a slot takes an item, on an entity that has the slot.
pub fn slot_accepts(slot: usize, stack: &ItemStack) -> bool {
    item_tag(SLOT_TAGS[slot]).is_some_and(|items| items.contains(&stack.item))
}

/// A clientbound custom payload.
pub fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
    packet.utf(channel, MAX_NAME).expect("channel names are short").bytes(data).finish()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Synced {
    Int(i32),
    Bool(bool),
    Uuid(Option<u128>),
}

const TYPE_INT: i32 = 0;
const TYPE_BOOLEAN: i32 = 3;
const TYPE_UUID: i32 = 4;

/// `PhoenixArrowSyncPacket`.
pub fn phoenix_arrow_packet(arrow: i32) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
    packet.utf("aether:sync_phoenix_arrow_attachment", MAX_NAME).expect("channel names are short");
    packet.i32(arrow).utf("setPhoenixArrow", MAX_NAME).expect("keys are short");
    packet.i32(TYPE_BOOLEAN).bool(true).bool(true);
    packet.finish()
}

/// `AetherPlayerSyncPacket`.
pub fn sync_packet(entity: i32, key: &str, value: Synced) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
    packet.utf(SYNC_CHANNEL, MAX_NAME).expect("channel names are short");
    packet.i32(entity).utf(key, MAX_NAME).expect("keys are short");
    match value {
        Synced::Int(value) => packet.i32(TYPE_INT).bool(true).i32(value),
        Synced::Bool(value) => packet.i32(TYPE_BOOLEAN).bool(true).bool(value),
        Synced::Uuid(Some(value)) => packet.i32(TYPE_UUID).bool(true).uuid(value),
        Synced::Uuid(None) => packet.i32(TYPE_UUID).bool(false),
    };
    packet.finish()
}

/// What an entity wears in its accessory slots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accessories {
    pub items: [Option<ItemStack>; SLOTS],
    pub hidden: [bool; SLOTS],
    /// The items the last tick saw, whose modifiers are in place.
    pub last: [Option<ItemStack>; SLOTS],
}

impl Accessories {
    pub fn parse(tag: &Tag) -> Option<Accessories> {
        let Tag::Compound(tag) = tag else {
            return None;
        };
        let Some(Tag::List(items)) = tag.get("items") else {
            return None;
        };
        let mut accessories = Accessories::default();
        for (slot, item) in items.iter().enumerate().take(SLOTS) {
            accessories.items[slot] = ItemStack::decode(item).filter(|stack| !stack.is_empty());
        }
        if let Some(Tag::List(hidden)) = tag.get("hidden") {
            for (slot, flag) in hidden.iter().enumerate().take(SLOTS) {
                accessories.hidden[slot] = matches!(flag, Tag::Byte(value) if *value != 0);
            }
        }
        Some(accessories)
    }

    pub fn save(&self) -> Tag {
        let items = self.items.iter().map(|item| item.as_ref().map_or_else(|| Tag::Compound(Compound::new()), ItemStack::encode)).collect();
        let hidden = self.hidden.iter().map(|flag| Tag::Byte(i8::from(*flag))).collect();
        let mut tag = Compound::new();
        tag.insert("items".to_owned(), Tag::List(items));
        tag.insert("hidden".to_owned(), Tag::List(hidden));
        Tag::Compound(tag)
    }

    /// `SetAccessoriesPacket`, for the given slots.
    pub fn packet(&self, entity: i32, slots: impl ExactSizeIterator<Item = usize>) -> Vec<u8> {
        let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
        packet.utf(ACCESSORIES_CHANNEL, MAX_NAME).expect("channel names are short");
        packet.varint(entity).varint(slots.len() as i32);
        for slot in slots {
            let mut item = Vec::new();
            ItemStack::write_optional(self.items[slot].as_ref(), &mut item);
            packet.varint(slot as i32).bytes(&item);
        }
        packet.varint(SLOTS as i32);
        for hidden in self.hidden {
            packet.bool(hidden);
        }
        packet.finish()
    }

    pub fn full_packet(&self, entity: i32) -> Vec<u8> {
        self.packet(entity, 0..SLOTS)
    }

    /// `EquipmentUtil.getAccessory`: the first slot with an item.
    pub fn slot_with(&self, item: &str) -> Option<usize> {
        let id = calcite_data::entry_id(ITEMS, item)?;
        self.items.iter().position(|stack| stack.as_ref().is_some_and(|stack| stack.item == id))
    }

    pub fn wears(&self, item: &str) -> bool {
        self.slot_with(item).is_some()
    }

    pub fn wears_tagged(&self, tag: &str) -> bool {
        let tagged = item_tag(tag).unwrap_or_default();
        self.items.iter().flatten().any(|stack| tagged.contains(&stack.item))
    }
}

/// How much a pair of gloves adds to a punch (`GlovesItem.getDamage`), more for zanite as it wears out.
pub fn punch_damage(gloves: &ItemStack) -> Option<f64> {
    let name = calcite_data::registry(ITEMS)?.name_of(gloves.item as usize)?.strip_prefix("aether:")?;
    Some(match name {
        "leather_gloves" | "golden_gloves" => 0.25,
        "chainmail_gloves" => 0.35,
        "iron_gloves" | "neptune_gloves" => 0.5,
        "diamond_gloves" | "gravitite_gloves" => 0.75,
        "netherite_gloves" | "valkyrie_gloves" | "phoenix_gloves" | "obsidian_gloves" => 1.0,
        "zanite_gloves" => {
            let most = gloves.max_damage();
            let left = most - gloves.damage_value();
            if left >= most - (f64::from(most) / 4.0) as i32 {
                0.25
            } else if left >= most - (f64::from(most) / 1.5) as i32 {
                0.5
            } else {
                0.75
            }
        }
        _ => return None,
    })
}

/// The sound of putting an accessory on (`AccessoryItem.getEquipSound`).
pub fn equip_sound(accessory: &ItemStack) -> Option<u32> {
    let name = calcite_data::registry(ITEMS)?.name_of(accessory.item as usize)?.strip_prefix("aether:")?;
    slot_accepts_any(accessory).then_some(())?;
    let kind = |suffix: &str| name.strip_suffix(suffix);
    let sound = match (kind("_gloves"), kind("_ring"), kind("_pendant"), kind("_cape")) {
        (Some("golden"), ..) => "minecraft:item.armor.equip_gold".to_owned(),
        (Some("chainmail"), ..) => "minecraft:item.armor.equip_chain".to_owned(),
        (Some(material @ ("leather" | "iron" | "diamond" | "netherite")), ..) => format!("minecraft:item.armor.equip_{material}"),
        (Some(material), ..) => format!("aether:item.armor.equip_{material}"),
        (_, Some("golden"), ..) => "aether:item.accessory.equip_gold_ring".to_owned(),
        (_, _, Some("golden"), _) => "aether:item.accessory.equip_gold_pendant".to_owned(),
        (_, Some(_), ..) | (_, _, Some(_), _) => format!("aether:item.accessory.equip_{name}"),
        (.., Some(_)) => "aether:item.accessory.equip_cape".to_owned(),
        _ => "aether:item.accessory.equip_generic".to_owned(),
    };
    calcite_data::entry_id("minecraft:sound_event", &sound)
}

/// Whether any accessory slot takes an item.
pub fn slot_accepts_any(stack: &ItemStack) -> bool {
    (0..SLOTS).any(|slot| slot_accepts(slot, stack))
}

pub const GOLDEN: usize = 0;
pub const POISON: usize = 1;
pub const ENCHANTED: usize = 2;
pub const DART_KEYS: [&str; 3] = ["setGoldenDartCount", "setPoisonDartCount", "setEnchantedDartCount"];

#[derive(Clone, Debug)]
pub struct AetherPlayer {
    pub can_get_portal: bool,
    pub can_spawn_in_aether: bool,
    /// Whether what the player rides, if anything, is a parachute.
    pub on_parachute: bool,
    pub saved_health: f32,
    pub life_shards: i32,
    pub seen_sun_spirit: bool,
    pub remedy_start_duration: i32,
    pub mounted_aerbunny: Option<Compound>,
    pub last_ridden_moa: Option<u128>,
    pub show_patreon_message: bool,
    pub logins_until_patreon_message: i32,

    pub hitting: bool,
    pub moving: bool,
    pub jumping: bool,
    pub gravitite_jump: bool,
    pub darts: [i32; 3],
    pub dart_times: [i32; 3],
    pub attacked_with_invisibility: bool,
    pub invisibility_enabled: bool,
    pub wearing_cloak: bool,
    pub invisibility_cooldown: i32,
    pub vampire_healing: bool,
    pub sync_after_join: bool,
    pub sync_between_clients: bool,
    pub flight_timer: i32,
    pub flight_modifier: f32,
    pub neptune_submerge: f64,
    pub phoenix_submerge: f64,
    pub obsidian_time: i32,
    /// The aerbunny on the player's head and the cloud minions at their sides, by entity id.
    pub aerbunny: Option<i32>,
    pub minions: Vec<i32>,

    pub accessories: Accessories,
    /// Attachments of other mods, kept as they came.
    others: Compound,
}

impl Default for AetherPlayer {
    fn default() -> AetherPlayer {
        AetherPlayer {
            can_get_portal: true,
            can_spawn_in_aether: true,
            on_parachute: false,
            saved_health: 0.0,
            life_shards: 0,
            seen_sun_spirit: false,
            remedy_start_duration: 0,
            mounted_aerbunny: None,
            last_ridden_moa: None,
            show_patreon_message: true,
            logins_until_patreon_message: -1,
            hitting: false,
            moving: false,
            jumping: false,
            gravitite_jump: false,
            darts: [0; 3],
            dart_times: [0; 3],
            attacked_with_invisibility: false,
            invisibility_enabled: true,
            wearing_cloak: false,
            invisibility_cooldown: 0,
            vampire_healing: false,
            sync_after_join: false,
            sync_between_clients: false,
            flight_timer: 0,
            flight_modifier: 1.0,
            neptune_submerge: 0.0,
            phoenix_submerge: 0.0,
            obsidian_time: 0,
            aerbunny: None,
            minions: Vec::new(),
            accessories: Accessories::default(),
            others: Compound::new(),
        }
    }
}

fn uuid(tag: &Tag) -> Option<u128> {
    match tag {
        Tag::IntArray(parts) if parts.len() == 4 => Some(parts.iter().fold(0, |id, part| id << 32 | u128::from(*part as u32))),
        _ => None,
    }
}

impl AetherPlayer {
    /// Takes the Aether's attachments out of a player's saved data.
    pub fn load(attachments: Option<Tag>) -> AetherPlayer {
        let Some(Tag::Compound(mut attachments)) = attachments else {
            return AetherPlayer::default();
        };
        let mut player = attachments.remove(PLAYER).and_then(|tag| AetherPlayer::parse(&tag)).unwrap_or_default();
        player.accessories = attachments.remove(ACCESSORIES).and_then(|tag| Accessories::parse(&tag)).unwrap_or_default();
        player.others = attachments;
        player
    }

    /// `AetherPlayerAttachment.CODEC`: a missing field fails the whole attachment.
    fn parse(tag: &Tag) -> Option<AetherPlayer> {
        let Tag::Compound(tag) = tag else {
            return None;
        };
        Some(AetherPlayer {
            can_get_portal: tag.boolean("can_get_portal")?,
            can_spawn_in_aether: tag.boolean("can_spawn_in_aether")?,
            saved_health: tag.float("saved_health")?,
            life_shards: tag.int("life_shard_count")?,
            seen_sun_spirit: tag.boolean("seen_sun_spirit")?,
            remedy_start_duration: tag.int("remedy_start_duration")?,
            mounted_aerbunny: tag.compound("mounted_aerbunny").cloned(),
            last_ridden_moa: tag.get("last_ridden_moa").and_then(uuid),
            show_patreon_message: tag.boolean("show_patreon_message")?,
            logins_until_patreon_message: tag.int("logins_until_patreon_message")?,
            ..AetherPlayer::default()
        })
    }

    pub fn save(&self) -> Tag {
        let mut tag = Compound::new();
        let flag = |value: bool| Tag::Byte(i8::from(value));
        tag.insert("can_get_portal".to_owned(), flag(self.can_get_portal));
        tag.insert("can_spawn_in_aether".to_owned(), flag(self.can_spawn_in_aether));
        tag.insert("saved_health".to_owned(), Tag::Float(self.saved_health));
        tag.insert("life_shard_count".to_owned(), Tag::Int(self.life_shards));
        tag.insert("seen_sun_spirit".to_owned(), flag(self.seen_sun_spirit));
        tag.insert("remedy_start_duration".to_owned(), Tag::Int(self.remedy_start_duration));
        if let Some(aerbunny) = &self.mounted_aerbunny {
            tag.insert("mounted_aerbunny".to_owned(), Tag::Compound(aerbunny.clone()));
        }
        if let Some(moa) = self.last_ridden_moa {
            tag.insert("last_ridden_moa".to_owned(), Tag::from_uuid(moa));
        }
        tag.insert("show_patreon_message".to_owned(), flag(self.show_patreon_message));
        tag.insert("logins_until_patreon_message".to_owned(), Tag::Int(self.logins_until_patreon_message));
        let mut attachments = self.others.clone();
        attachments.insert(PLAYER.to_owned(), Tag::Compound(tag));
        attachments.insert(ACCESSORIES.to_owned(), self.accessories.save());
        Tag::Compound(attachments)
    }

    /// The synchable fields, in the order `forceSync` sends them.
    pub fn synced(&self) -> [(&'static str, Synced); 14] {
        [
            ("setHitting", Synced::Bool(self.hitting)),
            ("setMoving", Synced::Bool(self.moving)),
            ("setJumping", Synced::Bool(self.jumping)),
            ("setGravititeJumpActive", Synced::Bool(self.gravitite_jump)),
            (DART_KEYS[GOLDEN], Synced::Int(self.darts[GOLDEN])),
            (DART_KEYS[POISON], Synced::Int(self.darts[POISON])),
            (DART_KEYS[ENCHANTED], Synced::Int(self.darts[ENCHANTED])),
            ("setRemedyStartDuration", Synced::Int(self.remedy_start_duration)),
            ("setAttackedWithInvisibility", Synced::Bool(self.attacked_with_invisibility)),
            ("setInvisibilityEnabled", Synced::Bool(self.invisibility_enabled)),
            ("setWearingInvisibilityCloak", Synced::Bool(self.wearing_cloak)),
            ("setLifeShardCount", Synced::Int(self.life_shards)),
            ("setLastRiddenMoa", Synced::Uuid(self.last_ridden_moa)),
            ("setShouldSyncBetweenClients", Synced::Bool(self.sync_between_clients)),
        ]
    }

    /// Sets a synchable field by its key, as the client's packet and `setSynched` do.
    pub fn set(&mut self, key: &str, value: Synced) {
        match (key, value) {
            ("setHitting", Synced::Bool(value)) => self.hitting = value,
            ("setMoving", Synced::Bool(value)) => self.moving = value,
            ("setJumping", Synced::Bool(value)) => self.jumping = value,
            ("setGravititeJumpActive", Synced::Bool(value)) => self.gravitite_jump = value,
            ("setRemedyStartDuration", Synced::Int(value)) => self.remedy_start_duration = value,
            ("setAttackedWithInvisibility", Synced::Bool(value)) => self.attacked_with_invisibility = value,
            ("setInvisibilityEnabled", Synced::Bool(value)) => self.invisibility_enabled = value,
            ("setWearingInvisibilityCloak", Synced::Bool(value)) => self.wearing_cloak = value,
            ("setLifeShardCount", Synced::Int(value)) => self.life_shards = value,
            ("setLastRiddenMoa", Synced::Uuid(value)) => self.last_ridden_moa = value,
            ("setShouldSyncBetweenClients", Synced::Bool(value)) => self.sync_between_clients = value,
            (_, Synced::Int(value)) => {
                if let Some(kind) = DART_KEYS.iter().position(|known| *known == key) {
                    self.darts[kind] = value;
                }
            }
            _ => {}
        }
    }
}

/// `AetherPlayerSyncPacket` from a client: the entity id, the field and its value.
pub fn read_sync(data: &[u8]) -> Option<(i32, String, Synced)> {
    let mut reader = calcite_protocol::Reader::new(data);
    let entity = reader.i32().ok()?;
    let key = reader.utf(MAX_NAME).ok()?;
    let kind = reader.i32().ok()?;
    let present = reader.bool().ok()?;
    let value = match (kind, present) {
        (TYPE_INT, true) => Synced::Int(reader.i32().ok()?),
        (TYPE_BOOLEAN, true) => Synced::Bool(reader.bool().ok()?),
        (TYPE_UUID, true) => Synced::Uuid(Some(reader.uuid().ok()?)),
        (TYPE_UUID, false) => Synced::Uuid(None),
        _ => return None,
    };
    Some((entity, key, value))
}
