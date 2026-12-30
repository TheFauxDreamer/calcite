use calcite_random::RandomSource;

use crate::mth::{floor, smoothstep};

pub const GRADIENT: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];
pub(super) const ROUND_OFF: f64 = 33_554_432.0;
pub(super) const HALF_ROUND_OFF: f64 = f64::from_bits(0x416F_FFFF_FFFF_FFFF);

#[derive(Clone, Debug)]
pub struct GradientNoise {
    perms: [u8; 256],
    perms16: [u8; 512],
    pub(super) gradient_codes: [u8; 128],
    pub offset_x: f64,
    pub offset_y: f64,
    pub offset_z: f64,
    pub(super) floor_y0: i32,
    pub(super) relative_y0: f32,
    pub(super) alpha_y0: f32,
}

const GRADIENT_CODES: [u8; 16] = [0, 1, 8, 9, 4, 5, 6, 7, 2, 10, 3, 11, 0, 10, 1, 11];

#[repr(C, align(64))]
struct AlignedGradients([[f32; 4]; 16]);

const GRADIENT4: AlignedGradients = AlignedGradients([
    [1.0, 1.0, 0.0, 0.0],
    [-1.0, 1.0, 0.0, 0.0],
    [1.0, -1.0, 0.0, 0.0],
    [-1.0, -1.0, 0.0, 0.0],
    [1.0, 0.0, 1.0, 0.0],
    [-1.0, 0.0, 1.0, 0.0],
    [1.0, 0.0, -1.0, 0.0],
    [-1.0, 0.0, -1.0, 0.0],
    [0.0, 1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0, 0.0],
    [0.0, 1.0, -1.0, 0.0],
    [0.0, -1.0, -1.0, 0.0],
    [1.0, 1.0, 0.0, 0.0],
    [0.0, -1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0, 0.0],
    [0.0, -1.0, -1.0, 0.0],
]);

impl GradientNoise {
    pub fn new(random: &mut impl RandomSource) -> GradientNoise {
        GradientNoise::with_offset_scale(random, 256.0)
    }

    pub fn with_offset_scale(random: &mut impl RandomSource, scale: f64) -> GradientNoise {
        let offset_x = random.next_double() * scale;
        let offset_y = random.next_double() * scale;
        let offset_z = random.next_double() * scale;
        let mut perms = [0u8; 256];
        for (index, perm) in perms.iter_mut().enumerate() {
            *perm = index as u8;
        }
        for index in 0..256 {
            let offset = random.next_int_bounded(256 - index as i32) as usize;
            perms.swap(index, offset + index);
        }
        let mut perms16 = [0u8; 512];
        for i in 0..256 {
            let h = perms[i] & 15;
            perms16[i] = h;
            perms16[i + 256] = h;
        }
        let mut gradient_codes = [0u8; 128];
        for (index, codes) in gradient_codes.iter_mut().enumerate() {
            let code = |perm: u8| GRADIENT_CODES[usize::from(perm & 15)];
            *codes = code(perms[index]) | code(perms[index + 128]) << 4;
        }
        let floor_y0 = floor(offset_y);
        let relative_y0 = (offset_y - f64::from(floor_y0)) as f32;
        let alpha_y0 = smoothstep(relative_y0);
        GradientNoise {
            perms,
            perms16,
            gradient_codes,
            offset_x,
            offset_y,
            offset_z,
            floor_y0,
            relative_y0,
            alpha_y0,
        }
    }

    #[inline(always)]
    pub fn permute(&self, x: i32) -> i32 {
        i32::from(self.perms[(x & 0xFF) as usize])
    }

    #[inline(always)]
    pub(super) fn permute_byte(&self, x: u8) -> u8 {
        self.perms[usize::from(x)]
    }

    #[inline(always)]
    pub fn grad_index_sum(&self, xy_perm: usize, z_mod256: usize) -> usize {
        usize::from(self.perms16[xy_perm + z_mod256])
    }

    #[inline(always)]
    pub fn gradient(&self, x: i32) -> [f32; 3] {
        let [gx, gy, gz, _] = GRADIENT4.0[(self.permute(x) & 15) as usize];
        [gx, gy, gz]
    }
}

#[inline(always)]
pub fn wrap(x: f64) -> f64 {
    if (-HALF_ROUND_OFF..HALF_ROUND_OFF).contains(&x) {
        x
    } else {
        x - (x / ROUND_OFF + 0.5).floor() * ROUND_OFF
    }
}

#[inline(always)]
pub fn grad_dot(hash: i32, x: f32, y: f32, z: f32) -> f32 {
    let [gx, gy, gz, _] = GRADIENT4.0[(hash & 15) as usize];
    gx * x + gy * y + gz * z
}
