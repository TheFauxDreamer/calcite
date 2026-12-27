use calcite_data::packets::play::clientbound;

use super::interaction::pack_position;
use crate::write_varint;
use crate::writer::PacketWriter;

const DEFAULT_RANDOMIZATION: i32 = 0;
const ALTERNATIVE_RANDOMIZATION: i32 = 1;
/// `ExtendedBlockParticleOptionStreamCodec.PACKET_MARKER`.
const EXTENDED_MARKER: i32 = -1;
const ALTERNATIVE_WITH_SPEED_RANDOMIZATION: i32 = 2;

pub struct BlockParticles {
    pub particle: i32,
    pub state: i32,
    /// The block Fabric API tells its clients the particles come from, so they take on its tint.
    pub block: Option<[i32; 3]>,
    pub position: [f64; 3],
    pub spread: [f32; 3],
    pub speed: f32,
    pub count: i32,
}

pub struct Particles<'a> {
    pub particle: &'a [u8],
    pub override_limiter: bool,
    pub position: [f64; 3],
    pub spread: [f32; 3],
    pub speed: f32,
    pub count: i32,
    pub always_show: bool,
}

pub fn block_particles(particles: &BlockParticles) -> Vec<u8> {
    let mut particle = Vec::new();
    write_varint(&mut particle, particles.particle);
    if particles.block.is_some() {
        write_varint(&mut particle, EXTENDED_MARKER);
    }
    write_varint(&mut particle, particles.state);
    if let Some(block) = particles.block {
        particle.extend_from_slice(&pack_position(block).to_be_bytes());
    }
    level_particles(&Particles {
        particle: &particle,
        override_limiter: false,
        position: particles.position,
        spread: particles.spread,
        speed: particles.speed,
        count: particles.count,
        always_show: false,
    })
}

pub fn level_particles(particles: &Particles) -> Vec<u8> {
    let [x, y, z] = particles.position;
    let [dx, dy, dz] = particles.spread;
    PacketWriter::new(clientbound::LEVEL_PARTICLES)
        .bytes(particles.particle)
        .bool(particles.override_limiter)
        .bool(particles.always_show)
        .f64(x)
        .f64(y)
        .f64(z)
        .f32(dx)
        .f32(dy)
        .f32(dz)
        .f32(particles.speed)
        .f32(particles.speed)
        .f32(particles.speed)
        .varint(particles.count)
        .varint(DEFAULT_RANDOMIZATION)
        .finish()
}

pub struct SimpleParticles {
    pub particle: i32,
    pub position: [f64; 3],
    pub spread: [f32; 3],
    pub speed: [f32; 3],
    pub count: i32,
}

pub fn simple_particles(particles: &SimpleParticles) -> Vec<u8> {
    particles_randomized(particles, &[], DEFAULT_RANDOMIZATION)
}

pub fn alternative_particles(particles: &SimpleParticles) -> Vec<u8> {
    particles_randomized(particles, &[], ALTERNATIVE_RANDOMIZATION)
}

pub fn speed_particles(particles: &SimpleParticles, options: &[u8]) -> Vec<u8> {
    particles_randomized(particles, options, ALTERNATIVE_WITH_SPEED_RANDOMIZATION)
}

fn particles_randomized(particles: &SimpleParticles, options: &[u8], randomization: i32) -> Vec<u8> {
    let [x, y, z] = particles.position;
    let [dx, dy, dz] = particles.spread;
    let [sx, sy, sz] = particles.speed;
    PacketWriter::new(clientbound::LEVEL_PARTICLES)
        .varint(particles.particle)
        .bytes(options)
        .bool(false)
        .bool(false)
        .f64(x)
        .f64(y)
        .f64(z)
        .f32(dx)
        .f32(dy)
        .f32(dz)
        .f32(sx)
        .f32(sy)
        .f32(sz)
        .varint(particles.count)
        .varint(randomization)
        .finish()
}
