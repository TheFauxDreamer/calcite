use super::Y_SPACING;

pub const CANDIDATES: usize = 12;
const LAYERS: usize = 16;
const ORDER_BITS: u32 = 4;
const LAST_ORDER: usize = (1 << ORDER_BITS) - 1;

const _: () = assert!(Y_SPACING as usize <= LAYERS);

type Layers = [u32; LAYERS];

#[derive(Default)]
pub struct Nearest {
    across: [i32; CANDIDATES],
    above: [i32; CANDIDATES],
    two: [Layers; 2],
}

pub fn order_of(key: u32) -> usize {
    LAST_ORDER - (key as usize & LAST_ORDER)
}

impl Nearest {
    pub fn rank(&mut self, across: [i32; CANDIDATES], above: [i32; CANDIDATES]) {
        self.across = across;
        self.above = above;
        #[cfg(target_arch = "x86_64")]
        if let Some(avx2) = fearless_simd::Level::new().as_avx2() {
            self.two = nearest_wide(avx2, &across, &above);
            return;
        }
        self.two = nearest(&across, &above);
    }

    #[inline(always)]
    pub fn two(&self, layer: i32) -> [u32; 2] {
        self.two.map(|keys| keys[layer as usize])
    }

    pub fn after(&self, key: u32, layer: i32) -> u32 {
        (0..CANDIDATES).map(|order| key_at(self.across[order], self.above[order], order, layer)).filter(|&other| other > key).min().unwrap_or(u32::MAX)
    }
}

#[inline(always)]
fn key_at(across: i32, above: i32, order: usize, layer: i32) -> u32 {
    let up = above.wrapping_sub(layer);
    (across.wrapping_add(up.wrapping_mul(up)) as u32) << ORDER_BITS | (LAST_ORDER - order) as u32
}

#[inline(always)]
fn nearest(across: &[i32; CANDIDATES], above: &[i32; CANDIDATES]) -> [Layers; 2] {
    let (mut first, mut second) = ([u32::MAX; LAYERS], [u32::MAX; LAYERS]);
    for order in 0..CANDIDATES {
        for layer in 0..LAYERS {
            let key = key_at(across[order], above[order], order, layer as i32);
            second[layer] = second[layer].min(first[layer].max(key));
            first[layer] = first[layer].min(key);
        }
    }
    [first, second]
}

#[cfg(target_arch = "x86_64")]
fearless_simd::kernel!(
    fn nearest_wide(_avx2: Avx2, across: &[i32; CANDIDATES], above: &[i32; CANDIDATES]) -> [Layers; 2] {
        nearest(across, above)
    }
);
