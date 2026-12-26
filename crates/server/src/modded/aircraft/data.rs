//! What the data packs say about aircraft (`VehicleDataLoader`, `UpgradeDataLoader`): each aircraft's stats, slots,
//! weapon mounts, seats, extra boxes and trails, and what each upgrade item adds.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use calcite_data::{entity_types, registry};
use calcite_items::{ItemStack, item_tag};
use calcite_java::json::{JsonElement, parse_strict};
use calcite_java::{hash_map_order, identifier_hash, string_hash};

use super::matrix::{Matrix4, Quaternion};
use crate::game::Resources;
use crate::log;

const VEHICLES: &str = "aircraft";
const UPGRADES: &str = "aircraft_upgrades";
const SUFFIX: &str = ".json";
const ITEMS: &str = "minecraft:item";
const SLOT_SIZE: i32 = 18;
const MENU_WIDTH: i32 = 176;
const BOX_MARGIN: i32 = 8;
const BOX_EXTRA: i32 = 14;
const INGREDIENT_STACK: i32 = 64;

/// `VehicleStat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Stat {
    EngineSpeed,
    VerticalSpeed,
    YawSpeed,
    PitchSpeed,
    PushSpeed,
    BrakeFactor,
    Acceleration,
    Durability,
    FireResistance,
    Fuel,
    Friction,
    GlideFactor,
    Lift,
    RollFactor,
    GroundPitch,
    Stabilizer,
    Wind,
    Mass,
    Hud,
    Dials,
    GroundFriction,
    WaterFriction,
    LavaFriction,
    RotationDecay,
    HorizontalDecay,
    VerticalDecay,
}

pub const STATS: usize = 26;

/// Each stat's name, whether more of it is better, and its default, in the order the mod registers them.
const STAT_TABLE: [(&str, bool, f32); STATS] = [
    ("engineSpeed", true, 0.0),
    ("verticalSpeed", true, 0.0),
    ("yawSpeed", true, 0.0),
    ("pitchSpeed", true, 0.0),
    ("pushSpeed", true, 0.0),
    ("brakeFactor", true, 0.95),
    ("acceleration", true, 1.0),
    ("durability", true, 1.0),
    ("fireResistance", true, 0.0),
    ("fuel", false, 1.0),
    ("friction", false, 0.015),
    ("glideFactor", true, 0.0),
    ("lift", true, 0.0),
    ("rollFactor", true, 0.0),
    ("groundPitch", true, 0.0),
    ("stabilizer", true, 0.0),
    ("wind", false, 0.0),
    ("mass", false, 1.0),
    ("hud", false, -1.0),
    ("dials", false, -1.0),
    ("groundFriction", false, 0.95),
    ("waterFriction", false, 0.9),
    ("lavaFriction", false, 0.7),
    ("rotationDecay", false, 0.97),
    ("horizontalDecay", false, 0.97),
    ("verticalDecay", false, 0.97),
];

/// A Java record's hash of a `VehicleStat`.
fn stat_hash(stat: usize) -> i32 {
    let (name, positive, default) = STAT_TABLE[stat];
    let positive = if positive { 1231 } else { 1237 };
    string_hash(name).wrapping_mul(31).wrapping_add(positive).wrapping_mul(31).wrapping_add(default.to_bits() as i32)
}

/// These stats in the order a `HashMap` they were put into one by one has them.
fn stat_order(stats: &[usize]) -> Vec<usize> {
    let hashes: Vec<i32> = stats.iter().map(|stat| stat_hash(*stat)).collect();
    hash_map_order(&hashes).into_iter().map(|index| stats[index]).collect()
}

/// The order an aircraft's stats are sent in: put into its map in the order of `VehicleStat.STATS`, a map by name.
pub static STAT_ORDER: LazyLock<Vec<usize>> = LazyLock::new(|| {
    let hashes: Vec<i32> = STAT_TABLE.iter().map(|(name, ..)| string_hash(name)).collect();
    stat_order(&hash_map_order(&hashes))
});

pub fn stat_name(stat: usize) -> &'static str {
    STAT_TABLE[stat].0
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ingredient {
    Tag(String),
    Items(Vec<String>),
}

impl Ingredient {
    fn read(value: &JsonElement) -> Result<Ingredient, String> {
        let id = |value: &JsonElement| -> Result<String, String> {
            let text = value.as_str().ok_or_else(|| format!("Not a string: {value}"))?;
            calcite_data::identifier::read(text).map_err(|error| error.to_string())
        };
        if let Some(tag) = value.as_str().and_then(|text| text.strip_prefix('#')) {
            return calcite_data::identifier::read(tag).map(Ingredient::Tag).map_err(|error| error.to_string());
        }
        let names = match value.elements() {
            Some(elements) => elements.iter().map(id).collect::<Result<Vec<String>, String>>()?,
            None => vec![id(value)?],
        };
        let known = |name: &String| registry(ITEMS).and_then(|items| items.id_of(name)).is_some();
        if let Some(unknown) = names.iter().find(|name| !known(name)) {
            return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {unknown}"));
        }
        if names.is_empty() {
            return Err("Item array cannot be empty, at least one item must be defined".to_owned());
        }
        Ok(Ingredient::Items(names))
    }

    /// The JSON `Ingredient.CODEC` writes.
    pub fn written(&self) -> String {
        let element = match self {
            Ingredient::Tag(tag) => JsonElement::String(format!("#{tag}")),
            Ingredient::Items(names) if names.len() == 1 => JsonElement::String(names[0].clone()),
            Ingredient::Items(names) => JsonElement::Array(names.iter().cloned().map(JsonElement::String).collect()),
        };
        element.to_string()
    }

    pub fn takes(&self, stack: &ItemStack) -> bool {
        match self {
            Ingredient::Tag(tag) => item_tag(tag).is_some_and(|items| items.contains(&stack.item)),
            Ingredient::Items(names) => names.iter().any(|name| name == super::item_name(stack.item)),
        }
    }
}

/// `VehicleInventoryDescription`'s slot types.
#[derive(Clone, Debug, PartialEq)]
pub enum SlotKind {
    Inventory,
    Boiler,
    Weapon,
    Upgrade,
    Booster,
    Banner,
    Dye,
    Ingredient { ingredient: Ingredient, limit: i32 },
}

const BOOSTER_STACK: i32 = 64;

impl SlotKind {
    fn read(name: &str, json: &JsonElement) -> Result<SlotKind, String> {
        Ok(match name {
            "inventory" => SlotKind::Inventory,
            "boiler" => SlotKind::Boiler,
            "weapon" => SlotKind::Weapon,
            "upgrade" => SlotKind::Upgrade,
            "booster" => SlotKind::Booster,
            "banner" => SlotKind::Banner,
            "dye" => SlotKind::Dye,
            "ingredient" => SlotKind::Ingredient {
                ingredient: Ingredient::read(json.get("ingredient").ok_or("No ingredient")?)?,
                limit: int(json, "maxStackSize", INGREDIENT_STACK)?,
            },
            _ => return Err(format!("Unknown slot type: {name}")),
        })
    }

    pub fn name(&self) -> &'static str {
        match self {
            SlotKind::Inventory => "inventory",
            SlotKind::Boiler => "boiler",
            SlotKind::Weapon => "weapon",
            SlotKind::Upgrade => "upgrade",
            SlotKind::Booster => "booster",
            SlotKind::Banner => "banner",
            SlotKind::Dye => "dye",
            SlotKind::Ingredient { .. } => "ingredient",
        }
    }

    /// The stack size a slot of its own kind sends and holds.
    pub fn typed_limit(&self) -> Option<i32> {
        match self {
            SlotKind::Weapon | SlotKind::Banner | SlotKind::Dye => Some(1),
            SlotKind::Booster => Some(BOOSTER_STACK),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub kind: SlotKind,
    pub x: i32,
    pub y: i32,
}

/// `WeaponMount.Type`, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum MountType {
    Rotating,
    Front,
    Drop,
}

pub const MOUNT_TYPES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    pub transform: Matrix4,
    pub blocking: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Posture {
    Seated,
    Standing,
    Crouching,
}

/// `PassengerPositionDescriptor`, its angles in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub posture: Posture,
    pub camera: [f32; 3],
}

/// `BoundingBoxDescriptor`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub center: [f32; 3],
}

/// `TrailDescriptor`: only clients draw trails.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    pub floats: [f32; 6],
    pub length: i32,
}

/// `VehicleData`.
#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    /// Every stat, or none for an aircraft no data pack describes.
    pub properties: Option<[f32; STATS]>,
    pub slots: Vec<Slot>,
    pub rectangles: Vec<[i32; 4]>,
    /// The mounts of each weapon slot, by slot index and then by [`MountType`].
    pub mounts: Vec<(usize, [Vec<Mount>; MOUNT_TYPES])>,
    /// The seats, by how many are in use and then by seat.
    pub seats: Vec<Vec<Seat>>,
    pub shapes: Vec<Shape>,
    pub trails: Vec<Trail>,
}

static EMPTY: LazyLock<Arc<Vehicle>> = LazyLock::new(|| {
    Arc::new(Vehicle { properties: None, slots: Vec::new(), rectangles: Vec::new(), mounts: Vec::new(), seats: Vec::new(), shapes: Vec::new(), trails: Vec::new() })
});

/// A JSON number or numeric string, as Gson's `getAsFloat` takes it.
fn as_float(value: &JsonElement) -> Result<f32, String> {
    match value {
        JsonElement::Number(text) | JsonElement::String(text) => text.parse().map_err(|_| format!("For input string: \"{text}\"")),
        other => Err(format!("Not a number: {other}")),
    }
}

/// `Utils.getFloatElement`.
fn float_or(json: &JsonElement, key: &str, default: f32) -> Result<f32, String> {
    json.get(key).map_or(Ok(default), as_float)
}

fn float(json: &JsonElement, key: &str) -> Result<f32, String> {
    float_or(json, key, 0.0)
}

/// Degrees to radians the way the mod's descriptors do it.
fn angle(json: &JsonElement, key: &str) -> Result<f32, String> {
    Ok(float(json, key)? / 180.0 * std::f32::consts::PI)
}

/// `Utils.getIntElement`.
fn int(json: &JsonElement, key: &str, default: i32) -> Result<i32, String> {
    match json.get(key) {
        Some(JsonElement::Number(text)) => text.parse::<i32>().or_else(|_| text.parse::<f64>().map(|number| number as i32)).map_err(|_| format!("For input string: \"{text}\"")),
        _ => Ok(default),
    }
}

fn flag(json: &JsonElement, key: &str) -> bool {
    match json.get(key) {
        Some(JsonElement::Bool(flag)) => *flag,
        Some(JsonElement::String(text)) => text.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn array<'a>(json: &'a JsonElement, key: &str) -> Result<&'a [JsonElement], String> {
    json.get(key).and_then(JsonElement::elements).ok_or_else(|| format!("No list {key}"))
}

fn vector(json: &JsonElement, keys: [&str; 3]) -> Result<[f32; 3], String> {
    Ok([float(json, keys[0])?, float(json, keys[1])?, float(json, keys[2])?])
}

const AXES: [&str; 3] = ["x", "y", "z"];

fn mount(json: &JsonElement) -> Result<Mount, String> {
    let turn = Quaternion::from_xyz([angle(json, "pitch")?, angle(json, "yaw")?, angle(json, "roll")?]);
    Ok(Mount { transform: Matrix4::placed(vector(json, AXES)?, turn), blocking: flag(json, "blocking") })
}

fn seat(json: &JsonElement) -> Result<Seat, String> {
    let posture = match json.get("posture").map(|posture| posture.as_str().unwrap_or_default().to_uppercase()).as_deref() {
        None | Some("SEATED") => Posture::Seated,
        Some("STANDING") => Posture::Standing,
        Some("CROUCHING") => Posture::Crouching,
        Some(other) => return Err(format!("No enum constant immersive_aircraft.entity.PassengerPosture.{other}")),
    };
    Ok(Seat {
        position: vector(json, AXES)?,
        yaw: angle(json, "yaw")?,
        pitch: angle(json, "pitch")?,
        roll: angle(json, "roll")?,
        posture,
        camera: vector(json, ["cameraOffsetX", "cameraOffsetY", "cameraOffsetZ"])?,
    })
}

fn shape(json: &JsonElement) -> Result<Shape, String> {
    Ok(Shape { width: float(json, "width")?, height: float(json, "height")?, center: vector(json, AXES)? })
}

fn trail(json: &JsonElement) -> Result<Trail, String> {
    let [x, y, z] = vector(json, AXES)?;
    Ok(Trail { floats: [x, y, z, float(json, "size")?, float(json, "rotate")?, float(json, "gray")?], length: int(json, "length", 0)? })
}

impl Vehicle {
    fn read(json: &JsonElement) -> Result<Vehicle, String> {
        let listed = json.get("properties").filter(|properties| properties.members().is_some()).ok_or("No properties")?;
        let mut properties = [0.0; STATS];
        for (value, (name, _, default)) in properties.iter_mut().zip(STAT_TABLE) {
            *value = float_or(listed, name, default)?;
        }
        let (mut slots, mut rectangles) = (Vec::new(), Vec::new());
        for group in array(json, "inventorySlots")? {
            let (columns, rows) = (int(group, "cols", 1)?, int(group, "rows", 1)?);
            let (x, y) = (int(group, "x", 0)?, int(group, "y", 0)?);
            let kind = SlotKind::read(group.get("type").and_then(JsonElement::as_str).ok_or("No slot type")?, group)?;
            if flag(group, "boxed") {
                rectangles.push([x - BOX_MARGIN, y - BOX_MARGIN, columns * SLOT_SIZE + BOX_EXTRA, rows * SLOT_SIZE + BOX_EXTRA]);
            }
            for column in 0..columns {
                for row in 0..rows {
                    slots.push(Slot { kind: kind.clone(), x: x + column * SLOT_SIZE, y: y + row * SLOT_SIZE });
                }
            }
        }
        let mut mounts: Vec<(usize, [Vec<Mount>; MOUNT_TYPES])> =
            slots.iter().enumerate().filter(|(_, slot)| slot.kind == SlotKind::Weapon).map(|(index, _)| (index, Default::default())).collect();
        for (index, group) in array(json, "weaponMounts")?.iter().enumerate() {
            let (_, own) = mounts.get_mut(index).ok_or("More weapon mounts than weapon slots")?;
            for (name, listed) in group.members().ok_or("Not a JSON Object")? {
                let kind = match name.as_str() {
                    "ROTATING" => MountType::Rotating,
                    "FRONT" => MountType::Front,
                    "DROP" => MountType::Drop,
                    _ => return Err(format!("No enum constant immersive_aircraft.entity.misc.WeaponMount.Type.{name}")),
                };
                for json in listed.elements().ok_or("Not a JSON Array")? {
                    own[kind as usize].push(mount(json)?);
                }
            }
        }
        let layout = |json: &JsonElement| json.elements().ok_or_else(|| "Not a JSON Array".to_owned())?.iter().map(seat).collect::<Result<Vec<Seat>, String>>();
        Ok(Vehicle {
            properties: Some(properties),
            slots,
            rectangles,
            mounts,
            seats: array(json, "passengerPositions")?.iter().map(layout).collect::<Result<_, String>>()?,
            shapes: array(json, "boundingBoxes")?.iter().map(shape).collect::<Result<_, String>>()?,
            trails: json.get("trails").and_then(JsonElement::elements).unwrap_or_default().iter().map(trail).collect::<Result<_, String>>()?,
        })
    }

    /// `VehicleProperties`' base value.
    pub fn base(&self, stat: Stat) -> f32 {
        self.properties.map_or(0.0, |properties| properties[stat as usize])
    }

    /// `getPassengerSpace`.
    pub fn capacity(&self) -> usize {
        self.seats.len()
    }

    /// `getPassengerPosition`, for the highest seat in use and a seat.
    pub fn seat(&self, layout: usize, index: usize) -> Option<&Seat> {
        self.seats.get(layout.checked_sub(1)?)?.get(index)
    }

    /// The indices of the slots of one type.
    pub fn slots_of(&self, kind: &SlotKind) -> impl Iterator<Item = usize> {
        self.slots.iter().enumerate().filter(move |(_, slot)| slot.kind == *kind).map(|(index, _)| index)
    }

    /// `getLastSyncIndex`: the last slot that is not cargo.
    pub fn last_sync_index(&self) -> usize {
        self.slots.iter().rposition(|slot| slot.kind != SlotKind::Inventory).unwrap_or(0)
    }

    /// `getHeight`: where the menu's own rows start.
    pub fn menu_height(&self) -> i32 {
        self.slots.iter().filter(|slot| (0..MENU_WIDTH).contains(&slot.x)).map(|slot| slot.y + SLOT_SIZE).fold(0, i32::max)
    }

    pub fn mounts_of(&self, slot: usize, kind: MountType) -> &[Mount] {
        self.mounts.iter().find(|(index, _)| *index == slot).map_or(&[], |(_, mounts)| mounts[kind as usize].as_slice())
    }
}

/// What an upgrade item changes, in the order a `HashMap` of its stats has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Upgrade {
    pub item: u32,
    pub stats: Vec<(usize, f32)>,
}

impl Upgrade {
    fn read(item: u32, json: &JsonElement) -> Result<Upgrade, String> {
        let mut found: Vec<(usize, f32)> = Vec::new();
        for (name, value) in json.members().ok_or_else(|| format!("Not a JSON Object: {json}"))? {
            if let Some(stat) = STAT_TABLE.iter().position(|(known, ..)| known == name) {
                found.push((stat, as_float(value)?));
            }
        }
        let order = stat_order(&found.iter().map(|(stat, _)| *stat).collect::<Vec<usize>>());
        let value = |stat: usize| found.iter().find(|(known, _)| *known == stat).map_or(0.0, |(_, value)| *value);
        Ok(Upgrade { item, stats: order.into_iter().map(|stat| (stat, value(stat))).collect() })
    }

    pub fn get(&self, stat: Stat) -> f32 {
        self.stats.iter().find(|(known, _)| *known == stat as usize).map_or(0.0, |(_, value)| *value)
    }
}

#[derive(Default)]
pub struct Registry {
    /// Each aircraft by its id, in the order of the mod's `HashMap`.
    pub vehicles: Vec<(String, Arc<Vehicle>)>,
    pub upgrades: Vec<Upgrade>,
    by_kind: HashMap<usize, Arc<Vehicle>>,
}

impl Registry {
    pub fn upgrade(&self, item: u32) -> Option<&Upgrade> {
        self.upgrades.iter().find(|upgrade| upgrade.item == item)
    }

    /// `VehicleDataLoader.get`.
    pub fn vehicle(&self, kind: usize) -> Arc<Vehicle> {
        self.by_kind.get(&kind).unwrap_or(&EMPTY).clone()
    }

    /// `getTotalUpgrade` over the stacks in the upgrade slots: first what takes away, then what adds.
    pub fn total<'a>(&self, stacks: impl Iterator<Item = &'a ItemStack> + Clone, stat: Stat) -> f32 {
        let changes = || stacks.clone().filter_map(|stack| self.upgrade(stack.item)).map(|upgrade| upgrade.get(stat));
        let kept = changes().filter(|change| *change < 0.0).fold(1.0, |value: f32, change| value * (change + 1.0));
        changes().filter(|change| *change > 0.0).fold(kept, |value, change| value + change).max(0.0)
    }
}

static REGISTRY: LazyLock<RwLock<Arc<Registry>>> = LazyLock::new(RwLock::default);

pub fn current() -> Arc<Registry> {
    REGISTRY.read().expect("the aircraft lock is never poisoned").clone()
}

/// The files of a folder that hold JSON, by id, in the order of `SimpleJsonResourceReloadListener`'s `HashMap`.
fn files(resources: &Resources, folder: &str, thread: &str) -> Vec<(String, JsonElement)> {
    let mut parsed = Vec::new();
    for (location, resource) in resources.list(folder, SUFFIX, thread) {
        let Some(id) = location.strip(folder, SUFFIX) else {
            continue;
        };
        let json = resource.bytes().map_err(|error| error.to_string()).and_then(|bytes| parse_strict(&String::from_utf8_lossy(&bytes)).map_err(|error| error.cause()));
        match json {
            Ok(json) => parsed.push((id, json)),
            Err(problem) => log::error_from(thread, &format!("Couldn't parse data file '{id}' from '{location}'\n{problem}")),
        }
    }
    ordered(parsed)
}

fn ordered<T>(entries: Vec<(String, T)>) -> Vec<(String, T)> {
    let hashes: Vec<i32> = entries.iter().map(|(id, _)| identifier_hash(id)).collect();
    let mut entries: Vec<Option<(String, T)>> = entries.into_iter().map(Some).collect();
    hash_map_order(&hashes).into_iter().filter_map(|index| entries[index].take()).collect()
}

/// Both reload listeners.
pub fn load(resources: &Resources, thread: &str) {
    let items = registry(ITEMS);
    let mut upgrades = Vec::new();
    for (id, json) in files(resources, UPGRADES, thread) {
        let Some(item) = items.and_then(|items| items.id_of(&id)).and_then(|item| u32::try_from(item).ok()) else {
            log::error_from(thread, &format!("There is no item {id} to make it an upgrade!"));
            continue;
        };
        match Upgrade::read(item, &json) {
            Ok(upgrade) => upgrades.push(upgrade),
            Err(problem) => log::error_from(thread, &format!("Parsing error on aircraft upgrade {id}: {problem}")),
        }
    }
    let mut vehicles = Vec::new();
    for (id, json) in files(resources, VEHICLES, thread) {
        match Vehicle::read(&json) {
            Ok(vehicle) => vehicles.push((id, Arc::new(vehicle))),
            Err(problem) => log::error_from(thread, &format!("Parsing error on aircraft {id}: {problem}")),
        }
    }
    let vehicles = ordered(vehicles);
    let by_kind = entity_types().iter().enumerate().filter_map(|(kind, known)| vehicles.iter().find(|(id, _)| id == known.name).map(|(_, vehicle)| (kind, vehicle.clone()))).collect();
    *REGISTRY.write().expect("the aircraft lock is never poisoned") = Arc::new(Registry { vehicles, upgrades, by_kind });
}

#[cfg(test)]
mod tests {
    use calcite_items::Patch;

    use super::*;

    const PLANE: &str = r#"{
        "properties": {"fuel": 1.25, "lift": 0.15},
        "inventorySlots": [
            {"type": "booster", "x": 17, "y": 66},
            {"type": "weapon", "x": 50, "y": 24},
            {"type": "boiler", "x": 17, "y": 40},
            {"type": "inventory", "x": 98, "y": 18, "cols": 2, "rows": 3},
            {"type": "inventory", "x": -62, "y": 200, "boxed": true}
        ],
        "weaponMounts": [{"DROP": [{"x": 1.5, "y": 2, "yaw": 90, "blocking": true}]}],
        "passengerPositions": [[{"x": 0.5, "y": 0.375, "z": -0.6}], [{"x": 1}, {"x": 2, "yaw": 180, "posture": "crouching"}]],
        "boundingBoxes": [{"width": 1, "height": 0.7, "x": 0.75}]
    }"#;

    fn plane() -> Vehicle {
        Vehicle::read(&parse_strict(PLANE).expect("it is JSON")).expect("the aircraft reads")
    }

    #[test]
    fn slots_go_down_each_column() {
        let plane = plane();
        assert_eq!(plane.slots.len(), 10);
        assert_eq!([3, 4, 6].map(|slot| (plane.slots[slot].x, plane.slots[slot].y)), [(98, 18), (98, 36), (116, 18)]);
        assert_eq!(plane.rectangles, [[-70, 192, 32, 32]]);
        assert_eq!((plane.last_sync_index(), plane.menu_height()), (2, 84));
    }

    #[test]
    fn stats_left_out_have_their_defaults() {
        let plane = plane();
        assert_eq!([Stat::Fuel, Stat::Lift, Stat::Mass, Stat::Hud, Stat::EngineSpeed].map(|stat| plane.base(stat)), [1.25, 0.15, 1.0, -1.0, 0.0]);
        assert_eq!(EMPTY.base(Stat::Mass), 0.0);
    }

    #[test]
    fn seats_depend_on_the_highest_seat_in_use() {
        let plane = plane();
        assert_eq!(plane.capacity(), 2);
        assert_eq!(plane.seat(1, 0).map(|seat| seat.position), Some([0.5, 0.375, -0.6]));
        assert_eq!(plane.seat(2, 1).map(|seat| (seat.position, seat.posture)), Some(([2.0, 0.0, 0.0], Posture::Crouching)));
        assert_eq!((plane.seat(0, 0), plane.seat(1, 1), plane.seat(3, 0)), (None, None, None));
    }

    #[test]
    fn mounts_belong_to_their_weapon_slot() {
        let plane = plane();
        let mounts = plane.mounts_of(1, MountType::Drop);
        assert_eq!((mounts.len(), mounts[0].blocking, mounts[0].transform.shift), (1, true, [1.5, 2.0, 0.0]));
        assert!(plane.mounts_of(1, MountType::Front).is_empty() && plane.mounts_of(0, MountType::Drop).is_empty());
    }

    #[test]
    fn unknown_slots_and_postures_are_refused() {
        for (from, to) in [("\"boiler\"", "\"fridge\""), ("crouching", "lying"), ("\"properties\"", "\"stats\"")] {
            let broken = parse_strict(&PLANE.replace(from, to)).expect("it is JSON");
            assert!(Vehicle::read(&broken).is_err(), "{to}");
        }
    }

    #[test]
    fn upgrades_multiply_down_and_then_add_up() {
        let upgrade = |item: u32, text: &str| Upgrade::read(item, &parse_strict(text).expect("it is JSON")).expect("the upgrade reads");
        let registry = Registry {
            upgrades: vec![upgrade(1, r#"{"fuel": -0.75, "engineSpeed": -0.2, "shine": 3}"#), upgrade(2, r#"{"fuel": 0.5}"#), upgrade(3, r#"{"wind": -1.0}"#)],
            ..Registry::default()
        };
        let stacks = [1, 2, 1, 9].map(|item| ItemStack::new(item, 1, Patch::default()));
        assert_eq!(registry.total(stacks.iter(), Stat::Fuel), 0.25 * 0.25 + 0.5);
        assert_eq!(registry.total(stacks.iter(), Stat::Mass), 1.0);
        assert_eq!(registry.total([ItemStack::new(3, 1, Patch::default())].iter(), Stat::Wind), 0.0);
        assert_eq!(registry.upgrades[0].stats.len(), 2);
    }
}
