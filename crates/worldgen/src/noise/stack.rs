use crate::noise::gradient::GradientNoise;
#[cfg(target_arch = "x86_64")]
use crate::noise::{lanes, planes, points};
use crate::noise::volume::{NoiseScratch, VolumePoints};
use crate::volume::Volume;

pub const POINTS: usize = 16;
#[cfg(target_arch = "x86_64")]
const FEW_POINTS: usize = 4;

#[derive(Clone, Debug)]
pub struct Layer {
    pub noise: GradientNoise,
    pub frequency: f64,
    pub amplitude: f32,
    pub smear: Option<f64>,
}

impl Layer {
    #[inline(always)]
    fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        match self.smear {
            None => self.noise.perlin(x, y, z),
            Some(fudge) => self.noise.smeared(x, y, z, fudge),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct NoiseStack {
    pub layers: Vec<Layer>,
}

impl NoiseStack {
    pub fn add(&mut self, noise: GradientNoise, frequency: f64, amplitude: f32) {
        self.layers.push(Layer {
            noise,
            frequency,
            amplitude,
            smear: None,
        });
    }

    pub fn add_stack(&mut self, stack: NoiseStack, frequency: f64, amplitude: f32) {
        for layer in stack.layers {
            self.layers.push(Layer {
                frequency: layer.frequency * frequency,
                amplitude: layer.amplitude * amplitude,
                ..layer
            });
        }
    }

    #[inline]
    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for layer in &self.layers {
            let frequency = layer.frequency;
            value += layer.amplitude * layer.get(x * frequency, y * frequency, z * frequency);
        }
        value
    }

    #[inline]
    pub fn get_2d(&self, x: f64, z: f64) -> f32 {
        let mut value = 0.0f32;
        for layer in &self.layers {
            let frequency = layer.frequency;
            let sample = match layer.smear {
                None => layer.noise.perlin_y0(x * frequency, z * frequency),
                Some(fudge) => layer.noise.smeared(x * frequency, 0.0, z * frequency, fudge),
            };
            value += layer.amplitude * sample;
        }
        value
    }

    pub fn fill_points(&self, places: &[[f64; POINTS]; 2], out: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if out.len() > FEW_POINTS
            && let Some(avx2) = fearless_simd::Level::new().as_avx2()
        {
            let mut values = [0.0; POINTS];
            points::add_layers(avx2, &self.layers, places, &mut values);
            out.copy_from_slice(&values[..out.len()]);
            return;
        }
        for ((value, &x), &z) in out.iter_mut().zip(&places[0]).zip(&places[1]) {
            *value = self.get_2d(x, z);
        }
    }

    pub fn plane(&self, area: &Volume) -> Vec<f32> {
        let mut out = vec![0.0; area.len()];
        #[cfg(target_arch = "x86_64")]
        if area.size_z as usize == planes::SIDE
            && let Some(avx2) = fearless_simd::Level::new().as_avx2()
        {
            planes::add_layers(avx2, &self.layers, &mut out, area);
            return out;
        }
        self.fill_plane_by_cell(area, &mut out);
        out
    }

    fn fill_plane_by_cell(&self, area: &Volume, out: &mut [f32]) {
        for x in 0..area.size_x {
            for z in 0..area.size_z {
                out[area.index(x, 0, z)] = self.get_2d(f64::from(area.block_x(x)), f64::from(area.block_z(z)));
            }
        }
    }

    pub fn add_to_volume(
        &self,
        out: &mut [f32],
        points: &VolumePoints,
        [xz_scale, y_scale]: [f64; 2],
        amplitude: f32,
        scratch: &mut NoiseScratch,
    ) {
        #[cfg(target_arch = "x86_64")]
        if let Some(avx2) = fearless_simd::Level::new().as_avx2() {
            return lanes::add_layers(avx2, &self.layers, out, points, [xz_scale, y_scale], amplitude, &mut scratch.lanes);
        }
        self.add_to_volume_by_cell(out, points, [xz_scale, y_scale], amplitude, scratch);
    }

    fn add_to_volume_by_cell(
        &self,
        out: &mut [f32],
        points: &VolumePoints,
        [xz_scale, y_scale]: [f64; 2],
        amplitude: f32,
        scratch: &mut NoiseScratch,
    ) {
        for layer in &self.layers {
            let frequency = layer.frequency;
            let scale = [xz_scale * frequency, y_scale * frequency];
            let layer_amplitude = amplitude * layer.amplitude;
            match layer.smear {
                None => layer.noise.add_perlin_volume(out, points, scale, layer_amplitude, scratch),
                Some(fudge) => layer.noise.add_smeared_volume(out, points, scale, layer_amplitude, fudge, scratch),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::*;

    fn assert_same_bits(stack: &NoiseStack, volume: &Volume, mask: Option<&[bool]>, scale: [f64; 2]) {
        let points = VolumePoints { volume, mask };
        let mut fast = vec![0.0; volume.len()];
        let mut by_cell = vec![0.0; volume.len()];
        stack.add_to_volume(&mut fast, &points, scale, 1.5, &mut NoiseScratch::default());
        stack.add_to_volume_by_cell(&mut by_cell, &points, scale, 1.5, &mut NoiseScratch::default());
        for (index, (fast, by_cell)) in fast.iter().zip(&by_cell).enumerate() {
            if mask.is_none_or(|mask| mask[index]) {
                assert_eq!(fast.to_bits(), by_cell.to_bits(), "{volume:?} at {index}");
            }
        }
    }

    #[test]
    fn points_have_the_bits_of_single_points() {
        let mut random = LegacyRandom::new(17);
        let mut stack = NoiseStack::default();
        for octave in 0..8 {
            stack.add(GradientNoise::new(&mut random), 1.9f64.powi(octave), 0.6f32.powi(octave));
            stack.layers.push(Layer { noise: GradientNoise::new(&mut random), frequency: 0.4f64.powi(octave), amplitude: 1.3, smear: Some(0.2) });
        }
        for scale in [1.0, 300.0, 90_000_000.0] {
            for count in [1, 5, 16] {
                let mut place = || scale * (random.next_double() - 0.5);
                let places: [[f64; POINTS]; 2] = std::array::from_fn(|_| std::array::from_fn(|_| place()));
                let mut values = vec![0.0; count];
                stack.fill_points(&places, &mut values);
                for (index, value) in values.into_iter().enumerate() {
                    assert_eq!(value.to_bits(), stack.get_2d(places[0][index], places[1][index]).to_bits(), "{index} of {count} at {scale}");
                }
            }
        }
    }

    #[test]
    fn a_plane_has_the_bits_of_its_blocks() {
        let mut random = LegacyRandom::new(9);
        let mut stack = NoiseStack::default();
        for octave in 0..6 {
            stack.add(GradientNoise::new(&mut random), 0.6f64.powi(octave), 1.7f32.powi(octave));
            stack.layers.push(Layer { noise: GradientNoise::new(&mut random), frequency: 0.3f64.powi(octave), amplitude: 0.7, smear: Some(0.3) });
        }
        for origin in [[0, 0, 0], [-1_234_560, 0, 7_654_320], [29_999_984, 0, -29_999_984]] {
            for (size, step) in [([16, 1, 16], [1, 1, 1]), ([3, 1, 16], [4, 1, 4]), ([5, 1, 5], [1, 1, 1])] {
                let area = Volume::stepped(size, origin, step);
                let mut by_cell = vec![0.0; area.len()];
                stack.fill_plane_by_cell(&area, &mut by_cell);
                assert_eq!(stack.plane(&area).into_iter().map(f32::to_bits).collect::<Vec<_>>(), by_cell.into_iter().map(f32::to_bits).collect::<Vec<_>>(), "{area:?}");
            }
        }
    }

    #[test]
    fn both_volume_paths_give_the_same_bits() {
        let mut random = LegacyRandom::new(42);
        let mut stack = NoiseStack::default();
        for octave in 0..12 {
            stack.add(GradientNoise::new(&mut random), 0.5f64.powi(octave), 2.0f32.powi(octave));
            stack.layers.push(Layer {
                noise: GradientNoise::new(&mut random),
                frequency: 0.5f64.powi(octave),
                amplitude: 0.7,
                smear: Some(8.0 * 85.5515 * 0.5f64.powi(octave)),
            });
        }
        for size in [[1, 1, 1], [5, 9, 5], [4, 17, 4], [3, 49, 2], [2, 130, 3], [1, 384, 1]] {
            for origin in [[0, -64, 0], [-1_234_560, -64, 7_654_320], [29_999_984, 0, -29_999_984]] {
                let volume = Volume::stepped(size, origin, [4, 8, 4]);
                let mask: Vec<bool> = (0..volume.len()).map(|_| random.next_int_bounded(9) == 0).collect();
                for scale in [[171.103, 85.5515], [0.25, 0.0], [1.0, 8.0]] {
                    assert_same_bits(&stack, &volume, None, scale);
                    assert_same_bits(&stack, &volume, Some(&mask), scale);
                }
            }
        }
    }
}
