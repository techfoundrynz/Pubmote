//! `powf` with the results of picolibc 1.8.10 (`newlib/libm/math/sf_pow.c`).
//!
//! The `libm` crate has a newer version of this function, with other constants and sometimes another last bit. The
//! stick curve must not change at all with an update of the firmware, so this follows that file line by line.
//
// ====================================================
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunPro, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
// ====================================================

const BP: [f32; 2] = [1.0, 1.5];
const DP_H: [f32; 2] = [0.0, f32::from_bits(0x3f15c000)];
const DP_L: [f32; 2] = [0.0, f32::from_bits(0x35d1cfdc)];
const TWO24: f32 = 16777216.0;
// Polynomial for (3/2) * (log(x) - 2s - 2/3 * s^3).
const L1: f32 = f32::from_bits(0x3f19999a);
const L2: f32 = f32::from_bits(0x3edb6db7);
const L3: f32 = f32::from_bits(0x3eaaaaab);
const L4: f32 = f32::from_bits(0x3e8ba305);
const L5: f32 = f32::from_bits(0x3e6c3255);
const L6: f32 = f32::from_bits(0x3e53f142);
const P1: f32 = f32::from_bits(0x3e2aaaab);
const P2: f32 = f32::from_bits(0xbb360b61);
const P3: f32 = f32::from_bits(0x388ab355);
const P4: f32 = f32::from_bits(0xb5ddea0e);
const P5: f32 = f32::from_bits(0x3331bb4c);
const LG2: f32 = f32::from_bits(0x3f317218);
const LG2_H: f32 = f32::from_bits(0x3f317200);
const LG2_L: f32 = f32::from_bits(0x35bfbe8c);
const OVT: f32 = 4.299_566_6e-08; // -(128 - log2(max + .5ulp))
const CP: f32 = f32::from_bits(0x3f76384f); // 2 / (3 ln2)
const CP_H: f32 = f32::from_bits(0x3f764000);
const CP_L: f32 = f32::from_bits(0xb8f623c6);
const IVLN2: f32 = f32::from_bits(0x3fb8aa3b); // 1 / ln2
const IVLN2_H: f32 = f32::from_bits(0x3fb8aa00);
const IVLN2_L: f32 = f32::from_bits(0x36eca570);

const INF: i32 = 0x7f800000;
const ONE: i32 = 0x3f800000;

/// Clears the low 12 bits, so products of two such numbers are exact.
fn high(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0xfffff000)
}
fn signed(negative: bool, x: f32) -> f32 {
    if negative { -x } else { x }
}

/// `x` to the power of `y`, bit for bit as in picolibc (except the payload of a NaN).
pub fn powf(x: f32, y: f32) -> f32 {
    let hx = x.to_bits() as i32;
    let hy = y.to_bits() as i32;
    let mut ix = hx & 0x7fffffff;
    let iy = hy & 0x7fffffff;
    let signaling = |f: f32| f.is_nan() && f.to_bits() & 0x0040_0000 == 0;

    if iy == 0 {
        return if signaling(x) { x + y } else { 1.0 };
    }
    if ix > INF || iy > INF {
        return if hx == ONE && !signaling(y) { 1.0 } else { x + y };
    }

    // For a negative x: 0 when y is not an integer, 1 for an odd one, 2 for an even one.
    let mut yisint = 0;
    if hx < 0 {
        if iy >= 0x4b800000 {
            yisint = 2;
        } else if iy >= ONE {
            let shift = 23 - ((iy >> 23) - 0x7f);
            let j = iy >> shift;
            if j << shift == iy {
                yisint = 2 - (j & 1);
            }
        }
    }

    // Special values of y.
    if iy == INF {
        return if ix == ONE {
            1.0
        } else if ix > ONE {
            if hy >= 0 { y } else { 0.0 }
        } else if hy < 0 {
            -y
        } else {
            0.0
        };
    }
    if iy == ONE {
        return if hy >= 0 {
            x
        } else if x == 0.0 {
            signed(hx < 0, f32::INFINITY)
        } else {
            1.0 / x
        };
    }
    if hy == 0x40000000 && ix < 0x5f800000 && ix > 0x1a000000 {
        return x * x;
    }
    if hy == 0x3f000000 && hx >= 0 {
        return libm::sqrtf(x);
    }

    // Special values of x.
    let mut ax = libm::fabsf(x);
    if ix == INF || ix == ONE {
        let mut z = ax;
        if hy < 0 {
            z = 1.0 / z;
        }
        if hx < 0 {
            if ix == ONE && yisint == 0 {
                return f32::NAN;
            } else if yisint == 1 {
                z = -z;
            }
        }
        return z;
    }
    if ix == 0 {
        if hy < 0 {
            return signed(hx < 0 && yisint == 1, f32::INFINITY);
        }
        return if yisint != 1 { ax } else { x };
    }
    if hx < 0 && yisint == 0 {
        return f32::NAN;
    }

    // t1 + t2 = log2(ax), with t1 rounded to 12 bits.
    let (t1, t2);
    if iy > 0x4d000000 {
        // |y| > 2^27: only an x very close to 1 does not overflow or underflow.
        if ix < 0x3f7ffff4 {
            return if hy < 0 { f32::INFINITY } else { 0.0 };
        }
        if ix > 0x3f800007 {
            return if hy > 0 { f32::INFINITY } else { 0.0 };
        }
        // |1 - x| <= 2^-20, so x - x^2/2 + x^3/3 - x^4/4 is enough for log(x).
        let t = ax - 1.0;
        let w = (t * t) * (0.5 - t * (0.333_333_34 - t * 0.25));
        let u = IVLN2_H * t;
        let v = t * IVLN2_L - w * IVLN2;
        t1 = high(u + v);
        t2 = v - (t1 - u);
    } else {
        let mut n = 0;
        if ix < 0x00800000 {
            ax *= TWO24;
            n -= 24;
            ix = ax.to_bits() as i32;
        }
        n += (ix >> 23) - 0x7f;
        let j = ix & 0x007fffff;
        ix = j | ONE;
        let k;
        if j <= 0x1cc471 {
            k = 0; // |x| < sqrt(3/2)
        } else if j < 0x5db3d7 {
            k = 1; // |x| < sqrt(3)
        } else {
            k = 0;
            n += 1;
            ix -= 0x00800000;
        }
        ax = f32::from_bits(ix as u32);

        // s = s_h + s_l = (x - 1) / (x + 1) or (x - 1.5) / (x + 1.5)
        let u = ax - BP[k];
        let v = 1.0 / (ax + BP[k]);
        let s = u * v;
        let s_h = high(s);
        // t_h = high part of ax + BP[k]
        let is = ((ix >> 1) as u32 & 0xfffff000) | 0x20000000;
        let t_h = f32::from_bits(is.wrapping_add(0x00400000).wrapping_add((k as u32) << 21));
        let t_l = ax - (t_h - BP[k]);
        let s_l = v * ((u - s_h * t_h) - s_h * t_l);
        // log(ax)
        let s2 = s * s;
        let mut r = s2 * s2 * (L1 + s2 * (L2 + s2 * (L3 + s2 * (L4 + s2 * (L5 + s2 * L6)))));
        r += s_l * (s_h + s);
        let s2 = s_h * s_h;
        let t_h = high(3.0 + s2 + r);
        let t_l = r - ((t_h - 3.0) - s2);
        // u + v = s * (1 + ...)
        let u = s_h * t_h;
        let v = s_l * t_h + t_l * s;
        // 2 / (3 log2) * (s + ...)
        let p_h = high(u + v);
        let p_l = v - (p_h - u);
        let z_h = CP_H * p_h;
        let z_l = CP_L * p_h + p_l * CP + DP_L[k];
        // log2(ax) = (s + ..) * 2 / (3 log2) = n + dp_h + z_h + z_l
        let t = n as f32;
        t1 = high(((z_h + z_l) + DP_H[k]) + t);
        t2 = z_l - (((t1 - t) - DP_H[k]) - z_h);
    }

    let negative = hx < 0 && yisint == 1;

    // Split y into y1 + y2 and compute (y1 + y2) * (t1 + t2).
    let y1 = high(y);
    let p_l = (y - y1) * t1 + y * t2;
    let mut p_h = y1 * t1;
    let z = p_l + p_h;
    let j = z.to_bits() as i32;
    let i = j & 0x7fffffff;
    if j > 0 {
        if i > 0x43000000 || (i == 0x43000000 && p_l + OVT > z - p_h) {
            return signed(negative, f32::INFINITY);
        }
    } else if i > 0x43160000 || (i == 0x43160000 && p_l <= z - p_h) {
        return signed(negative, 0.0);
    }

    // 2^(p_h + p_l)
    let k = (i >> 23) - 0x7f;
    let mut n = 0;
    if i > 0x3f000000 {
        // |z| > 0.5: n = round(z)
        n = j + (0x00800000 >> (k + 1));
        let k = ((n & 0x7fffffff) >> 23) - 0x7f;
        let t = f32::from_bits((n & !(0x007fffff >> k)) as u32);
        n = ((n & 0x007fffff) | 0x00800000) >> (23 - k);
        if j < 0 {
            n = -n;
        }
        p_h -= t;
    }
    let t = high(p_l + p_h);
    let u = t * LG2_H;
    let v = (p_l - (t - p_h)) * LG2 + t * LG2_L;
    let z = u + v;
    let w = v - (z - u);
    let t = z * z;
    let t1 = z - t * (P1 + t * (P2 + t * (P3 + t * (P4 + t * P5))));
    let r = (z * t1) / (t1 - 2.0) - (w + z * w);
    let z = 1.0 - (r - z);
    let j = (z.to_bits() as i32).wrapping_add(n << 23);
    let z = if j >> 23 <= 0 { libm::scalbnf(z, n) } else { f32::from_bits(j as u32) };
    signed(negative, z)
}
