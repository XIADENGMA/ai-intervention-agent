//! Where the slash list goes and how it scrolls.
//!
//! Port of `position` and `revealRow` of `slash-commands.js`. The picker rules live in
//! [`crate::slash`]. That module leaves the placing to the web layer, because it needs the
//! browser to measure the answer box. The arithmetic needs no browser. This module holds it, so
//! that one replay can prove it against the old file.
//!
//! The list sits below the answer box when there is room for the tallest list there, or when
//! there is more room below than above. Else it sits above. It is never narrower than 260 px or
//! wider than 560 px, and it never leaves the visible area of the page. The visible area is the
//! visual viewport when the browser has one, else the window. A phone that shows its keyboard
//! shrinks the visual viewport and not the window, which is why the list follows the viewport.
//!
//! Every number comes from the browser and is finite. The results are whole pixels. They are
//! rounded the way `Math.round` rounds, with halves going up.

use crate::jscompat::math_round;

/// The tallest the list gets, in pixels.
pub const POPUP_MAX_HEIGHT: f64 = 320.0;
/// The room that the list is given at least, in pixels. A list that has less room than this
/// still gets this height, and then covers part of the answer box or leaves the view.
pub const POPUP_MIN_HEIGHT: f64 = 96.0;
/// The widest the list gets, in pixels.
pub const POPUP_MAX_WIDTH: f64 = 560.0;
/// The narrowest the list gets, in pixels, on a view that is wide enough.
pub const POPUP_MIN_WIDTH: f64 = 260.0;
/// The space between the answer box and the list, in pixels.
pub const POPUP_GAP: f64 = 6.0;
/// The space that the list keeps from the edge of the view, in pixels.
pub const VIEWPORT_MARGIN: f64 = 8.0;

/// `getBoundingClientRect()` of the answer box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// A rectangle from its corner and its size. The browser computes `right` and `bottom` the
    /// same way for a box with a positive size.
    pub fn from_size(left: f64, top: f64, width: f64, height: f64) -> Self {
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
            width,
            height,
        }
    }
}

/// The part of the page that the user sees: `visualViewport` with its `offsetLeft`, `offsetTop`,
/// `width` and `height`, or the window from the origin with `innerWidth` and `innerHeight` when
/// the browser has no visual viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Viewport {
    /// The window, for a browser without a visual viewport.
    pub fn window(width: f64, height: f64) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width,
            height,
        }
    }
}

/// Which edge of the list is fixed to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// The list is below the answer box. `top` is its `style.top`, and `style.bottom` is `auto`.
    Below { top: i64 },
    /// The list is above the answer box. `bottom` is its `style.bottom`, and `style.top` is
    /// `auto`.
    Above { bottom: i64 },
}

/// The style that the list gets, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub left: i64,
    pub width: i64,
    pub max_height: i64,
    pub anchor: Anchor,
}

/// What the page does with the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The answer box has no size or lies outside the view. The page closes the list.
    Close,
    Open(Placement),
}

fn pixels(value: f64) -> i64 {
    // The cast saturates, and `Math.round` of a finite number is a whole number.
    math_round(value) as i64
}

/// Decides where the list goes. Port of `position`.
///
/// `document_height` is `document.documentElement.clientHeight`. The list is anchored from the
/// bottom of the page when it sits above the answer box, and that edge is measured from the
/// bottom of the document and not from the bottom of the view.
pub fn place(rect: &Rect, viewport: &Viewport, document_height: f64) -> Place {
    if rect.width == 0.0 && rect.height == 0.0 {
        return Place::Close;
    }
    let Viewport {
        left,
        top,
        width,
        height,
    } = *viewport;
    if rect.bottom <= top
        || rect.top >= top + height
        || rect.right <= left
        || rect.left >= left + width
    {
        return Place::Close;
    }
    let space_above = rect.top - top - POPUP_GAP - VIEWPORT_MARGIN;
    let space_below = top + height - rect.bottom - POPUP_GAP - VIEWPORT_MARGIN;
    let below = space_below >= POPUP_MAX_HEIGHT || space_below >= space_above;
    let room = POPUP_MIN_HEIGHT.max(if below { space_below } else { space_above });
    let popup_width = POPUP_MIN_WIDTH.min(width - 2.0 * VIEWPORT_MARGIN).max(
        rect.width
            .min(POPUP_MAX_WIDTH)
            .min(width - 2.0 * VIEWPORT_MARGIN),
    );
    let popup_left =
        (left + VIEWPORT_MARGIN).max(rect.left.min(left + width - popup_width - VIEWPORT_MARGIN));
    Place::Open(Placement {
        left: pixels(popup_left),
        width: pixels(popup_width),
        max_height: pixels(POPUP_MAX_HEIGHT.min(room)),
        anchor: if below {
            Anchor::Below {
                top: pixels(rect.bottom + POPUP_GAP),
            }
        } else {
            Anchor::Above {
                bottom: pixels(document_height - rect.top + POPUP_GAP),
            }
        },
    })
}

/// The `scrollTop` that brings a row into view, or `None` when the row is in view. Port of
/// `revealRow`. `row_top` is the `offsetTop` of the row and `row_height` its `offsetHeight`.
/// `scroll_top` and `client_height` are those of the list. A row above the view goes to the top.
/// A row below it goes to the bottom.
pub fn reveal(row_top: f64, row_height: f64, scroll_top: f64, client_height: f64) -> Option<f64> {
    let bottom = row_top + row_height;
    if row_top < scroll_top {
        Some(row_top)
    } else if bottom > scroll_top + client_height {
        Some(bottom - client_height)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(rect: Rect, viewport: Viewport, document_height: f64) -> Placement {
        match place(&rect, &viewport, document_height) {
            Place::Open(placement) => placement,
            Place::Close => panic!("the list closed"),
        }
    }

    #[test]
    fn a_box_with_room_below_gets_the_list_below() {
        let rect = Rect::from_size(20.0, 100.0, 600.0, 120.0);
        let got = open(rect, Viewport::window(800.0, 700.0), 700.0);
        assert_eq!(got.anchor, Anchor::Below { top: 226 });
        assert_eq!((got.left, got.width, got.max_height), (20, 560, 320));
    }

    #[test]
    fn a_box_near_the_bottom_gets_the_list_above() {
        let rect = Rect::from_size(20.0, 400.0, 600.0, 120.0);
        let got = open(rect, Viewport::window(800.0, 700.0), 700.0);
        assert_eq!(got.anchor, Anchor::Above { bottom: 306 });
        assert_eq!(got.max_height, 320);
    }

    #[test]
    fn the_list_follows_the_visual_viewport() {
        let rect = Rect::from_size(10.0, 100.0, 300.0, 60.0);
        let view = Viewport {
            left: 0.0,
            top: 0.0,
            width: 390.0,
            height: 300.0,
        };
        let got = open(rect, view, 844.0);
        // 300 - 160 - 6 - 8 = 126 below, and 100 - 0 - 6 - 8 = 86 above.
        assert_eq!(got.anchor, Anchor::Below { top: 166 });
        assert_eq!(got.max_height, 126);
    }

    #[test]
    fn a_box_outside_the_view_closes_the_list() {
        let rect = Rect::from_size(20.0, -200.0, 300.0, 100.0);
        assert_eq!(
            place(&rect, &Viewport::window(800.0, 700.0), 700.0),
            Place::Close
        );
        let empty = Rect::from_size(20.0, 100.0, 0.0, 0.0);
        assert_eq!(
            place(&empty, &Viewport::window(800.0, 700.0), 700.0),
            Place::Close
        );
    }

    #[test]
    fn halves_round_up() {
        let rect = Rect::from_size(20.5, 100.0, 300.0, 50.0);
        let got = open(rect, Viewport::window(800.0, 700.0), 700.0);
        assert_eq!(got.left, 21);
        let rect = Rect::from_size(-0.5, 100.0, 300.0, 50.0);
        let got = open(rect, Viewport::window(800.0, 700.0), 700.0);
        // The left edge is pushed to the margin, so the half never reaches the rounding.
        assert_eq!(got.left, 8);
    }

    #[test]
    fn a_row_scrolls_into_view() {
        assert_eq!(reveal(0.0, 30.0, 0.0, 96.0), None);
        assert_eq!(reveal(90.0, 30.0, 0.0, 96.0), Some(24.0));
        assert_eq!(reveal(10.0, 30.0, 50.0, 96.0), Some(10.0));
        assert_eq!(reveal(66.0, 30.0, 0.0, 96.0), None);
    }
}
