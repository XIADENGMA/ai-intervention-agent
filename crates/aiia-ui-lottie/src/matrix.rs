//! The 2D part of lottie-web's `Matrix`.
//!
//! lottie-web keeps a 4x4 matrix in a `Float32Array(16)` and multiplies it in row-vector order:
//! `a.transform(b)` means "first a, then b". Every store rounds to `f32`, every product is made
//! in doubles. The animations here only use the entries 0, 1, 4, 5, 12 and 13, which are the six
//! numbers of a canvas transform, so this type keeps those six as `f32` and does the same
//! arithmetic. The other ten entries stay 0 or 1 for 2D content and drop out of every sum.

/// A 2D affine matrix with `f32` storage, laid out as canvas `setTransform(a, b, c, d, e, f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Matrix {
    /// The identity.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// All zeros. lottie-web starts the entries of its context stack like this.
    pub const ZERO: Self = Self {
        a: 0.0,
        b: 0.0,
        c: 0.0,
        d: 0.0,
        e: 0.0,
        f: 0.0,
    };

    /// Store six doubles the way a `Float32Array` does.
    #[must_use]
    pub fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Self {
            a: a as f32,
            b: b as f32,
            c: c as f32,
            d: d as f32,
            e: e as f32,
            f: f as f32,
        }
    }

    /// The six entries as doubles, in canvas order.
    #[must_use]
    pub fn components(&self) -> [f64; 6] {
        [
            f64::from(self.a),
            f64::from(self.b),
            f64::from(self.c),
            f64::from(self.d),
            f64::from(self.e),
            f64::from(self.f),
        ]
    }

    /// `Matrix.isIdentity`.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.a == 1.0
            && self.b == 0.0
            && self.c == 0.0
            && self.d == 1.0
            && self.e == 0.0
            && self.f == 0.0
    }

    /// `Matrix.transform`: this matrix first, then the one given by the six numbers.
    pub fn transform(&mut self, a2: f64, b2: f64, c2: f64, d2: f64, e2: f64, f2: f64) {
        let [a, b, c, d, e, f] = self.components();
        self.a = (a * a2 + b * c2) as f32;
        self.b = (a * b2 + b * d2) as f32;
        self.c = (c * a2 + d * c2) as f32;
        self.d = (c * b2 + d * d2) as f32;
        self.e = (e * a2 + f * c2 + e2) as f32;
        self.f = (e * b2 + f * d2 + f2) as f32;
    }

    /// `Matrix.multiply`: this matrix first, then `other`.
    pub fn multiply(&mut self, other: &Self) {
        let [a, b, c, d, e, f] = other.components();
        self.transform(a, b, c, d, e, f);
    }

    /// `Matrix.translate`. It does nothing for a zero offset, as lottie-web does.
    pub fn translate(&mut self, x: f64, y: f64) {
        if x != 0.0 || y != 0.0 {
            self.transform(1.0, 0.0, 0.0, 1.0, x, y);
        }
    }

    /// `Matrix.scale`. It does nothing for a scale of 1.
    pub fn scale(&mut self, x: f64, y: f64) {
        if x != 1.0 || y != 1.0 {
            self.transform(x, 0.0, 0.0, y, 0.0, 0.0);
        }
    }

    /// `Matrix.rotate` with the angle in radians. It does nothing for 0.
    pub fn rotate(&mut self, radians: f64) {
        if radians == 0.0 {
            return;
        }
        let (cos, sin) = (radians.cos(), radians.sin());
        self.transform(cos, -sin, sin, cos, 0.0, 0.0);
    }

    /// `Matrix.skewFromAxis`: three transforms, which lottie-web runs even for a zero skew.
    pub fn skew_from_axis(&mut self, skew: f64, axis: f64) {
        let (cos, sin) = (axis.cos(), axis.sin());
        self.transform(cos, sin, -sin, cos, 0.0, 0.0);
        self.transform(1.0, 0.0, skew.tan(), 1.0, 0.0, 0.0);
        self.transform(cos, -sin, sin, cos, 0.0, 0.0);
    }

    /// `Matrix.applyToPointArray` for a point with z = 0. The result is a plain double pair.
    #[must_use]
    pub fn apply_to_point(&self, x: f64, y: f64) -> (f64, f64) {
        if self.is_identity() {
            return (x, y);
        }
        let [a, b, c, d, e, f] = self.components();
        (x * a + y * c + e, x * b + y * d + f)
    }

    /// `Matrix.applyToTriplePoints`: three points in, six `f32` out.
    #[must_use]
    pub fn apply_to_triple(&self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) -> [f32; 6] {
        if self.is_identity() {
            return [p0[0], p0[1], p1[0], p1[1], p2[0], p2[1]];
        }
        let [a, b, c, d, e, f] = self.components();
        let map = |p: [f32; 2]| {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            [(x * a + y * c + e) as f32, (x * b + y * d + f) as f32]
        };
        let (m0, m1, m2) = (map(p0), map(p1), map(p2));
        [m0[0], m0[1], m1[0], m1[1], m2[0], m2[1]]
    }
}

/// The matrix of a transform property of lottie-web, for static values.
///
/// This is `TransformProperty.precalculateMatrix` and `getValue`: anchor, scale, skew and rotation
/// go into `pre`, then the position goes on top. `anchor`, `position` and `scale` are the
/// `Float32Array` values of the properties (the scale is already multiplied by 0.01), so the
/// caller rounds them to `f32` first. `rotation` and the skew angles are doubles in radians.
#[must_use]
pub fn property_matrix(
    anchor: [f64; 2],
    scale: [f64; 2],
    skew: Option<(f64, f64)>,
    rotation: f64,
    position: [f64; 2],
) -> Matrix {
    let mut matrix = Matrix::IDENTITY;
    matrix.translate(-anchor[0], -anchor[1]);
    matrix.scale(scale[0], scale[1]);
    if let Some((skew, axis)) = skew {
        matrix.skew_from_axis(-skew, axis);
    }
    matrix.rotate(-rotation);
    matrix.translate(position[0], position[1]);
    matrix
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_translate_and_scale() {
        let mut m = Matrix::IDENTITY;
        m.translate(-600.0, -600.0);
        m.translate(600.0, 600.0);
        assert!(m.is_identity());
        m.scale(1.0, 1.0);
        assert!(m.is_identity());
        m.rotate(0.0);
        assert!(m.is_identity());
    }

    #[test]
    fn products_go_left_to_right() {
        // First move by (10, 0), then scale by 2: the point (1, 0) ends at (22, 0).
        let mut m = Matrix::IDENTITY;
        m.translate(10.0, 0.0);
        m.scale(2.0, 2.0);
        assert_eq!(m.apply_to_point(1.0, 0.0), (22.0, 0.0));
    }

    #[test]
    fn stores_round_to_float32() {
        let mut m = Matrix::IDENTITY;
        m.translate(0.1, 0.0);
        assert_eq!(m.components()[4], 0.100_000_001_490_116_12);
    }

    #[test]
    fn rotation_turns_a_quarter() {
        let mut m = Matrix::IDENTITY;
        m.rotate(std::f64::consts::FRAC_PI_2);
        let (x, y) = m.apply_to_point(1.0, 0.0);
        assert!(x.abs() < 1e-7 && (y + 1.0).abs() < 1e-7, "{x} {y}");
    }

    #[test]
    fn triples_map_three_points() {
        let mut m = Matrix::IDENTITY;
        m.translate(1.0, 2.0);
        assert_eq!(
            m.apply_to_triple([0.0, 0.0], [1.0, 1.0], [2.0, 3.0]),
            [1.0, 2.0, 2.0, 3.0, 3.0, 5.0]
        );
    }
}
