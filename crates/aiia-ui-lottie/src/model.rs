//! The animation as the renderer reads it.
//!
//! Parsing does the work that lottie-web does when it loads a file: it reads the static values,
//! rounds them the way lottie-web's typed arrays do, and builds, for every shape layer, the list of
//! styles with their path commands. After that a frame only needs the visible layers.

use crate::canvas::FillRule;
use crate::matrix::Matrix;
use crate::num::js_round;

/// A parsed animation. Build it with [`parse()`](crate::parse::parse).
#[derive(Clone, Debug)]
pub struct Animation {
    pub(crate) frame_rate: f64,
    pub(crate) in_point: f64,
    pub(crate) out_point: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) layers: Vec<Layer>,
    pub(crate) comps: Vec<Comp>,
}

impl Animation {
    /// Frames per second (`fr`).
    #[must_use]
    pub fn frame_rate(&self) -> f64 {
        self.frame_rate
    }

    /// The size of the drawing in animation units (`w`, `h`).
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        (self.width, self.height)
    }

    /// `Math.floor(op - ip)`: the length of one loop in frames.
    #[must_use]
    pub fn total_frames(&self) -> f64 {
        (self.out_point - self.in_point).floor()
    }

    /// `Math.round(ip)`: the frame that the first loop frame stands for.
    #[must_use]
    pub fn first_frame(&self) -> f64 {
        js_round(self.in_point)
    }

    /// The number of layers in the root composition.
    #[must_use]
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }
}

/// A precomposition from `assets`.
#[derive(Clone, Debug)]
pub(crate) struct Comp {
    pub layers: Vec<Layer>,
}

/// A layer of a composition.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub in_point: f64,
    pub out_point: f64,
    pub start: f64,
    pub stretch: f64,
    /// `hd`: lottie-web does not draw the layer.
    pub hidden: bool,
    /// The layer has a `bm` of 0. lottie-web then assigns `globalCompositeOperation`.
    pub has_blend_mode: bool,
    pub matrix: Matrix,
    pub opacity: f64,
    pub content: Content,
}

#[derive(Clone, Debug)]
pub(crate) enum Content {
    /// A precomposition layer: the composition and the size of its clip.
    Comp {
        comp: usize,
        width: f64,
        height: f64,
    },
    /// A shape layer, as the styles that lottie-web draws one after the other.
    Shapes(Vec<Style>),
}

/// One fill of a shape layer: what `CVShapeElement.drawLayer` draws for one entry of `stylesList`.
#[derive(Clone, Debug)]
pub(crate) struct Style {
    pub css: String,
    pub opacity: f64,
    pub rule: FillRule,
    pub pre_transform: Matrix,
    pub nodes: Vec<Node>,
}

/// A path command after the transform of the shape is applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Node {
    Move(f64, f64),
    Curve([f32; 6]),
    Close,
}
