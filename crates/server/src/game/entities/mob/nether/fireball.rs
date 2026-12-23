use calcite_data::entity_type_id;

pub const SMALL_FIREBALL: &str = "minecraft:small_fireball";
pub const LARGE_FIREBALL: &str = "minecraft:fireball";
const NEAR: f64 = 1.0e-5_f32 as f64;

pub struct Fireball {
    pub kind: usize,
    pub position: [f64; 3],
    pub direction: [f64; 3],
    pub rotation: [f32; 2],
    pub explosion_power: Option<i8>,
    pub dangerous: bool,
    /// Friends & Foes' `WildfireShieldDebrisEntity`: a small fireball that spares the wildfire's allies and rings out.
    pub wildfire_debris: bool,
}

impl Fireball {
    pub fn new(name: &str, position: [f64; 3], direction: [f64; 3], rotation: [f32; 2]) -> Option<Fireball> {
        Some(Fireball { kind: entity_type_id(name)?, position, direction, rotation, explosion_power: None, dangerous: false, wildfire_debris: false })
    }

    pub fn wildfire_debris(self) -> Fireball {
        Fireball { wildfire_debris: true, ..self }
    }

    pub fn movement(&self, acceleration: f64) -> [f64; 3] {
        let [x, y, z] = self.direction;
        let length = (x * x + y * y + z * z).sqrt();
        if length < NEAR {
            return [0.0; 3];
        }
        [x / length * acceleration, y / length * acceleration, z / length * acceleration]
    }
}
