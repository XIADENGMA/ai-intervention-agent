//! Number rules of JavaScript that lottie-web depends on.
//!
//! lottie-web keeps most values in `Float32Array`s and some in plain numbers. The pixels only match
//! when the same values go through the same roundings. These helpers name the roundings.

/// What a store into a `Float32Array` does: round to the nearest `f32` (ties to even), then read
/// the value back as a double.
#[must_use]
pub fn f32r(x: f64) -> f64 {
    f64::from(x as f32)
}

/// `Math.round`: halves go up, also for negative numbers (`Math.round(-2.5)` is `-2`).
#[must_use]
pub fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_float32() {
        assert_eq!(f32r(1.0 / 3.0), 0.333_333_343_267_440_8);
        assert_eq!(f32r(600.0), 600.0);
        assert_eq!(f32r(0.1), 0.100_000_001_490_116_12);
    }

    #[test]
    fn rounds_halves_up() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
        assert_eq!(js_round(-0.4), 0.0);
        assert_eq!(js_round(7.0), 7.0);
    }
}
