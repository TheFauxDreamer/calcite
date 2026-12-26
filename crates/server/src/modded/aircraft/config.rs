//! `config/immersive_aircraft.json` (`JsonConfig`, `Config`): read once at startup with Gson and written back. A file of
//! another version is replaced by the defaults; one that does not read is left as it is and the defaults are used.

use std::path::Path;
use std::sync::OnceLock;

use calcite_java::float_to_string;
use calcite_java::gson::push_string;
use calcite_java::json::{JsonElement, parse_lenient};

const ID: &str = "immersive_aircraft";
/// The name a config has when its file gives none.
const UNNAMED: &str = "default";
const VERSION: i32 = 1;

static CONFIG: OnceLock<Config> = OnceLock::new();

/// A config map, in the file's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Table<T>(pub Vec<(String, T)>);

impl<T> Table<T> {
    fn of<const N: usize>(entries: [(&str, T); N]) -> Table<T> {
        Table(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
    }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(known, _)| known == key).map(|(_, value)| value)
    }
}

/// How Gson reads and writes a field's type.
trait Setting: Sized {
    fn read(value: &JsonElement) -> Result<Self, String>;
    fn write(&self, out: &mut String);
    /// What a `null` in the file leaves, where the field takes one.
    fn null() -> Option<Self> {
        None
    }
}

impl Setting for bool {
    fn read(value: &JsonElement) -> Result<bool, String> {
        match value {
            JsonElement::Bool(flag) => Ok(*flag),
            JsonElement::String(text) => Ok(text.eq_ignore_ascii_case("true")),
            other => Err(format!("Expected a boolean but was {other}")),
        }
    }

    fn write(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" });
    }
}

impl Setting for i32 {
    fn read(value: &JsonElement) -> Result<i32, String> {
        let (JsonElement::Number(text) | JsonElement::String(text)) = value else {
            return Err(format!("Expected an int but was {value}"));
        };
        let whole = || text.parse::<f64>().ok().filter(|number| number.fract() == 0.0 && f64::from(*number as i32) == *number).map(|number| number as i32);
        text.parse().ok().or_else(whole).ok_or_else(|| format!("java.lang.NumberFormatException: Expected an int but was {text}"))
    }

    fn write(&self, out: &mut String) {
        out.push_str(&self.to_string());
    }
}

impl Setting for f32 {
    fn read(value: &JsonElement) -> Result<f32, String> {
        let (JsonElement::Number(text) | JsonElement::String(text)) = value else {
            return Err(format!("Expected a double but was {value}"));
        };
        text.trim().parse::<f64>().map(|number| number as f32).map_err(|_| format!("java.lang.NumberFormatException: For input string: \"{text}\""))
    }

    fn write(&self, out: &mut String) {
        out.push_str(&float_to_string(*self));
    }
}

impl Setting for String {
    fn read(value: &JsonElement) -> Result<String, String> {
        match value {
            JsonElement::String(text) | JsonElement::Number(text) => Ok(text.clone()),
            JsonElement::Bool(flag) => Ok(flag.to_string()),
            other => Err(format!("Expected a string but was {other}")),
        }
    }

    fn write(&self, out: &mut String) {
        push_string(out, self, true);
    }
}

impl<T: Setting> Setting for Table<T> {
    fn read(value: &JsonElement) -> Result<Table<T>, String> {
        let members = value.members().ok_or_else(|| format!("Expected BEGIN_OBJECT but was {value}"))?;
        let mut entries = Vec::with_capacity(members.len());
        for (key, value) in members.iter().filter(|(_, value)| *value != JsonElement::Null) {
            entries.push((key.clone(), T::read(value)?));
        }
        Ok(Table(entries))
    }

    fn write(&self, out: &mut String) {
        if self.0.is_empty() {
            out.push_str("{}");
            return;
        }
        out.push('{');
        for (index, (key, value)) in self.0.iter().enumerate() {
            out.push_str(if index == 0 { "\n    " } else { ",\n    " });
            push_string(out, key, true);
            out.push_str(": ");
            value.write(out);
        }
        out.push_str("\n  }");
    }

    fn null() -> Option<Table<T>> {
        Some(Table(Vec::new()))
    }
}

macro_rules! settings {
    ($($field:ident $name:literal: $kind:ty = $default:expr;)*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Config {
            $(pub $field: $kind,)*
            version: i32,
            name: String,
        }

        impl Config {
            /// The defaults, for a config of this name.
            fn named(name: &str) -> Config {
                Config { $($field: $default,)* version: VERSION, name: name.to_owned() }
            }

            /// Gson's reading of the file over the defaults.
            fn read(text: &str) -> Result<Config, String> {
                let root = parse_lenient(text).map_err(|error| error.syntax_exception())?;
                let members = match &root {
                    JsonElement::Null => return Err("java.lang.NullPointerException: the file is empty".to_owned()),
                    other => other.members().ok_or_else(|| format!("com.google.gson.JsonSyntaxException: Expected BEGIN_OBJECT but was {other} at path $"))?,
                };
                let mut config = Config { version: 0, ..Config::named(UNNAMED) };
                for (key, value) in members {
                    match key.as_str() {
                        $($name => read_field(key, value, &mut config.$field)?,)*
                        "version" => read_field(key, value, &mut config.version)?,
                        "name" => read_field(key, value, &mut config.name)?,
                        _ => {}
                    }
                }
                Ok(config)
            }

            fn written(&self) -> String {
                let mut out = String::from("{\n");
                $(
                    out.push_str(concat!("  \"", $name, "\": "));
                    self.$field.write(&mut out);
                    out.push_str(",\n");
                )*
                out.push_str(&format!("  \"version\": {VERSION},\n  \"name\": "));
                self.name.write(&mut out);
                out.push_str("\n}");
                out
            }
        }
    };
}

fn read_field<T: Setting>(key: &str, value: &JsonElement, target: &mut T) -> Result<(), String> {
    if *value == JsonElement::Null {
        if let Some(null) = T::null() {
            *target = null;
        }
        return Ok(());
    }
    *target = T::read(value).map_err(|problem| format!("com.google.gson.JsonSyntaxException: {problem} at path $.{key}"))?;
    Ok(())
}

settings! {
    drops_for_non_player "enableDropsForNonPlayer": bool = true;
    crash_explosion "enableCrashExplosion": bool = true;
    crash_block_destruction "enableCrashBlockDestruction": bool = false;
    crash_fire "enableCrashFire": bool = false;
    crash_explosion_radius "crashExplosionRadius": f32 = 2.0;
    crash_damage "crashDamage": f32 = 2.0;
    prevent_kill_through_crash "preventKillThroughCrash": bool = true;
    health_bar_row "healthBarRow": i32 = 0;
    damage_per_health_point "damagePerHealthPoint": i32 = 30;
    separate_camera "separateCamera": bool = true;
    third_person_by_default "useThirdPersonByDefault": bool = true;
    trails "enableTrails": bool = true;
    render_distance "renderDistance": f32 = 192.0;
    fuel_consumption "fuelConsumption": f32 = 1.0;
    wind_clear_weather "windClearWeather": f32 = 1.0;
    wind_rain_weather "windRainWeather": f32 = 3.0;
    wind_thunder_weather "windThunderWeather": f32 = 3.0;
    repair_speed "repairSpeed": f32 = 0.025;
    repair_exhaustion "repairExhaustion": f32 = 0.5;
    collision_damage "collisionDamage": bool = true;
    collision_damage_multiplier "collisionDamageMultiplier": f32 = 40.0;
    burn_fuel_in_creative "burnFuelInCreative": bool = false;
    accept_vanilla_fuel "acceptVanillaFuel": bool = true;
    custom_keybind_system "useCustomKeybindSystem": bool = true;
    hotbar_engine_gauge "showHotbarEngineGauge": bool = true;
    weapons_are_destructive "weaponsAreDestructive": bool = false;
    drop_aircraft "dropAircraft": bool = true;
    drop_inventory "dropInventory": bool = true;
    drop_upgrades "dropUpgrades": bool = false;
    regenerate_every "regenerateHealthEveryNTicks": i32 = 0;
    shift_to_repair "requireShiftForRepair": bool = false;
    default_can_enter "defaultCanEnter": bool = true;
    can_enter "canEnter": Table<bool> = Table::of([("minecraft:player", false), ("#immersive_aircraft:water_animals", false)]);
    bomb_bay_entity "bombBayEntity": Table<String> = Table::of([("minecraft:egg", "minecraft:chicken".to_owned())]);
    rotary_cannon_damage "rotaryCannonDamage": f32 = 5.0;
    heavy_crossbow_velocity "heavyCrossBowVelocity": f32 = 3.0;
    fuel_list "fuelList": Table<i32> = Table::of([("minecraft:blaze_powder", 1200)]);
    fluid_fuel_list "fluidFuelList": Table<i32> = Table::of([]);
    valid_dimensions "validDimensions": Table<bool> = Table::of([("minecraft:overworld", true), ("minecraft:the_nether", true), ("minecraft:the_end", true)]);
    gunpowder_ammunition "gunpowderAmmunition": Table<i32> = Table::of([("minecraft:gunpowder", 100)]);
    arrow_ammunition "arrowAmmunition": Table<i32> = Table::of([("minecraft:arrow", 100), ("minecraft:tipped_arrow", 100), ("minecraft:spectral_arrow", 100)]);
    bomb_bay_ammunition "bombBayAmmunition": Table<i32> = Table::of([("minecraft:tnt", 100)]);
}

impl Config {
    fn save(&self, root: &Path) {
        let path = root.join(format!("config/{}.json", self.name));
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, self.written()));
        if let Err(error) = written {
            crate::log::error(&error.to_string());
        }
    }

    /// `isValidDimension`, for a level's id.
    pub fn valid_dimension(&self, level: &str) -> bool {
        self.valid_dimensions.get(level).copied().unwrap_or(true)
    }
}

/// `JsonConfig.loadOrCreate`, under the server folder.
pub fn load(root: &Path) {
    let defaults = Config::named(ID);
    let path = root.join(format!("config/{ID}.json"));
    let config = match std::fs::read(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            defaults.save(root);
            defaults
        }
        read => {
            let read = read.map_err(|error| error.to_string()).and_then(|bytes| Config::read(&String::from_utf8_lossy(&bytes)));
            match read {
                Ok(config) => {
                    let config = if config.version == VERSION { config } else { defaults };
                    config.save(root);
                    config
                }
                Err(problem) => {
                    crate::log::error(&format!("Failed to load config for '{ID}'! Default config is used for now. Delete the file to reset."));
                    crate::log::error(&problem);
                    defaults
                }
            }
        }
    };
    let _ = CONFIG.set(config);
}

/// The settings `load` read, or the defaults before it has.
pub fn config() -> &'static Config {
    CONFIG.get_or_init(|| Config::named(ID))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_written_as_gson_writes_it() {
        let written = Config::named(ID).written();
        assert!(written.starts_with("{\n  \"enableDropsForNonPlayer\": true,\n  \"enableCrashExplosion\": true,\n"));
        assert!(written.contains("\n  \"canEnter\": {\n    \"minecraft:player\": false,\n    \"#immersive_aircraft:water_animals\": false\n  },\n"));
        assert!(written.contains("\n  \"renderDistance\": 192.0,\n"));
        assert!(written.contains("\n  \"fluidFuelList\": {},\n"));
        assert!(written.ends_with("\n  \"version\": 1,\n  \"name\": \"immersive_aircraft\"\n}"));
        assert_eq!(Config::read(&written), Ok(Config::named(ID)));
    }

    #[test]
    fn settings_read_over_the_defaults() {
        let config = Config::read("{version: 1, // mine\n \"repairSpeed\": \"0.5\", \"damagePerHealthPoint\": 12.0, \"fuelList\": {\"minecraft:stick\": 7}, \"canEnter\": null}").expect("the file reads");
        assert_eq!((config.repair_speed, config.damage_per_health_point, config.name.as_str()), (0.5, 12, UNNAMED));
        assert_eq!((config.fuel_list.get("minecraft:stick"), config.fuel_list.get("minecraft:blaze_powder")), (Some(&7), None));
        assert!(config.can_enter.0.is_empty());
    }

    #[test]
    fn a_file_without_a_version_is_of_another_version() {
        assert_ne!(Config::read("{}").expect("the file reads").version, VERSION);
    }

    #[test]
    fn wrong_types_are_refused() {
        assert!(Config::read("{\"version\": 1, \"damagePerHealthPoint\": 1.5}").is_err());
        assert!(Config::read("{\"version\": 1, \"fuelList\": 3}").is_err());
        assert!(Config::read("").is_err());
        assert!(Config::read("[]").is_err());
    }

    #[test]
    fn dimensions_left_out_are_valid() {
        let config = Config::read("{\"validDimensions\": {\"minecraft:the_end\": false}}").expect("the file reads");
        assert_eq!((config.valid_dimension("minecraft:the_end"), config.valid_dimension("minecraft:overworld"), config.valid_dimension("aether:the_aether")), (false, true, true));
    }
}
