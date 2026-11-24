//! Deterministic maths. Transcendental functions come from the pure-Rust `libm` so every
//! platform computes identical bits; the standard library versions are forbidden in this
//! crate (`clippy.toml`).

/// Milli-units per navigation cell: positions are stored in 1/1000 cells.
pub const MILLI: i64 = 1000;

pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

/// `x · x`, exactly: the one square the simulation takes (`powi` is banned, its rounding
/// for other exponents being unspecified).
pub fn sq(x: f64) -> f64 {
    x * x
}

/// Largest integer whose square is at most `n`.
///
/// Below 2^52 the hardware square root answers: `n` converts exactly, the root is
/// correctly rounded (IEEE 754, so the same bits everywhere) and never falls below the
/// true floor, and rounding can lift it to the next integer only when `n` lies just under
/// a square, which the one correction undoes. The software root covers the rest.
pub fn isqrt(n: u64) -> u64 {
    if n < 1 << 52 {
        let root = (n as f64).sqrt() as u64;
        if root * root > n { root - 1 } else { root }
    } else {
        n.isqrt()
    }
}

/// Smallest integer whose square is at least `n`.
pub fn isqrt_ceil(n: u64) -> u64 {
    let root = isqrt(n);
    if root * root == n { root } else { root + 1 }
}

/// Integer length of `(dx, dy)`, rounded up.
pub fn length_ceil(dx: i64, dy: i64) -> u64 {
    isqrt_ceil(dx.unsigned_abs().pow(2) + dy.unsigned_abs().pow(2))
}

/// The old game's `Math.round`: halves toward positive infinity, exactly (adding 0.5
/// first would round 0.49999999999999994 up).
pub fn round_half_up(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `floor(x + 0.5)`, the old game's rounding of ability and regeneration amounts. It
/// differs from [`round_half_up`] only just below a half (0.49999999999999994 rounds up), so
/// the two stay apart: each matches the arithmetic its callers always had.
pub fn add_half_floor(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Integer `round(a · b / c)` with halves up, as [`round_half_up`]; 0 when `c` is not
/// positive (a step or a look-ahead of no length moves nothing).
pub fn round_ratio(a: i64, b: i64, c: i64) -> i64 {
    if c <= 0 {
        return 0;
    }
    (2 * a * b + c).div_euclid(2 * c)
}

/// Floor division that rounds toward negative infinity for negative numerators.
pub fn div_floor(a: i64, b: i64) -> i64 {
    a.div_euclid(b) - if b < 0 && a.rem_euclid(b) != 0 { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_round_up() {
        assert_eq!(round_half_up(2.5), 3.0);
        assert_eq!(round_half_up(-2.5), -2.0);
        assert_eq!(round_half_up(-0.5), 0.0);
        assert_eq!(round_half_up(0.49999999999999994), 0.0);
        assert_eq!(round_half_up(1234.4999), 1234.0);
        assert_eq!(round_ratio(10, 1, 4), 3);
        assert_eq!(round_ratio(-10, 1, 4), -2);
        assert_eq!(round_ratio(500, 0, 7), 0);
        assert_eq!(round_ratio(500, 3, 0), 0);
    }

    #[test]
    fn integer_roots_bracket_the_value() {
        for n in [
            0u64,
            1,
            2,
            3,
            4,
            15,
            16,
            17,
            1_000_000,
            999_999,
            u32::MAX as u64,
        ] {
            let (low, high) = (isqrt(n), isqrt_ceil(n));
            assert!(low * low <= n && (low + 1) * (low + 1) > n, "{n}");
            assert!(
                high * high >= n && (high == 0 || (high - 1) * (high - 1) < n),
                "{n}"
            );
        }
        // The hardware root agrees with the exact one, around every square too.
        let mut n = 1u64;
        while n < 1 << 31 {
            for m in [n - 1, n, n + 1, n * n - 1, n * n, n * n + 1] {
                assert_eq!(isqrt(m), m.isqrt(), "{m}");
            }
            n = n * 3 / 2 + 1;
        }
        for k in 26..=27u64 {
            // Squares either side of the hardware root's 2^52 bound.
            for r in [(1 << k) - 1, 1 << k, (1 << k) + 1] {
                for m in [r * r - 1, r * r, r * r + 1] {
                    assert_eq!(isqrt(m), m.isqrt(), "{m}");
                }
            }
        }
        for m in 0..100_000u64 {
            assert_eq!(isqrt(m), m.isqrt(), "{m}");
        }
        assert_eq!(length_ceil(3, -4), 5);
        assert_eq!(length_ceil(1, 1), 2);
    }

    #[test]
    fn floor_division_rounds_down() {
        assert_eq!(div_floor(7, 2), 3);
        assert_eq!(div_floor(-7, 2), -4);
        assert_eq!(div_floor(-8, 2), -4);
        assert_eq!(div_floor(7, -2), -4);
    }

    /// Fixed vectors pin the libm results, so a dependency change that alters bits fails here
    /// rather than as a desync.
    #[test]
    fn transcendentals_are_pinned() {
        assert_eq!(sin(1.0).to_bits(), 0x3FEA_ED54_8F09_0CEE);
        assert_eq!(cos(1.0).to_bits(), 0x3FE1_4A28_0FB5_068C);
        assert_eq!(atan2(1.0, 2.0).to_bits(), 0x3FDD_AC67_0561_BB4F);
        assert_eq!(hypot(3.0, 4.0), 5.0);
    }
}
