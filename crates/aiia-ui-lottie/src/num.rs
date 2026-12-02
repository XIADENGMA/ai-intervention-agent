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

/// `String(x)` for a number, as ECMAScript defines it (`Number::toString` with radix 10).
///
/// Rust prints the shortest digits that read back to the same double, as JavaScript does. The two
/// differ in where they switch to exponent notation, so the digits come from `{:e}` and the layout
/// follows the rules of ECMA-262.
#[must_use]
pub fn js_number_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.to_owned();
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let scientific = format!("{:e}", x.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let k = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    // The value is 0.<digits> * 10^n.
    let n = exponent + 1;
    let body = if (k..=21).contains(&n) {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if (1..=21).contains(&n) {
        let (whole, fraction) = digits.split_at(n as usize);
        format!("{whole}.{fraction}")
    } else if (-5..=0).contains(&n) {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let sign_e = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{sign_e}{}", e.abs())
        } else {
            format!("{}.{}e{sign_e}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    format!("{sign}{body}")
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

    #[test]
    fn prints_like_javascript() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123_456_789.123, "123456789.123"),
            (0.000_001, "0.000001"),
            (0.000_000_1, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (0.333_333_343_267_440_8, "0.3333333432674408"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (5e-324, "5e-324"),
            (1.797_693_134_862_315_7e308, "1.7976931348623157e+308"),
        ] {
            assert_eq!(js_number_string(value), text, "{value:e}");
        }
    }
}
