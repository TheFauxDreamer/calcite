use crate::noise::{NoiseStack, POINTS};
use crate::volume::Volume;

pub(super) fn fill_shifted(noise: &NoiseStack, out: &mut [f32], shift_z: &[f32], volume: &Volume, xz_scale: f64) {
    if volume.size_y == 1 {
        fill_points(noise, out, shift_z, volume, xz_scale);
    } else {
        fill_columns(noise, out, shift_z, volume, xz_scale);
    }
}

fn fill_points(noise: &NoiseStack, out: &mut [f32], shift_z: &[f32], volume: &Volume, xz_scale: f64) {
    let size_z = volume.size_z as usize;
    let mut places = [[0.0; POINTS]; 2];
    for (group, (values, shift_z)) in out.chunks_mut(POINTS).zip(shift_z.chunks(POINTS)).enumerate() {
        for (at, (&shift_x, &shift_z)) in values.iter().zip(shift_z).enumerate() {
            let column = group * POINTS + at;
            places[0][at] = f64::from(volume.block_x((column / size_z) as i32)) * xz_scale + f64::from(shift_x);
            places[1][at] = f64::from(volume.block_z((column % size_z) as i32)) * xz_scale + f64::from(shift_z);
        }
        noise.fill_points(&places, values);
    }
}

fn fill_columns(noise: &NoiseStack, out: &mut [f32], shift_z: &[f32], volume: &Volume, xz_scale: f64) {
    let mut index = 0;
    for x in 0..volume.size_x {
        let base_x = f64::from(volume.block_x(x)) * xz_scale;
        for z in 0..volume.size_z {
            let base_z = f64::from(volume.block_z(z)) * xz_scale;
            let mut known = None;
            for _ in 0..volume.size_y {
                let place = [base_x + f64::from(out[index]), base_z + f64::from(shift_z[index])];
                let bits = place.map(f64::to_bits);
                let value = match known {
                    Some((held, value)) if held == bits => value,
                    _ => noise.get_2d(place[0], place[1]),
                };
                known = Some((bits, value));
                out[index] = value;
                index += 1;
            }
        }
    }
}
