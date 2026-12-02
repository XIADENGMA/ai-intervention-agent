//! The drawing surface the renderer talks to.
//!
//! [`Canvas2d`] has the calls that lottie-web's canvas renderer makes and no others. The browser
//! implements it over `CanvasRenderingContext2D` (see `web`). [`RecordingCanvas`] implements it by
//! writing every call to a list, which is how the host tests compare the renderer with the calls
//! that lottie-web makes.

use serde_json::Value;

/// How a path is filled: `fill("nonzero")` or `fill("evenodd")`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

impl FillRule {
    /// The string the canvas API takes.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NonZero => "nonzero",
            Self::EvenOdd => "evenodd",
        }
    }
}

/// The part of a 2D canvas that the renderer needs.
pub trait Canvas2d {
    /// Set `canvas.width` and then `canvas.height`. A real canvas clears its bitmap and resets
    /// its state when either is set.
    fn set_size(&mut self, width: f64, height: f64);
    fn save(&mut self);
    fn restore(&mut self);
    fn set_transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64);
    fn begin_path(&mut self);
    fn close_path(&mut self);
    fn move_to(&mut self, x: f64, y: f64);
    fn line_to(&mut self, x: f64, y: f64);
    fn bezier_curve_to(&mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64);
    fn rect(&mut self, x: f64, y: f64, width: f64, height: f64);
    fn clip(&mut self);
    fn fill(&mut self, rule: FillRule);
    fn clear_rect(&mut self, x: f64, y: f64, width: f64, height: f64);
    fn set_fill_style(&mut self, css: &str);
    fn set_global_alpha(&mut self, alpha: f64);
    /// `globalCompositeOperation`. lottie-web assigns `"source-over"` and, for a layer without a
    /// blend mode, an empty string, which a canvas ignores as invalid.
    fn set_composite_operation(&mut self, operation: &str);
}

/// One call on the canvas, as lottie-web's mock canvas logs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetWidth(f64),
    SetHeight(f64),
    Save,
    Restore,
    SetTransform([f64; 6]),
    BeginPath,
    ClosePath,
    MoveTo(f64, f64),
    LineTo(f64, f64),
    BezierCurveTo([f64; 6]),
    Rect([f64; 4]),
    Clip,
    Fill(FillRule),
    ClearRect([f64; 4]),
    SetFillStyle(String),
    SetGlobalAlpha(f64),
    SetCompositeOperation(String),
}

/// A JSON number the way `JSON.stringify` writes it: whole numbers without a fraction.
///
/// The vector files come from JavaScript, so a whole number there reads back as an integer. The
/// comparison of two JSON values is by text, so this keeps `20` and `20.0` from differing.
#[must_use]
pub fn json_number(x: f64) -> Value {
    if x.is_finite() && x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
        Value::from(x as i64)
    } else {
        serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
    }
}

impl Call {
    /// The entry that lottie-web's mock canvas writes for this call: `["moveTo", 1, 2]`, or
    /// `["set", "fillStyle", "rgb(1,2,3)"]` for an assignment.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let numbers = |name: &str, values: &[f64]| {
            let mut entry = vec![Value::from(name)];
            entry.extend(values.iter().copied().map(json_number));
            Value::Array(entry)
        };
        let set = |name: &str, value: Value| {
            Value::Array(vec![Value::from("set"), Value::from(name), value])
        };
        match self {
            Self::SetWidth(w) => set("canvas.width", json_number(*w)),
            Self::SetHeight(h) => set("canvas.height", json_number(*h)),
            Self::Save => numbers("save", &[]),
            Self::Restore => numbers("restore", &[]),
            Self::SetTransform(m) => numbers("setTransform", m),
            Self::BeginPath => numbers("beginPath", &[]),
            Self::ClosePath => numbers("closePath", &[]),
            Self::MoveTo(x, y) => numbers("moveTo", &[*x, *y]),
            Self::LineTo(x, y) => numbers("lineTo", &[*x, *y]),
            Self::BezierCurveTo(p) => numbers("bezierCurveTo", p),
            Self::Rect(r) => numbers("rect", r),
            Self::Clip => numbers("clip", &[]),
            Self::Fill(rule) => Value::Array(vec![Value::from("fill"), Value::from(rule.as_str())]),
            Self::ClearRect(r) => numbers("clearRect", r),
            Self::SetFillStyle(css) => set("fillStyle", Value::from(css.as_str())),
            Self::SetGlobalAlpha(alpha) => set("globalAlpha", json_number(*alpha)),
            Self::SetCompositeOperation(op) => {
                set("globalCompositeOperation", Value::from(op.as_str()))
            }
        }
    }
}

/// A canvas that records its calls.
#[derive(Clone, Debug, Default)]
pub struct RecordingCanvas {
    pub calls: Vec<Call>,
}

impl RecordingCanvas {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Take the calls recorded so far and start an empty list.
    pub fn take(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }

    /// The recorded calls as the JSON that the recorders write.
    #[must_use]
    pub fn to_json(&self) -> Value {
        Value::Array(self.calls.iter().map(Call::to_json).collect())
    }
}

impl Canvas2d for RecordingCanvas {
    fn set_size(&mut self, width: f64, height: f64) {
        self.calls.push(Call::SetWidth(width));
        self.calls.push(Call::SetHeight(height));
    }

    fn save(&mut self) {
        self.calls.push(Call::Save);
    }

    fn restore(&mut self) {
        self.calls.push(Call::Restore);
    }

    fn set_transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
        self.calls.push(Call::SetTransform([a, b, c, d, e, f]));
    }

    fn begin_path(&mut self) {
        self.calls.push(Call::BeginPath);
    }

    fn close_path(&mut self) {
        self.calls.push(Call::ClosePath);
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.calls.push(Call::MoveTo(x, y));
    }

    fn line_to(&mut self, x: f64, y: f64) {
        self.calls.push(Call::LineTo(x, y));
    }

    fn bezier_curve_to(&mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64) {
        self.calls
            .push(Call::BezierCurveTo([c1x, c1y, c2x, c2y, x, y]));
    }

    fn rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.calls.push(Call::Rect([x, y, width, height]));
    }

    fn clip(&mut self) {
        self.calls.push(Call::Clip);
    }

    fn fill(&mut self, rule: FillRule) {
        self.calls.push(Call::Fill(rule));
    }

    fn clear_rect(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.calls.push(Call::ClearRect([x, y, width, height]));
    }

    fn set_fill_style(&mut self, css: &str) {
        self.calls.push(Call::SetFillStyle(css.to_owned()));
    }

    fn set_global_alpha(&mut self, alpha: f64) {
        self.calls.push(Call::SetGlobalAlpha(alpha));
    }

    fn set_composite_operation(&mut self, operation: &str) {
        self.calls
            .push(Call::SetCompositeOperation(operation.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn calls_become_the_entries_of_the_mock_canvas() {
        let mut canvas = RecordingCanvas::new();
        canvas.set_size(400.0, 300.5);
        canvas.move_to(1.0, -0.5);
        canvas.set_fill_style("rgb(1,2,3)");
        canvas.fill(FillRule::EvenOdd);
        assert_eq!(
            canvas.to_json(),
            json!([
                ["set", "canvas.width", 400],
                ["set", "canvas.height", 300.5],
                ["moveTo", 1, -0.5],
                ["set", "fillStyle", "rgb(1,2,3)"],
                ["fill", "evenodd"],
            ])
        );
    }

    #[test]
    fn whole_numbers_print_without_a_fraction() {
        assert_eq!(json_number(20.0).to_string(), "20");
        assert_eq!(json_number(-0.0).to_string(), "0");
        assert_eq!(json_number(0.25).to_string(), "0.25");
        assert_eq!(json_number(f64::NAN), Value::Null);
    }
}
