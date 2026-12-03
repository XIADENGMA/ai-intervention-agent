//! Whether the tab bar has tabs beyond one of its edges.
//!
//! The page marks the bar with `data-overflow-left` and `data-overflow-right`, and the style
//! sheet draws a fade on the edge that has more tabs behind it. This is the arithmetic of
//! `_updateTabsOverflowHint` in `multi_task.js`. The page reads three numbers of the bar and
//! passes them in.

/// Which edges have tabs behind them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overflow {
    pub left: bool,
    pub right: bool,
}

/// `x || 0` for a number. A browser that has not laid out the bar answers 0 or NaN.
fn or_zero(x: f64) -> f64 {
    if x.is_nan() { 0.0 } else { x }
}

/// The flags for a bar scrolled `scroll_left` pixels, `client_width` wide on screen and
/// `scroll_width` wide in all. One pixel of slack on each edge keeps rounding from showing a fade
/// on a bar that fits.
pub fn overflow(scroll_left: f64, client_width: f64, scroll_width: f64) -> Overflow {
    let left = or_zero(scroll_left);
    let shown = or_zero(client_width);
    let total = or_zero(scroll_width);
    Overflow {
        left: left > 1.0,
        right: left + shown < total - 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_that_fits_has_no_fade() {
        assert_eq!(
            overflow(0.0, 300.0, 300.0),
            Overflow {
                left: false,
                right: false
            }
        );
    }

    #[test]
    fn a_bar_that_is_not_laid_out_has_no_fade() {
        assert_eq!(
            overflow(f64::NAN, f64::NAN, f64::NAN),
            Overflow {
                left: false,
                right: false
            }
        );
    }
}
