use calcite_data::DimensionType;
use calcite_world::Weather;

const END: &str = "minecraft:the_end";
const THUNDERING_LEVEL: f64 = 0.9;
const RAINING_LEVEL: f64 = 0.2;

pub struct LevelWeather {
    pub can_have_weather: bool,
    pub rain: f32,
    pub old_rain: f32,
    pub thunder: f32,
    pub old_thunder: f32,
}

fn lerp(delta: f32, start: f32, end: f32) -> f32 {
    start + delta * (end - start)
}

impl LevelWeather {
    pub fn new(name: &str, dimension_type: &DimensionType, weather: &Weather) -> LevelWeather {
        let can_have_weather = dimension_type.has_skylight && !dimension_type.has_ceiling && name != END;
        let rain = if can_have_weather && weather.raining() { 1.0 } else { 0.0 };
        let thunder = if rain > 0.0 && weather.thundering() { 1.0 } else { 0.0 };
        LevelWeather {
            can_have_weather,
            rain,
            old_rain: 0.0,
            thunder,
            old_thunder: 0.0,
        }
    }

    pub fn rain_level(&self) -> f32 {
        lerp(1.0, self.old_rain, self.rain)
    }

    pub fn thunder_level(&self) -> f32 {
        lerp(1.0, self.old_thunder, self.thunder) * self.rain_level()
    }

    /// `getRainLevel(0)` and `getThunderLevel(0)`: how it was a tick ago.
    pub fn before(&self) -> (f32, f32) {
        (self.old_rain, self.old_thunder * self.old_rain)
    }

    pub fn is_raining(&self) -> bool {
        self.can_have_weather && f64::from(self.rain_level()) > RAINING_LEVEL
    }

    pub fn is_thundering(&self) -> bool {
        self.can_have_weather && f64::from(self.thunder_level()) > THUNDERING_LEVEL
    }
}
