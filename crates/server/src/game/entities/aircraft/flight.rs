//! How an aircraft flies with no player in the pilot's seat: `AircraftEntity`, `AirplaneEntity`, `Rotorcraft` and the
//! seven aircraft. No one presses a key then, so whatever only keys change is left out.

use calcite_math::JavaFloat;

use super::engine::{engine_power, engine_target, set_engine_target};
use super::seats::level_direction;
use super::{Properties, boost_left, own, own_mut, pilot};
use crate::game::entities::entity::Entity;
use crate::modded::aircraft::Model;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::Stat;
use crate::modded::aircraft::matrix::Matrix3;
use crate::physics::Aabb;
use crate::world::Level;

type Vec3 = [f64; 3];

const GRAVITY: f32 = -0.04;
const BUOYANCY: f32 = 0.04;
const LAVA_GRAVITY: f32 = 0.125;
const WATER_GRAVITY: f32 = 0.25;
const EMPTY_GROUND_DECAY: f32 = 0.75;
const LANDING_EASE: f32 = 0.9;
const WIND_PUSH: f32 = 0.005;
const WIND_LAYERS: usize = 5;
const WIND_LAYER_SPEED: f64 = 1.3;
const WIND_PERIODS: [f64; 2] = [20.0, 21.0];
const LIFT_SPEED: f64 = 10.0;
const THRUST_SCALE: f32 = 1.25;
const TOP_SPEED: f32 = 500.0;
const TOP_SPEED_EASE: f64 = 0.25;
const TICKS: f64 = 20.0;
const TAXI_THRUST: f32 = 0.75;
const GYRODYNE_SLOWING: f32 = 0.035;
const MAX_HEAD_TURN: f32 = 60.0;
const BOOST_THRUST: f32 = 0.05;
const NO_LENGTH: f64 = 1.0e-5_f32 as f64;
const FLUID_MARGIN: f64 = 0.001;

fn length([x, y, z]: Vec3) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

fn normalized(vector: Vec3) -> Vec3 {
    let length = length(vector);
    if length < NO_LENGTH { [0.0; 3] } else { vector.map(|axis| axis / length) }
}

fn dot(first: Vec3, second: Vec3) -> f64 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn add(first: Vec3, second: Vec3) -> Vec3 {
    [0, 1, 2].map(|axis| first[axis] + second[axis])
}

fn scaled(vector: Vec3, scale: f64) -> Vec3 {
    vector.map(|axis| axis * scale)
}

fn lerp(from: Vec3, to: Vec3, amount: f64) -> Vec3 {
    [0, 1, 2].map(|axis| from[axis] + amount * (to[axis] - from[axis]))
}

fn wide(vector: [f32; 3]) -> Vec3 {
    vector.map(f64::from)
}

fn set_delta(entity: &mut Entity, delta: Vec3) {
    if delta.iter().all(|axis| axis.is_finite()) {
        entity.body.delta = delta;
    }
}

fn push(entity: &mut Entity, push: Vec3) {
    set_delta(entity, add(entity.body.delta, push));
}

fn set_yaw(entity: &mut Entity, yaw: f32) {
    if yaw.is_finite() {
        entity.body.rotation[0] = yaw;
    }
}

/// `setXRot`, which takes whole turns off before it clamps.
fn set_pitch(entity: &mut Entity, pitch: f32) {
    let pitch = pitch - ((f64::from((pitch + 180.0) / 360.0)).floor() * 360.0) as f32;
    if pitch.is_finite() {
        entity.body.rotation[1] = crate::game::entities::entity::pitch(pitch);
    }
}

fn airplane(model: Model) -> bool {
    matches!(model, Model::Biplane | Model::BambooHopper)
}

/// `getForwardDirection`.
pub fn forward(entity: &Entity) -> [f32; 3] {
    let [yaw, pitch] = entity.body.rotation;
    if airplane(own(entity).model) { Matrix3::turned([yaw, pitch, 0.0]).transform([0.0, 0.0, 1.0]) } else { level_direction(yaw, false) }
}

/// `getLiftEfficiency`: an airplane is carried by its speed along its nose.
fn lift_efficiency(entity: &Entity, properties: &Properties, direction: Vec3, speed_factor: f64) -> f64 {
    let velocity = entity.body.delta;
    let speed = 0.0_f64.java_max(dot(direction, velocity));
    let alignment = dot(direction, normalized(velocity)).java_clamp(0.0, 1.0);
    1.0_f64.java_min(speed * f64::from(properties.get(Stat::Lift)) * LIFT_SPEED * speed_factor) * alignment
}

/// `getVehicleGravity`.
fn gravity(entity: &mut Entity, properties: &Properties, level: &Level) -> f32 {
    match own(entity).model {
        Model::Airship | Model::CargoAirship | Model::Warship | Model::Quadrocopter if entity.in_water() => BUOYANCY,
        Model::Biplane => airplane_gravity(entity, properties),
        Model::BambooHopper => {
            let depth = fluid_depth(entity, level);
            if depth > 0.0 { BUOYANCY * depth } else { airplane_gravity(entity, properties) }
        }
        _ => (1.0 - engine_power(entity)) * GRAVITY,
    }
}

fn airplane_gravity(entity: &Entity, properties: &Properties) -> f32 {
    let direction = wide(forward(entity));
    let lift = lift_efficiency(entity, properties, direction, 1.0 - direction[1].abs());
    ((1.0 - lift) * f64::from(GRAVITY)) as f32
}

/// The bamboo hopper's `calculateFluidHeight`: how deep its floats are in any fluid.
fn fluid_depth(entity: &Entity, level: &Level) -> f32 {
    let Aabb { min, max } = entity.bounding_box().inflate([-FLUID_MARGIN; 3]);
    let from = min.map(calcite_java::mth::floor);
    let to = max.map(calcite_java::mth::ceil_double);
    if !level.has_chunks_at(from, to.map(|axis| axis - 1)) {
        return 0.0;
    }
    let mut depth = 0.0_f64;
    for x in from[0]..to[0] {
        for y in from[1]..to[1] {
            for z in from[2]..to[2] {
                let fluid = level.fluid([x, y, z]);
                if fluid.is_empty() {
                    continue;
                }
                let surface = f64::from(y) + f64::from(level.fluid_height(fluid, [x, y, z]));
                if surface >= min[1] {
                    depth = depth.max(surface - min[1]);
                }
            }
        }
    }
    depth as f32
}

/// `getGlideAcceleration`: speed from height lost, or height from speed.
fn glide(entity: &mut Entity, properties: &Properties, level: &Level, direction: Vec3, fallen: f32) -> f64 {
    let gained = f64::from(fallen) * f64::from(properties.get(Stat::GlideFactor)) * (1.0 - direction[1].abs());
    if !airplane(own(entity).model) {
        return gained;
    }
    let limit = 0.0_f64.java_max(f64::from(-gravity(entity, properties, level))) * direction[1].abs();
    gained.java_clamp(-limit, limit)
}

/// `convertPower`: the aircraft's speed turns toward where it points.
fn convert_power(entity: &mut Entity, properties: &Properties, direction: Vec3) {
    let model = own(entity).model;
    if model == Model::Quadrocopter {
        return;
    }
    let delta = entity.body.delta;
    let velocity = if airplane(model) { delta } else { [delta[0], delta[1] * 0.0, delta[2]] };
    let along = normalized(velocity);
    let drag = dot(direction, along).abs();
    let lift = properties.get(Stat::Lift);
    let lift = if airplane(model) { (f64::from(lift) * lift_efficiency(entity, properties, direction, 1.0)) as f32 } else { lift };
    let friction = f64::from(properties.get(Stat::Friction));
    let turned = scaled(lerp(along, direction, f64::from(lift)), length(velocity) * (drag * friction + (1.0 - friction)));
    set_delta(entity, if airplane(model) { turned } else { [turned[0], delta[1], turned[2]] });
}

fn ground_decay(properties: &Properties, gravity: f32) -> f32 {
    let weight = (gravity / GRAVITY).java_clamp(0.0, 1.0);
    let upgrade = 1.0_f32.java_min(properties.get(Stat::Acceleration) * 0.5);
    (properties.get(Stat::GroundFriction) * weight + (1.0 - weight)) * (1.0 - upgrade) + upgrade
}

fn apply_friction(entity: &mut Entity, properties: &Properties, level: &Level) {
    let mut decay = 1.0 - properties.get(Stat::Friction);
    let full = gravity(entity, properties, level);
    let mut gravity = full;
    if entity.in_lava() {
        gravity *= LAVA_GRAVITY;
        decay = properties.get(Stat::LavaFriction);
    } else if entity.in_water() {
        gravity *= WATER_GRAVITY;
        decay = properties.get(Stat::WaterFriction);
    } else if entity.body.on_ground {
        decay = if entity.passengers.is_empty() { EMPTY_GROUND_DECAY } else { ground_decay(properties, full) };
    }
    let [x, y, z] = entity.body.delta;
    let (horizontal, vertical, decay) = (f64::from(properties.get(Stat::HorizontalDecay)), f64::from(properties.get(Stat::VerticalDecay)), f64::from(decay));
    set_delta(entity, [x * decay * horizontal, y * decay * vertical + f64::from(gravity), z * decay * horizontal]);
}

fn cos_noise(mut time: f64) -> f64 {
    let mut value = 0.0;
    for _ in 0..WIND_LAYERS {
        value += calcite_math::cos(time);
        time *= WIND_LAYER_SPEED;
    }
    value
}

/// `getWindEffect`. The mod has its rain and thunder the wrong way round, each with the other's strength.
fn wind(entity: &Entity, properties: &Properties, level: &Level) -> [f32; 2] {
    let (rain, thunder) = level.weather.before();
    let config = config();
    let weather = (f64::from(config.wind_clear_weather) + length(entity.body.delta) + f64::from(rain * config.wind_thunder_weather) + f64::from(thunder * config.wind_rain_weather)) as f32;
    let strength = weather * properties.get(Stat::Wind);
    let mass = f64::from(properties.get(Stat::Mass));
    WIND_PERIODS.map(|period| (cos_noise(f64::from(entity.tick_count) / period / mass) * f64::from(strength)) as f32)
}

fn settle_pitch(entity: &mut Entity, properties: &Properties) {
    let ground = properties.get(Stat::GroundPitch);
    set_pitch(entity, (entity.body.rotation[1] + ground) * LANDING_EASE - ground);
}

/// `updateVelocity`.
pub fn update_velocity(entity: &mut Entity, properties: &Properties, level: &Level) {
    let direction = wide(forward(entity));
    let glide_y = own(entity).glide_y;
    let fallen = (glide_y - entity.body.position[1]) as f32;
    if glide_y != 0.0 && properties.get(Stat::GlideFactor) > 0.0 && fallen != 0.0 {
        let gained = glide(entity, properties, level, direction, fallen);
        push(entity, scaled(direction, gained));
    }
    own_mut(entity).glide_y = f64::from(entity.body.position[1] as f32);
    convert_power(entity, properties, direction);
    apply_friction(entity, properties, level);
    if entity.body.on_ground {
        settle_pitch(entity, properties);
    } else if !entity.in_water() {
        let [x, z] = wind(entity, properties, level);
        set_pitch(entity, entity.body.rotation[1] + x);
        set_yaw(entity, entity.body.rotation[0] + z);
        push(entity, [f64::from(x * WIND_PUSH), 0.0, f64::from(z * WIND_PUSH)]);
    }
    if own(entity).model == Model::BambooHopper && entity.in_water() {
        settle_pitch(entity, properties);
    }
}

/// `applyBoost`: the rockets' push while they burn.
pub fn apply_boost(entity: &mut Entity) {
    let thrust = BOOST_THRUST * boost_left(&entity.data) as f32 / 100.0;
    let direction = forward(entity);
    push(entity, wide(direction.map(|axis| axis * thrust)));
}

fn level_out(entity: &mut Entity, properties: &Properties) {
    if !entity.body.on_ground {
        set_pitch(entity, entity.body.rotation[1]);
    }
    set_pitch(entity, entity.body.rotation[1] * (1.0 - properties.additive(Stat::Stabilizer)));
}

/// `updateController`, with no keys pressed.
pub fn update_controller(entity: &mut Entity, properties: &Properties) {
    match own(entity).model {
        Model::Airship | Model::CargoAirship | Model::Warship => level_out(entity, properties),
        Model::Biplane | Model::BambooHopper => fly_airplane(entity, properties),
        Model::Gyrodyne => fly_gyrodyne(entity, properties),
        Model::Quadrocopter => {
            level_out(entity, properties);
            if pilot(entity).is_some() {
                face_with_pilot(entity, properties);
            }
        }
    }
}

fn face_with_pilot(entity: &mut Entity, properties: &Properties) {
    let mut turn = own(entity).crew.pilot_head - entity.body.rotation[0];
    if turn > 180.0 {
        turn -= 360.0;
    } else if turn < -180.0 {
        turn += 360.0;
    }
    turn *= properties.get(Stat::YawSpeed);
    if turn.abs() < MAX_HEAD_TURN {
        set_yaw(entity, entity.body.rotation[0] + turn);
    }
}

fn fly_airplane(entity: &mut Entity, properties: &Properties) {
    if entity.passengers.is_empty() {
        return;
    }
    level_out(entity, properties);
    let direction = forward(entity);
    if entity.body.on_ground && f64::from(engine_target(entity)) < 1.0 {
        return;
    }
    let speed = properties.get(Stat::EngineSpeed);
    let power = f64::from(engine_power(entity));
    let mut thrust = (calcite_math::pow(power, 2.0) * f64::from(speed) * f64::from(THRUST_SCALE)) as f32;
    let top = speed * TOP_SPEED;
    if top > 0.0 {
        let forward_speed = 0.0_f64.java_max(dot(entity.body.delta, wide(direction))) * TICKS;
        thrust *= ((1.0 - forward_speed / f64::from(top)) / TOP_SPEED_EASE).java_clamp(0.0, 1.0) as f32;
    }
    if entity.body.on_ground {
        thrust *= TAXI_THRUST;
    }
    push(entity, wide(direction.map(|axis| axis * thrust)));
}

fn fly_gyrodyne(entity: &mut Entity, properties: &Properties) {
    level_out(entity, properties);
    if engine_target(entity) < 1.0 {
        let target = engine_target(entity) - GYRODYNE_SLOWING;
        set_engine_target(entity, 0.0_f32.java_max(1.0_f32.java_min(target)));
    }
    if entity.body.on_ground && f64::from(engine_target(entity)) < 1.0 {
        return;
    }
    let direction = forward(entity);
    let sin = calcite_java::mth::sin(f64::from(entity.body.rotation[1] * (std::f32::consts::PI / 180.0)));
    let power = f64::from(engine_power(entity));
    let thrust = (calcite_math::pow(power, 2.0) * f64::from(properties.get(Stat::EngineSpeed))) as f32 * sin;
    push(entity, wide(direction.map(|axis| axis * thrust)));
}
