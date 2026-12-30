//! Decibel / linear conversions and parameter mapping helpers.

pub fn db_to_lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Linear gain to dB; silence (and anything non-positive) maps to `floor_db`.
pub fn lin_to_db(lin: f64, floor_db: f64) -> f64 {
    if lin > 0.0 {
        (20.0 * lin.log10()).max(floor_db)
    } else {
        floor_db
    }
}

/// Linear map of a normalised value (clamped to 0..1) onto `lo..=hi`.
pub fn lin_map(n: f64, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * n.clamp(0.0, 1.0)
}

/// Logarithmic map of a normalised value (clamped to 0..1) onto `lo..=hi` (lo, hi > 0).
pub fn log_map(n: f64, lo: f64, hi: f64) -> f64 {
    lo * (hi / lo).powf(n.clamp(0.0, 1.0))
}

/// Inverse of [`lin_map`].
pub fn lin_unmap(v: f64, lo: f64, hi: f64) -> f64 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Inverse of [`log_map`].
pub fn log_unmap(v: f64, lo: f64, hi: f64) -> f64 {
    if v > 0.0 {
        ((v / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_roundtrip() {
        for db in [-60.0, -12.0, 0.0, 6.0] {
            assert!((lin_to_db(db_to_lin(db), -200.0) - db).abs() < 1e-9);
        }
        assert_eq!(lin_to_db(0.0, -90.0), -90.0);
    }

    #[test]
    fn maps_are_inverse() {
        for n in [0.0, 0.25, 0.5, 0.9, 1.0] {
            assert!((log_unmap(log_map(n, 20.0, 20000.0), 20.0, 20000.0) - n).abs() < 1e-12);
            assert!((lin_unmap(lin_map(n, -18.0, 18.0), -18.0, 18.0) - n).abs() < 1e-12);
        }
        assert_eq!(log_map(0.0, 20.0, 20000.0), 20.0);
        assert!((log_map(1.0, 20.0, 20000.0) - 20000.0).abs() < 1e-9);
    }
}
