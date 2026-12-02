//! The canvas renderer: `CanvasRendererBase`, `CVContextData`, `CVBaseElement`, `CVCompElement` and
//! `CVShapeElement.drawLayer` of lottie-web 5.12, for static content.
//!
//! The port is literal on purpose. It makes the same canvas calls in the same order as lottie-web,
//! including the ones that look redundant, so that a canvas gives the same pixels. The parts of
//! lottie-web that handle animated properties, masks, mattes and effects are not here.

use crate::canvas::{Canvas2d, FillRule};
use crate::matrix::Matrix;
use crate::model::{Animation, Content, Layer, Node, Style};

/// `CanvasContext`: one level of the saved state.
#[derive(Clone, Debug)]
struct Level {
    opacity: f64,
    transform: Matrix,
    fill_style: String,
}

impl Level {
    fn new() -> Self {
        Self {
            opacity: -1.0,
            transform: Matrix::ZERO,
            fill_style: String::new(),
        }
    }
}

/// `CVContextData`: the state that lottie-web keeps next to the canvas, so that it can skip
/// assignments the canvas already has.
#[derive(Clone, Debug)]
struct ContextData {
    stack: Vec<Level>,
    position: usize,
    transform: Matrix,
    current_opacity: f64,
    current_fill_style: String,
    applied_fill_style: String,
}

impl ContextData {
    fn new() -> Self {
        Self {
            stack: (0..15).map(|_| Level::new()).collect(),
            position: 0,
            transform: Matrix::IDENTITY,
            current_opacity: 1.0,
            current_fill_style: String::new(),
            applied_fill_style: String::new(),
        }
    }

    /// `reset`: back to the first level. The canvas keeps what it has.
    fn reset(&mut self) {
        self.position = 0;
        self.transform = Matrix::IDENTITY;
        self.stack[0].opacity = 1.0;
    }

    /// `save(t)`: the native `save()` happens only when `native` is set.
    fn save(&mut self, canvas: &mut dyn Canvas2d, native: bool) {
        if native {
            canvas.save();
        }
        self.stack[self.position].transform = self.transform;
        self.position += 1;
        while self.stack.len() <= self.position {
            self.stack.push(Level::new());
        }
        let below = self.stack[self.position - 1].clone();
        let level = &mut self.stack[self.position];
        level.opacity = below.opacity;
        level.fill_style = below.fill_style;
    }

    /// `restore(t)`.
    fn restore(&mut self, canvas: &mut dyn Canvas2d, native: bool) {
        self.position -= 1;
        let level = self.stack[self.position].clone();
        self.transform = level.transform;
        if native {
            canvas.restore();
            self.applied_fill_style
                .clone_from(&self.stack[self.position + 1].fill_style);
        }
        let [a, b, c, d, e, f] = level.transform.components();
        canvas.set_transform(a, b, c, d, e, f);
        if native || (level.opacity != -1.0 && self.current_opacity != level.opacity) {
            canvas.set_global_alpha(level.opacity);
            self.current_opacity = level.opacity;
        }
        self.current_fill_style = level.fill_style;
    }

    /// `transform(props)`: the matrix goes under the current one and the canvas gets the product.
    fn transform(&mut self, canvas: &mut dyn Canvas2d, matrix: &Matrix) {
        let mut product = *matrix;
        product.multiply(&self.transform);
        self.transform = product;
        let [a, b, c, d, e, f] = product.components();
        canvas.set_transform(a, b, c, d, e, f);
    }

    /// `opacity(t)`. The canvas gets the factor `t` and not the product that the stack keeps. That
    /// is what lottie-web does, and it matters for a layer inside a layer that is not opaque.
    fn opacity(&mut self, canvas: &mut dyn Canvas2d, factor: f64) {
        let level = &mut self.stack[self.position];
        let product = level.opacity * if factor < 0.0 { 0.0 } else { factor };
        if level.opacity != product {
            if self.current_opacity != factor {
                canvas.set_global_alpha(factor);
                self.current_opacity = factor;
            }
            level.opacity = product;
        }
    }

    /// `fillStyle(t)`: the canvas gets it at the next `fill`.
    fn fill_style(&mut self, css: &str) {
        let level = &mut self.stack[self.position];
        if level.fill_style != css {
            css.clone_into(&mut self.current_fill_style);
            css.clone_into(&mut level.fill_style);
        }
    }

    /// `fill(rule)`.
    fn fill(&mut self, canvas: &mut dyn Canvas2d, rule: FillRule) {
        if self.applied_fill_style != self.current_fill_style {
            self.applied_fill_style.clone_from(&self.current_fill_style);
            canvas.set_fill_style(&self.applied_fill_style);
        }
        canvas.fill(rule);
    }
}

/// What lottie-web remembers of the last `globalCompositeOperation` it assigned.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BlendCache {
    /// Nothing assigned yet, which is also what a layer without `bm` compares equal to.
    Unset,
    /// The `bm` number of the layer that assigned last.
    Mode(f64),
    /// A precomposition layer ended and wrote its own name.
    SourceOver,
}

/// The state of one layer in one composition: the flags lottie-web keeps in its elements.
#[derive(Clone, Debug)]
struct Element {
    is_in_range: bool,
    hidden: bool,
    /// For a precomposition layer: `renderedFrame`, the time its layers are asked for.
    rendered_frame: f64,
    children: Vec<Element>,
}

/// The values that every element reads and writes: `globalData` of lottie-web.
#[derive(Clone, Copy, Debug)]
struct Globals {
    modified: bool,
    blend: BlendCache,
}

/// `transformCanvas`: the base transform of the whole drawing.
#[derive(Clone, Copy, Debug)]
struct TransformCanvas {
    width: f64,
    height: f64,
}

/// The canvas renderer of one animation.
#[derive(Clone, Debug)]
pub struct Renderer {
    animation: Animation,
    dpr: f64,
    context: ContextData,
    elements: Vec<Element>,
    globals: Globals,
    rendered_frame: f64,
    transform_canvas: TransformCanvas,
}

impl Renderer {
    /// `new CanvasRenderer`, `configAnimation` and `buildAllItems`, without the canvas part.
    ///
    /// `dpr` is `window.devicePixelRatio` at creation. It does not change afterwards.
    #[must_use]
    pub fn new(animation: Animation, dpr: f64) -> Self {
        let elements = build_elements(&animation, &animation.layers);
        let transform_canvas = TransformCanvas {
            width: animation.width,
            height: animation.height,
        };
        Self {
            animation,
            dpr,
            context: ContextData::new(),
            elements,
            globals: Globals {
                modified: false,
                blend: BlendCache::Unset,
            },
            rendered_frame: -1.0,
            transform_canvas,
        }
    }

    /// The animation that is drawn.
    #[must_use]
    pub fn animation(&self) -> &Animation {
        &self.animation
    }

    /// `renderedFrame`: the last frame number that was drawn, or -1.
    #[must_use]
    pub fn rendered_frame(&self) -> f64 {
        self.rendered_frame
    }

    /// `updateContainerSize()`: size the bitmap from the size of the container, set the base
    /// transform and clip, and draw the last frame again. With `meet` and `xMidYMid`, which is
    /// what the page asks for.
    pub fn update_container_size(
        &mut self,
        canvas: &mut dyn Canvas2d,
        css_width: f64,
        css_height: f64,
    ) {
        self.context.reset();
        let (i, r) = (css_width, css_height);
        let dpr = self.dpr;
        canvas.set_size(i * dpr, r * dpr);
        let (w, h) = (self.transform_canvas.width, self.transform_canvas.height);
        let screen = i / r;
        let aspect = w / h;
        let scale = if aspect > screen {
            i / (w / dpr)
        } else {
            r / (h / dpr)
        };
        let tx = if aspect < screen {
            (i - w * (r / h)) / 2.0 * dpr
        } else {
            0.0
        };
        let ty = if aspect > screen {
            (r - h * (i / w)) / 2.0 * dpr
        } else {
            0.0
        };
        let base = Matrix::new(scale, 0.0, 0.0, scale, tx, ty);
        self.context.transform(canvas, &base);
        canvas.begin_path();
        canvas.rect(0.0, 0.0, w, h);
        canvas.close_path();
        canvas.clip();
        self.render_frame(canvas, self.rendered_frame, true);
    }

    /// `renderFrame(num, force)`.
    pub fn render_frame(&mut self, canvas: &mut dyn Canvas2d, frame: f64, force: bool) {
        if !(self.rendered_frame != frame || force) || frame == -1.0 {
            return;
        }
        self.rendered_frame = frame;
        self.globals.modified = force;
        let layers = &self.animation.layers;
        for index in (0..layers.len()).rev() {
            prepare(
                &self.animation,
                &layers[index],
                &mut self.elements[index],
                frame - layers[index].start,
                &mut self.globals,
            );
        }
        if self.globals.modified {
            canvas.clear_rect(
                0.0,
                0.0,
                self.transform_canvas.width,
                self.transform_canvas.height,
            );
            for index in (0..layers.len()).rev() {
                draw(
                    &self.animation,
                    &layers[index],
                    &mut self.elements[index],
                    canvas,
                    &mut self.context,
                    &mut self.globals,
                );
            }
        }
    }
}

fn build_elements(animation: &Animation, layers: &[Layer]) -> Vec<Element> {
    layers
        .iter()
        .map(|layer| Element {
            is_in_range: false,
            hidden: true,
            rendered_frame: 0.0,
            children: match &layer.content {
                Content::Comp { comp, .. } => {
                    build_elements(animation, &animation.comps[*comp].layers)
                }
                Content::Shapes(_) => Vec::new(),
            },
        })
        .collect()
}

/// `prepareFrame(t)`: decide which layers are in range and note every change.
fn prepare(
    animation: &Animation,
    layer: &Layer,
    element: &mut Element,
    time: f64,
    globals: &mut Globals,
) {
    // checkLayerLimits
    if layer.in_point - layer.start <= time && layer.out_point - layer.start > time {
        if !element.is_in_range {
            globals.modified = true;
            element.is_in_range = true;
            element.hidden = false;
        }
    } else if element.is_in_range {
        globals.modified = true;
        element.is_in_range = false;
        element.hidden = true;
    }
    if let Content::Comp { comp, .. } = &layer.content
        && element.is_in_range
    {
        element.rendered_frame = time / layer.stretch;
        let inner = &animation.comps[*comp].layers;
        for index in (0..inner.len()).rev() {
            let child_time = element.rendered_frame - inner[index].start;
            prepare(
                animation,
                &inner[index],
                &mut element.children[index],
                child_time,
                globals,
            );
        }
    }
}

/// `CVBaseElement.renderFrame`.
fn draw(
    animation: &Animation,
    layer: &Layer,
    element: &mut Element,
    canvas: &mut dyn Canvas2d,
    context: &mut ContextData,
    globals: &mut Globals,
) {
    if element.hidden || layer.hidden {
        return;
    }
    set_blend_mode(layer, canvas, globals);
    let is_comp = matches!(layer.content, Content::Comp { .. });
    context.save(canvas, is_comp);
    context.transform(canvas, &layer.matrix);
    context.opacity(canvas, layer.opacity);
    match &layer.content {
        Content::Comp {
            comp,
            width,
            height,
        } => {
            canvas.begin_path();
            canvas.move_to(0.0, 0.0);
            canvas.line_to(*width, 0.0);
            canvas.line_to(*width, *height);
            canvas.line_to(0.0, *height);
            canvas.line_to(0.0, 0.0);
            canvas.clip();
            let inner = &animation.comps[*comp].layers;
            for index in (0..inner.len()).rev() {
                draw(
                    animation,
                    &inner[index],
                    &mut element.children[index],
                    canvas,
                    context,
                    globals,
                );
            }
        }
        Content::Shapes(styles) => draw_styles(styles, canvas, context),
    }
    context.restore(canvas, is_comp);
    if is_comp {
        globals.blend = BlendCache::SourceOver;
    }
}

/// `setBlendMode`: the canvas gets the composite operation when the layer's `bm` differs from the
/// one assigned last.
fn set_blend_mode(layer: &Layer, canvas: &mut dyn Canvas2d, globals: &mut Globals) {
    let wanted = if layer.has_blend_mode {
        BlendCache::Mode(0.0)
    } else {
        BlendCache::Unset
    };
    if globals.blend != wanted {
        globals.blend = wanted;
        canvas.set_composite_operation(if layer.has_blend_mode {
            "source-over"
        } else {
            ""
        });
    }
}

/// `CVShapeElement.drawLayer`.
fn draw_styles(styles: &[Style], canvas: &mut dyn Canvas2d, context: &mut ContextData) {
    for style in styles {
        if style.opacity == 0.0 {
            continue;
        }
        context.save(canvas, false);
        context.fill_style(&style.css);
        context.opacity(canvas, style.opacity);
        canvas.begin_path();
        context.transform(canvas, &style.pre_transform);
        for node in &style.nodes {
            match node {
                Node::Move(x, y) => canvas.move_to(*x, *y),
                Node::Curve(points) => canvas.bezier_curve_to(
                    f64::from(points[0]),
                    f64::from(points[1]),
                    f64::from(points[2]),
                    f64::from(points[3]),
                    f64::from(points[4]),
                    f64::from(points[5]),
                ),
                Node::Close => canvas.close_path(),
            }
        }
        context.fill(canvas, style.rule);
        context.restore(canvas, false);
    }
}
