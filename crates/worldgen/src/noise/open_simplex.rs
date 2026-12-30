//! `OpenSimplexNoise`, the noise that Better End and its libraries shape blocks, trees and terrain with. The two `eval`
//! methods keep the order of the Java code, since the last bits of their sums depend on it.
#![allow(clippy::too_many_lines, clippy::cognitive_complexity, clippy::identity_op, clippy::many_single_char_names, unused_mut, unused_assignments)]

const SIZE: usize = 256;
const MULTIPLIER: i64 = 6_364_136_223_846_793_005;
const INCREMENT: i64 = 1_442_695_040_888_963_407;

const GRADIENTS_2D: [i8; 16] = [5, 2, 2, 5, -5, 2, -2, 5, 5, -2, 2, -5, -5, -2, -2, -5];
const GRADIENTS_3D: [i8; 72] = [
    -11, 4, 4, -4, 11, 4, -4, 4, 11, 11, 4, 4, 4, 11, 4, 4, 4, 11, -11, -4, 4, -4, -11, 4, -4, -4, 11, 11, -4, 4, 4, -11, 4, 4, -4, 11, -11, 4, -4, -4, 11, -4, -4, 4, -11, 11, 4, -4, 4, 11, -4, 4, 4, -11, -11, -4, -4, -4, -11, -4, -4, -4, -11, 11, -4, -4, 4, -11, -4, 4, -4, -11,
];

pub struct OpenSimplexNoise {
    perm: [u8; SIZE],
    gradients: [u8; SIZE],
}

fn next_seed(seed: i64) -> i64 {
    seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT)
}

fn fast_floor(x: f64) -> i32 {
    let floor = x as i32;
    if x < f64::from(floor) { floor - 1 } else { floor }
}

impl OpenSimplexNoise {
    pub fn new(seed: i64) -> OpenSimplexNoise {
        let mut source: [u8; SIZE] = std::array::from_fn(|index| index as u8);
        let mut noise = OpenSimplexNoise { perm: [0; SIZE], gradients: [0; SIZE] };
        let mut seed = next_seed(next_seed(next_seed(seed)));
        for index in (0..SIZE).rev() {
            seed = next_seed(seed);
            let bound = index as i64 + 1;
            let taken = (seed.wrapping_add(31) % bound) as i32;
            let taken = if taken < 0 { taken + bound as i32 } else { taken } as usize;
            noise.perm[index] = source[taken];
            noise.gradients[index] = (usize::from(source[taken]) % (GRADIENTS_3D.len() / 3) * 3) as u8;
            source[taken] = source[index];
        }
        noise
    }

    fn permuted(&self, index: i32) -> i32 {
        i32::from(self.perm[(index & 255) as usize])
    }

    fn extrapolate_2d(&self, xsb: i32, ysb: i32, dx: f64, dy: f64) -> f64 {
        let index = (self.permuted(self.permuted(xsb) + ysb) & 14) as usize;
        f64::from(GRADIENTS_2D[index]) * dx + f64::from(GRADIENTS_2D[index + 1]) * dy
    }

    fn extrapolate_3d(&self, xsb: i32, ysb: i32, zsb: i32, dx: f64, dy: f64, dz: f64) -> f64 {
        let index = usize::from(self.gradients[((self.permuted(self.permuted(xsb) + ysb) + zsb) & 255) as usize]);
        f64::from(GRADIENTS_3D[index]) * dx + f64::from(GRADIENTS_3D[index + 1]) * dy + f64::from(GRADIENTS_3D[index + 2]) * dz
    }

    /// `eval(x, y)`.
    pub fn eval_2d(&self, x: f64, y: f64) -> f64 {
        let mut stretch_offset: f64 = (x + y) * -0.211324865405187;
        let mut xs: f64 = x + stretch_offset;
        let mut ys: f64 = y + stretch_offset;
        let mut xsb: i32 = fast_floor(xs);
        let mut ysb: i32 = fast_floor(ys);
        let mut squish_offset: f64 = f64::from(xsb + ysb) * 0.366025403784439;
        let mut xb: f64 = f64::from(xsb) + squish_offset;
        let mut yb: f64 = f64::from(ysb) + squish_offset;
        let mut xins: f64 = xs - f64::from(xsb);
        let mut yins: f64 = ys - f64::from(ysb);
        let mut in_sum: f64 = xins + yins;
        let mut dx0: f64 = x - xb;
        let mut dy0: f64 = y - yb;
        let mut value: f64 = 0.0;
        let mut dx1: f64 = dx0 - 1.0 - 0.366025403784439;
        let mut dy1: f64 = dy0 - 0.0 - 0.366025403784439;
        let mut attn1: f64 = 2.0 - dx1 * dx1 - dy1 * dy1;
        if attn1 > 0.0 {
            attn1 *= attn1;
            value += attn1 * attn1 * self.extrapolate_2d(xsb + 1, ysb + 0, dx1, dy1);
        }

        let mut dx2: f64 = dx0 - 0.0 - 0.366025403784439;
        let mut dy2: f64 = dy0 - 1.0 - 0.366025403784439;
        let mut attn2: f64 = 2.0 - dx2 * dx2 - dy2 * dy2;
        if attn2 > 0.0 {
            attn2 *= attn2;
            value += attn2 * attn2 * self.extrapolate_2d(xsb + 0, ysb + 1, dx2, dy2);
        }

        let mut dx_ext: f64;
        let mut dy_ext: f64;
        let mut xsv_ext: i32;
        let mut ysv_ext: i32;
        if in_sum <= 1.0 {
            let mut zins: f64 = 1.0 - in_sum;
            if zins <= xins && zins <= yins {
                xsv_ext = xsb + 1;
                ysv_ext = ysb + 1;
                dx_ext = dx0 - 1.0 - 0.732050807568878;
                dy_ext = dy0 - 1.0 - 0.732050807568878;
            } else if xins > yins {
                xsv_ext = xsb + 1;
                ysv_ext = ysb - 1;
                dx_ext = dx0 - 1.0;
                dy_ext = dy0 + 1.0;
            } else {
                xsv_ext = xsb - 1;
                ysv_ext = ysb + 1;
                dx_ext = dx0 + 1.0;
                dy_ext = dy0 - 1.0;
            }
        } else {
            let mut zins: f64 = 2.0 - in_sum;
            if zins >= xins && zins >= yins {
                dx_ext = dx0;
                dy_ext = dy0;
                xsv_ext = xsb;
                ysv_ext = ysb;
            } else if xins > yins {
                xsv_ext = xsb + 2;
                ysv_ext = ysb + 0;
                dx_ext = dx0 - 2.0 - 0.732050807568878;
                dy_ext = dy0 + 0.0 - 0.732050807568878;
            } else {
                xsv_ext = xsb + 0;
                ysv_ext = ysb + 2;
                dx_ext = dx0 + 0.0 - 0.732050807568878;
                dy_ext = dy0 - 2.0 - 0.732050807568878;
            }

            xsb += 1;
            ysb += 1;
            dx0 = dx0 - 1.0 - 0.732050807568878;
            dy0 = dy0 - 1.0 - 0.732050807568878;
        }

        let mut attn0: f64 = 2.0 - dx0 * dx0 - dy0 * dy0;
        if attn0 > 0.0 {
            attn0 *= attn0;
            value += attn0 * attn0 * self.extrapolate_2d(xsb, ysb, dx0, dy0);
        }

        let mut attn_ext: f64 = 2.0 - dx_ext * dx_ext - dy_ext * dy_ext;
        if attn_ext > 0.0 {
            attn_ext *= attn_ext;
            value += attn_ext * attn_ext * self.extrapolate_2d(xsv_ext, ysv_ext, dx_ext, dy_ext);
        }

        value / 47.0
    }

    /// `eval(x, y, z)`.
    pub fn eval(&self, x: f64, y: f64, z: f64) -> f64 {
        let mut stretch_offset: f64 = (x + y + z) * -0.16666666666666666;
        let mut xs: f64 = x + stretch_offset;
        let mut ys: f64 = y + stretch_offset;
        let mut zs: f64 = z + stretch_offset;
        let mut xsb: i32 = fast_floor(xs);
        let mut ysb: i32 = fast_floor(ys);
        let mut zsb: i32 = fast_floor(zs);
        let mut squish_offset: f64 = f64::from(xsb + ysb + zsb) * 0.3333333333333333;
        let mut xb: f64 = f64::from(xsb) + squish_offset;
        let mut yb: f64 = f64::from(ysb) + squish_offset;
        let mut zb: f64 = f64::from(zsb) + squish_offset;
        let mut xins: f64 = xs - f64::from(xsb);
        let mut yins: f64 = ys - f64::from(ysb);
        let mut zins: f64 = zs - f64::from(zsb);
        let mut in_sum: f64 = xins + yins + zins;
        let mut dx0: f64 = x - xb;
        let mut dy0: f64 = y - yb;
        let mut dz0: f64 = z - zb;
        let mut value: f64 = 0.0;
        let mut dx_ext0: f64;
        let mut dy_ext0: f64;
        let mut dz_ext0: f64;
        let mut dx_ext1: f64;
        let mut dy_ext1: f64;
        let mut dz_ext1: f64;
        let mut xsv_ext0: i32;
        let mut ysv_ext0: i32;
        let mut zsv_ext0: i32;
        let mut xsv_ext1: i32;
        let mut ysv_ext1: i32;
        let mut zsv_ext1: i32;
        if in_sum <= 1.0 {
            let mut a_point: i32 = 1;
            let mut a_score: f64 = xins;
            let mut b_point: i32 = 2;
            let mut b_score: f64 = yins;
            if a_score >= b_score && zins > b_score {
                b_score = zins;
                b_point = 4;
            } else if a_score < b_score && zins > a_score {
                a_score = zins;
                a_point = 4;
            }

            let mut wins: f64 = 1.0 - in_sum;
            if wins <= a_score && wins <= b_score {
                let mut c: i32 = a_point | b_point;
                if c & 1 == 0 {
                    xsv_ext0 = xsb;
                    xsv_ext1 = xsb - 1;
                    dx_ext0 = dx0 - 0.6666666666666666;
                    dx_ext1 = dx0 + 1.0 - 0.3333333333333333;
                } else {
                    xsv_ext1 = xsb + 1;
                    xsv_ext0 = xsv_ext1;
                    dx_ext0 = dx0 - 1.0 - 0.6666666666666666;
                    dx_ext1 = dx0 - 1.0 - 0.3333333333333333;
                }

                if c & 2 == 0 {
                    ysv_ext0 = ysb;
                    ysv_ext1 = ysb - 1;
                    dy_ext0 = dy0 - 0.6666666666666666;
                    dy_ext1 = dy0 + 1.0 - 0.3333333333333333;
                } else {
                    ysv_ext1 = ysb + 1;
                    ysv_ext0 = ysv_ext1;
                    dy_ext0 = dy0 - 1.0 - 0.6666666666666666;
                    dy_ext1 = dy0 - 1.0 - 0.3333333333333333;
                }

                if c & 4 == 0 {
                    zsv_ext0 = zsb;
                    zsv_ext1 = zsb - 1;
                    dz_ext0 = dz0 - 0.6666666666666666;
                    dz_ext1 = dz0 + 1.0 - 0.3333333333333333;
                } else {
                    zsv_ext1 = zsb + 1;
                    zsv_ext0 = zsv_ext1;
                    dz_ext0 = dz0 - 1.0 - 0.6666666666666666;
                    dz_ext1 = dz0 - 1.0 - 0.3333333333333333;
                }
            } else {
                let mut c: i32 = if b_score > a_score { b_point } else { a_point };
                if c & 1 == 0 {
                    xsv_ext0 = xsb - 1;
                    xsv_ext1 = xsb;
                    dx_ext0 = dx0 + 1.0;
                    dx_ext1 = dx0;
                } else {
                    xsv_ext1 = xsb + 1;
                    xsv_ext0 = xsv_ext1;
                    dx_ext1 = dx0 - 1.0;
                    dx_ext0 = dx_ext1;
                }

                if c & 2 == 0 {
                    ysv_ext1 = ysb;
                    ysv_ext0 = ysb;
                    dy_ext1 = dy0;
                    dy_ext0 = dy0;
                    if c & 1 == 0 {
                        ysv_ext1 -= 1;
                        dy_ext1 += 1.0;
                    } else {
                        ysv_ext0 -= 1;
                        dy_ext0 += 1.0;
                    }
                } else {
                    ysv_ext1 = ysb + 1;
                    ysv_ext0 = ysv_ext1;
                    dy_ext1 = dy0 - 1.0;
                    dy_ext0 = dy_ext1;
                }

                if c & 4 == 0 {
                    zsv_ext0 = zsb;
                    zsv_ext1 = zsb - 1;
                    dz_ext0 = dz0;
                    dz_ext1 = dz0 + 1.0;
                } else {
                    zsv_ext1 = zsb + 1;
                    zsv_ext0 = zsv_ext1;
                    dz_ext1 = dz0 - 1.0;
                    dz_ext0 = dz_ext1;
                }
            }

            let mut attn0: f64 = 2.0 - dx0 * dx0 - dy0 * dy0 - dz0 * dz0;
            if attn0 > 0.0 {
                attn0 *= attn0;
                value += attn0 * attn0 * self.extrapolate_3d(xsb + 0, ysb + 0, zsb + 0, dx0, dy0, dz0);
            }

            let mut dx1: f64 = dx0 - 1.0 - 0.3333333333333333;
            let mut dy1: f64 = dy0 - 0.0 - 0.3333333333333333;
            let mut dz1: f64 = dz0 - 0.0 - 0.3333333333333333;
            let mut attn1: f64 = 2.0 - dx1 * dx1 - dy1 * dy1 - dz1 * dz1;
            if attn1 > 0.0 {
                attn1 *= attn1;
                value += attn1 * attn1 * self.extrapolate_3d(xsb + 1, ysb + 0, zsb + 0, dx1, dy1, dz1);
            }

            let mut dx2: f64 = dx0 - 0.0 - 0.3333333333333333;
            let mut dy2: f64 = dy0 - 1.0 - 0.3333333333333333;
            let mut dz2: f64 = dz1;
            let mut attn2: f64 = 2.0 - dx2 * dx2 - dy2 * dy2 - dz2 * dz2;
            if attn2 > 0.0 {
                attn2 *= attn2;
                value += attn2 * attn2 * self.extrapolate_3d(xsb + 0, ysb + 1, zsb + 0, dx2, dy2, dz2);
            }

            let mut dx3: f64 = dx2;
            let mut dy3: f64 = dy1;
            let mut dz3: f64 = dz0 - 1.0 - 0.3333333333333333;
            let mut attn3: f64 = 2.0 - dx3 * dx3 - dy3 * dy3 - dz3 * dz3;
            if attn3 > 0.0 {
                attn3 *= attn3;
                value += attn3 * attn3 * self.extrapolate_3d(xsb + 0, ysb + 0, zsb + 1, dx3, dy3, dz3);
            }
        } else if in_sum >= 2.0 {
            let mut a_point: i32 = 6;
            let mut a_score: f64 = xins;
            let mut b_point: i32 = 5;
            let mut b_score: f64 = yins;
            if a_score <= b_score && zins < b_score {
                b_score = zins;
                b_point = 3;
            } else if a_score > b_score && zins < a_score {
                a_score = zins;
                a_point = 3;
            }

            let mut wins: f64 = 3.0 - in_sum;
            if wins >= a_score && wins >= b_score {
                let mut c: i32 = a_point & b_point;
                if c & 1 != 0 {
                    xsv_ext0 = xsb + 1;
                    xsv_ext1 = xsb + 2;
                    dx_ext0 = dx0 - 1.0 - 0.3333333333333333;
                    dx_ext1 = dx0 - 2.0 - 0.6666666666666666;
                } else {
                    xsv_ext1 = xsb;
                    xsv_ext0 = xsb;
                    dx_ext0 = dx0 - 0.3333333333333333;
                    dx_ext1 = dx0 - 0.6666666666666666;
                }

                if c & 2 != 0 {
                    ysv_ext0 = ysb + 1;
                    ysv_ext1 = ysb + 2;
                    dy_ext0 = dy0 - 1.0 - 0.3333333333333333;
                    dy_ext1 = dy0 - 2.0 - 0.6666666666666666;
                } else {
                    ysv_ext1 = ysb;
                    ysv_ext0 = ysb;
                    dy_ext0 = dy0 - 0.3333333333333333;
                    dy_ext1 = dy0 - 0.6666666666666666;
                }

                if c & 4 != 0 {
                    zsv_ext0 = zsb + 1;
                    zsv_ext1 = zsb + 2;
                    dz_ext0 = dz0 - 1.0 - 0.3333333333333333;
                    dz_ext1 = dz0 - 2.0 - 0.6666666666666666;
                } else {
                    zsv_ext1 = zsb;
                    zsv_ext0 = zsb;
                    dz_ext0 = dz0 - 0.3333333333333333;
                    dz_ext1 = dz0 - 0.6666666666666666;
                }
            } else {
                let mut c: i32 = if b_score < a_score { b_point } else { a_point };
                if c & 1 != 0 {
                    xsv_ext0 = xsb + 2;
                    xsv_ext1 = xsb + 1;
                    dx_ext0 = dx0 - 2.0 - 1.0;
                    dx_ext1 = dx0 - 1.0 - 1.0;
                } else {
                    xsv_ext1 = xsb;
                    xsv_ext0 = xsb;
                    dx_ext1 = dx0 - 1.0;
                    dx_ext0 = dx_ext1;
                }

                if c & 2 != 0 {
                    ysv_ext1 = ysb + 1;
                    ysv_ext0 = ysv_ext1;
                    dy_ext1 = dy0 - 1.0 - 1.0;
                    dy_ext0 = dy_ext1;
                    if c & 1 != 0 {
                        ysv_ext1 += 1;
                        dy_ext1 -= 1.0;
                    } else {
                        ysv_ext0 += 1;
                        dy_ext0 -= 1.0;
                    }
                } else {
                    ysv_ext1 = ysb;
                    ysv_ext0 = ysb;
                    dy_ext1 = dy0 - 1.0;
                    dy_ext0 = dy_ext1;
                }

                if c & 4 != 0 {
                    zsv_ext0 = zsb + 1;
                    zsv_ext1 = zsb + 2;
                    dz_ext0 = dz0 - 1.0 - 1.0;
                    dz_ext1 = dz0 - 2.0 - 1.0;
                } else {
                    zsv_ext1 = zsb;
                    zsv_ext0 = zsb;
                    dz_ext1 = dz0 - 1.0;
                    dz_ext0 = dz_ext1;
                }
            }

            let mut dx3: f64 = dx0 - 1.0 - 0.6666666666666666;
            let mut dy3: f64 = dy0 - 1.0 - 0.6666666666666666;
            let mut dz3: f64 = dz0 - 0.0 - 0.6666666666666666;
            let mut attn3: f64 = 2.0 - dx3 * dx3 - dy3 * dy3 - dz3 * dz3;
            if attn3 > 0.0 {
                attn3 *= attn3;
                value += attn3 * attn3 * self.extrapolate_3d(xsb + 1, ysb + 1, zsb + 0, dx3, dy3, dz3);
            }

            let mut dx2: f64 = dx3;
            let mut dy2: f64 = dy0 - 0.0 - 0.6666666666666666;
            let mut dz2: f64 = dz0 - 1.0 - 0.6666666666666666;
            let mut attn2: f64 = 2.0 - dx2 * dx2 - dy2 * dy2 - dz2 * dz2;
            if attn2 > 0.0 {
                attn2 *= attn2;
                value += attn2 * attn2 * self.extrapolate_3d(xsb + 1, ysb + 0, zsb + 1, dx2, dy2, dz2);
            }

            let mut dx1: f64 = dx0 - 0.0 - 0.6666666666666666;
            let mut dy1: f64 = dy3;
            let mut dz1: f64 = dz2;
            let mut attn1: f64 = 2.0 - dx1 * dx1 - dy1 * dy1 - dz1 * dz1;
            if attn1 > 0.0 {
                attn1 *= attn1;
                value += attn1 * attn1 * self.extrapolate_3d(xsb + 0, ysb + 1, zsb + 1, dx1, dy1, dz1);
            }

            dx0 = dx0 - 1.0 - 1.0;
            dy0 = dy0 - 1.0 - 1.0;
            dz0 = dz0 - 1.0 - 1.0;
            let mut attn0: f64 = 2.0 - dx0 * dx0 - dy0 * dy0 - dz0 * dz0;
            if attn0 > 0.0 {
                attn0 *= attn0;
                value += attn0 * attn0 * self.extrapolate_3d(xsb + 1, ysb + 1, zsb + 1, dx0, dy0, dz0);
            }
        } else {
            let mut p1: f64 = xins + yins;
            let mut a_point: i32;
            let mut a_score: f64;
            let mut a_is_further_side: bool;
            if p1 > 1.0 {
                a_score = p1 - 1.0;
                a_point = 3;
                a_is_further_side = true;
            } else {
                a_score = 1.0 - p1;
                a_point = 4;
                a_is_further_side = false;
            }

            let mut p2: f64 = xins + zins;
            let mut b_is_further_side: bool;
            let mut b_score: f64;
            let mut b_point: i32;
            if p2 > 1.0 {
                b_score = p2 - 1.0;
                b_point = 5;
                b_is_further_side = true;
            } else {
                b_score = 1.0 - p2;
                b_point = 2;
                b_is_further_side = false;
            }

            let mut p3: f64 = yins + zins;
            if p3 > 1.0 {
                let mut score: f64 = p3 - 1.0;
                if a_score <= b_score && a_score < score {
                    a_point = 6;
                    a_is_further_side = true;
                } else if a_score > b_score && b_score < score {
                    b_point = 6;
                    b_is_further_side = true;
                }
            } else {
                let mut score: f64 = 1.0 - p3;
                if a_score <= b_score && a_score < score {
                    a_point = 1;
                    a_is_further_side = false;
                } else if a_score > b_score && b_score < score {
                    b_point = 1;
                    b_is_further_side = false;
                }
            }

            if a_is_further_side == b_is_further_side {
                if a_is_further_side {
                    dx_ext0 = dx0 - 1.0 - 1.0;
                    dy_ext0 = dy0 - 1.0 - 1.0;
                    dz_ext0 = dz0 - 1.0 - 1.0;
                    xsv_ext0 = xsb + 1;
                    ysv_ext0 = ysb + 1;
                    zsv_ext0 = zsb + 1;
                    let mut c: i32 = a_point & b_point;
                    if c & 1 != 0 {
                        dx_ext1 = dx0 - 2.0 - 0.6666666666666666;
                        dy_ext1 = dy0 - 0.6666666666666666;
                        dz_ext1 = dz0 - 0.6666666666666666;
                        xsv_ext1 = xsb + 2;
                        ysv_ext1 = ysb;
                        zsv_ext1 = zsb;
                    } else if c & 2 != 0 {
                        dx_ext1 = dx0 - 0.6666666666666666;
                        dy_ext1 = dy0 - 2.0 - 0.6666666666666666;
                        dz_ext1 = dz0 - 0.6666666666666666;
                        xsv_ext1 = xsb;
                        ysv_ext1 = ysb + 2;
                        zsv_ext1 = zsb;
                    } else {
                        dx_ext1 = dx0 - 0.6666666666666666;
                        dy_ext1 = dy0 - 0.6666666666666666;
                        dz_ext1 = dz0 - 2.0 - 0.6666666666666666;
                        xsv_ext1 = xsb;
                        ysv_ext1 = ysb;
                        zsv_ext1 = zsb + 2;
                    }
                } else {
                    dx_ext0 = dx0;
                    dy_ext0 = dy0;
                    dz_ext0 = dz0;
                    xsv_ext0 = xsb;
                    ysv_ext0 = ysb;
                    zsv_ext0 = zsb;
                    let mut c: i32 = a_point | b_point;
                    if c & 1 == 0 {
                        dx_ext1 = dx0 + 1.0 - 0.3333333333333333;
                        dy_ext1 = dy0 - 1.0 - 0.3333333333333333;
                        dz_ext1 = dz0 - 1.0 - 0.3333333333333333;
                        xsv_ext1 = xsb - 1;
                        ysv_ext1 = ysb + 1;
                        zsv_ext1 = zsb + 1;
                    } else if c & 2 == 0 {
                        dx_ext1 = dx0 - 1.0 - 0.3333333333333333;
                        dy_ext1 = dy0 + 1.0 - 0.3333333333333333;
                        dz_ext1 = dz0 - 1.0 - 0.3333333333333333;
                        xsv_ext1 = xsb + 1;
                        ysv_ext1 = ysb - 1;
                        zsv_ext1 = zsb + 1;
                    } else {
                        dx_ext1 = dx0 - 1.0 - 0.3333333333333333;
                        dy_ext1 = dy0 - 1.0 - 0.3333333333333333;
                        dz_ext1 = dz0 + 1.0 - 0.3333333333333333;
                        xsv_ext1 = xsb + 1;
                        ysv_ext1 = ysb + 1;
                        zsv_ext1 = zsb - 1;
                    }
                }
            } else {
                let mut c2: i32;
                let mut c1: i32;
                if a_is_further_side {
                    c1 = a_point;
                    c2 = b_point;
                } else {
                    c1 = b_point;
                    c2 = a_point;
                }

                if c1 & 1 == 0 {
                    dx_ext0 = dx0 + 1.0 - 0.3333333333333333;
                    dy_ext0 = dy0 - 1.0 - 0.3333333333333333;
                    dz_ext0 = dz0 - 1.0 - 0.3333333333333333;
                    xsv_ext0 = xsb - 1;
                    ysv_ext0 = ysb + 1;
                    zsv_ext0 = zsb + 1;
                } else if c1 & 2 == 0 {
                    dx_ext0 = dx0 - 1.0 - 0.3333333333333333;
                    dy_ext0 = dy0 + 1.0 - 0.3333333333333333;
                    dz_ext0 = dz0 - 1.0 - 0.3333333333333333;
                    xsv_ext0 = xsb + 1;
                    ysv_ext0 = ysb - 1;
                    zsv_ext0 = zsb + 1;
                } else {
                    dx_ext0 = dx0 - 1.0 - 0.3333333333333333;
                    dy_ext0 = dy0 - 1.0 - 0.3333333333333333;
                    dz_ext0 = dz0 + 1.0 - 0.3333333333333333;
                    xsv_ext0 = xsb + 1;
                    ysv_ext0 = ysb + 1;
                    zsv_ext0 = zsb - 1;
                }

                dx_ext1 = dx0 - 0.6666666666666666;
                dy_ext1 = dy0 - 0.6666666666666666;
                dz_ext1 = dz0 - 0.6666666666666666;
                xsv_ext1 = xsb;
                ysv_ext1 = ysb;
                zsv_ext1 = zsb;
                if c2 & 1 != 0 {
                    dx_ext1 -= 2.0;
                    xsv_ext1 += 2;
                } else if c2 & 2 != 0 {
                    dy_ext1 -= 2.0;
                    ysv_ext1 += 2;
                } else {
                    dz_ext1 -= 2.0;
                    zsv_ext1 += 2;
                }
            }

            let mut dx1: f64 = dx0 - 1.0 - 0.3333333333333333;
            let mut dy1: f64 = dy0 - 0.0 - 0.3333333333333333;
            let mut dz1: f64 = dz0 - 0.0 - 0.3333333333333333;
            let mut attn1: f64 = 2.0 - dx1 * dx1 - dy1 * dy1 - dz1 * dz1;
            if attn1 > 0.0 {
                attn1 *= attn1;
                value += attn1 * attn1 * self.extrapolate_3d(xsb + 1, ysb + 0, zsb + 0, dx1, dy1, dz1);
            }

            let mut dx2: f64 = dx0 - 0.0 - 0.3333333333333333;
            let mut dy2: f64 = dy0 - 1.0 - 0.3333333333333333;
            let mut dz2: f64 = dz1;
            let mut attn2: f64 = 2.0 - dx2 * dx2 - dy2 * dy2 - dz2 * dz2;
            if attn2 > 0.0 {
                attn2 *= attn2;
                value += attn2 * attn2 * self.extrapolate_3d(xsb + 0, ysb + 1, zsb + 0, dx2, dy2, dz2);
            }

            let mut dx3: f64 = dx2;
            let mut dy3: f64 = dy1;
            let mut dz3: f64 = dz0 - 1.0 - 0.3333333333333333;
            let mut attn3: f64 = 2.0 - dx3 * dx3 - dy3 * dy3 - dz3 * dz3;
            if attn3 > 0.0 {
                attn3 *= attn3;
                value += attn3 * attn3 * self.extrapolate_3d(xsb + 0, ysb + 0, zsb + 1, dx3, dy3, dz3);
            }

            let mut dx4: f64 = dx0 - 1.0 - 0.6666666666666666;
            let mut dy4: f64 = dy0 - 1.0 - 0.6666666666666666;
            let mut dz4: f64 = dz0 - 0.0 - 0.6666666666666666;
            let mut attn4: f64 = 2.0 - dx4 * dx4 - dy4 * dy4 - dz4 * dz4;
            if attn4 > 0.0 {
                attn4 *= attn4;
                value += attn4 * attn4 * self.extrapolate_3d(xsb + 1, ysb + 1, zsb + 0, dx4, dy4, dz4);
            }

            let mut dx5: f64 = dx4;
            let mut dy5: f64 = dy0 - 0.0 - 0.6666666666666666;
            let mut dz5: f64 = dz0 - 1.0 - 0.6666666666666666;
            let mut attn5: f64 = 2.0 - dx5 * dx5 - dy5 * dy5 - dz5 * dz5;
            if attn5 > 0.0 {
                attn5 *= attn5;
                value += attn5 * attn5 * self.extrapolate_3d(xsb + 1, ysb + 0, zsb + 1, dx5, dy5, dz5);
            }

            let mut dx6: f64 = dx0 - 0.0 - 0.6666666666666666;
            let mut dy6: f64 = dy4;
            let mut dz6: f64 = dz5;
            let mut attn6: f64 = 2.0 - dx6 * dx6 - dy6 * dy6 - dz6 * dz6;
            if attn6 > 0.0 {
                attn6 *= attn6;
                value += attn6 * attn6 * self.extrapolate_3d(xsb + 0, ysb + 1, zsb + 1, dx6, dy6, dz6);
            }
        }

        let mut attn_ext0: f64 = 2.0 - dx_ext0 * dx_ext0 - dy_ext0 * dy_ext0 - dz_ext0 * dz_ext0;
        if attn_ext0 > 0.0 {
            attn_ext0 *= attn_ext0;
            value += attn_ext0 * attn_ext0 * self.extrapolate_3d(xsv_ext0, ysv_ext0, zsv_ext0, dx_ext0, dy_ext0, dz_ext0);
        }

        let mut attn_ext1: f64 = 2.0 - dx_ext1 * dx_ext1 - dy_ext1 * dy_ext1 - dz_ext1 * dz_ext1;
        if attn_ext1 > 0.0 {
            attn_ext1 *= attn_ext1;
            value += attn_ext1 * attn_ext1 * self.extrapolate_3d(xsv_ext1, ysv_ext1, zsv_ext1, dx_ext1, dy_ext1, dz_ext1);
        }

        value / 103.0
    }
}

#[cfg(test)]
mod tests {
    use super::OpenSimplexNoise;

    /// Every bit of 20000 values, folded as a small Java program folds what the mod's own class gives.
    #[test]
    fn matches_the_mods_noise() {
        for (seed, expected) in [(0, -3861524931059270416), (-7_234_987_123_i64, -6115519798933648742)] {
            let noise = OpenSimplexNoise::new(seed);
            let mut hash = 0i64;
            for step in 0..10_000 {
                let (x, y, z) = (f64::from(step) * 0.137 - 600.0, f64::from(step * 7 % 1301) * 0.31 - 190.0, f64::from(step * 13 % 977) * -0.23 + 90.0);
                for value in [noise.eval_2d(x, z), noise.eval(x, y, z)] {
                    hash = hash.wrapping_mul(31).wrapping_add(value.to_bits() as i64);
                }
            }
            assert_eq!(hash, expected, "seed {seed}");
        }
    }
}
