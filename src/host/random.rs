//! Pseudo-random generator of the `APICA::Random…` builtins: xoshiro256**, seeded
//! through SplitMix64. Not cryptographic; the same seed always gives the same values.

#[derive(Debug, Clone)]
pub struct Rng {
    state: [u64; 4],
}

impl Rng {
    pub fn from_seed(seed: u64) -> Self {
        let mut sm = seed;
        let mut next = || {
            sm = sm.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = sm;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        Self { state: [next(), next(), next(), next()] }
    }

    /// Seeded from the clock and the address of a stack value.
    pub fn from_entropy() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let marker = 0u8;
        Self::from_seed(nanos ^ (&marker as *const u8 as u64).rotate_left(32))
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// Uniform in `[0, bound)`, without modulo bias; `bound == 0` means the full `u64`
    /// range.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return self.next_u64();
        }
        // Rejects the last incomplete block of `bound` values.
        let zone = u64::MAX - (u64::MAX - bound + 1) % bound;
        loop {
            let v = self.next_u64();
            if v <= zone {
                return v % bound;
            }
        }
    }

    /// Uniform in `[0, 1)`, with 53 random bits.
    pub fn unit_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Uniform in `[min, max]`; `min <= max`.
    pub fn range_i64(&mut self, min: i64, max: i64) -> i64 {
        let span = (max as u64).wrapping_sub(min as u64).wrapping_add(1);
        (min as u64).wrapping_add(self.below(span)) as i64
    }

    /// Uniform in `[min, max]`; `min <= max`.
    pub fn range_u64(&mut self, min: u64, max: u64) -> u64 {
        let span = max.wrapping_sub(min).wrapping_add(1);
        min.wrapping_add(self.below(span))
    }
}

/// Gradient (Perlin) noise at `(x, y)` for `seed`: smooth, between -1 and 1, and the
/// same for the same arguments. It is 0 at whole coordinates.
pub fn noise_2d(x: f64, y: f64, seed: u64) -> f64 {
    // Unit gradients in 8 directions, picked by hashing the grid corner.
    const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
    const GRADIENTS: [(f64, f64); 8] =
        [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (D, D), (-D, D), (D, -D), (-D, -D)];
    let corner = |ix: i64, iy: i64| {
        let mut h = seed ^ (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (iy as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        h = (h ^ (h >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 29)).wrapping_mul(0x94D0_49BB_1331_11EB);
        GRADIENTS[((h ^ (h >> 32)) & 7) as usize]
    };
    let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i64, fy as i64);
    let (dx, dy) = (x - fx, y - fy);
    let dot = |cx: i64, cy: i64, ox: f64, oy: f64| {
        let (gx, gy) = corner(ix.wrapping_add(cx), iy.wrapping_add(cy));
        gx * ox + gy * oy
    };
    let (u, v) = (fade(dx), fade(dy));
    let top = dot(0, 0, dx, dy) + u * (dot(1, 0, dx - 1.0, dy) - dot(0, 0, dx, dy));
    let bottom = dot(0, 1, dx, dy - 1.0) + u * (dot(1, 1, dx - 1.0, dy - 1.0) - dot(0, 1, dx, dy - 1.0));
    // 2D gradient noise stays within ±√2/2: scaled to ±1.
    ((top + v * (bottom - top)) * std::f64::consts::SQRT_2).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_values() {
        let mut a = Rng::from_seed(42);
        let mut b = Rng::from_seed(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::from_seed(1).next_u64(), Rng::from_seed(2).next_u64());
    }

    #[test]
    fn ranges_are_inclusive_and_bounded() {
        let mut rng = Rng::from_seed(7);
        let (mut saw_min, mut saw_max) = (false, false);
        for _ in 0..10_000 {
            let v = rng.range_i64(-3, 3);
            assert!((-3..=3).contains(&v));
            saw_min |= v == -3;
            saw_max |= v == 3;
            let u = rng.range_u64(10, 12);
            assert!((10..=12).contains(&u));
            let f = rng.unit_f64();
            assert!((0.0..1.0).contains(&f));
        }
        assert!(saw_min && saw_max);
        assert_eq!(rng.range_i64(5, 5), 5);
        // Full ranges do not overflow.
        rng.range_i64(i64::MIN, i64::MAX);
        rng.range_u64(0, u64::MAX);
    }

    #[test]
    fn noise_is_smooth_bounded_and_seeded() {
        assert_eq!(noise_2d(3.0, -7.0, 1), 0.0);
        assert_eq!(noise_2d(0.3, 0.7, 5), noise_2d(0.3, 0.7, 5));
        let (mut min, mut max) = (f64::MAX, f64::MIN);
        let mut differs = false;
        for i in 0..2_000 {
            let (x, y) = (f64::from(i) * 0.137, f64::from(i) * 0.071 - 40.0);
            let n = noise_2d(x, y, 42);
            assert!((-1.0..=1.0).contains(&n));
            // Close points give close values.
            assert!((noise_2d(x + 0.001, y, 42) - n).abs() < 0.01);
            min = min.min(n);
            max = max.max(n);
            differs |= noise_2d(x, y, 43) != n;
        }
        assert!(min < -0.4 && max > 0.4, "{min} {max}");
        assert!(differs, "the seed changes the noise");
    }
}
