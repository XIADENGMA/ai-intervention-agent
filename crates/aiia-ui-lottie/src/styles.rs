//! From the shape items of a layer to the styles that lottie-web draws.
//!
//! This is `CVShapeElement.searchShapes`, `renderShape` and `renderStyledShape` for static
//! content. The shape items are visited from the last to the first. Every fill makes a style, in
//! that order. Every path goes into every style that is still open, with the transforms that
//! the style has collected from the groups in between. The transforms of the groups that
//! enclose the fill are not baked into the points: they become the transform of the style, which
//! the canvas applies with `setTransform`.

use crate::canvas::FillRule;
use crate::matrix::Matrix;
use crate::model::{Node, Style};

/// A shape item after parsing.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Group(Vec<Item>),
    Path(PathData),
    Fill(FillData),
    Transform(GroupTransform),
    /// Merge paths. The canvas renderer of lottie-web does not apply it.
    MergePaths,
}

/// One vertex with the tangents as absolute points, stored as `f32`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Vertex {
    pub vertex: [f32; 2],
    pub out_tangent: [f32; 2],
    pub in_tangent: [f32; 2],
}

#[derive(Clone, Debug)]
pub(crate) struct PathData {
    pub hidden: bool,
    pub closed: bool,
    pub vertices: Vec<Vertex>,
}

#[derive(Clone, Debug)]
pub(crate) struct FillData {
    pub hidden: bool,
    pub css: String,
    pub opacity: f64,
    pub rule: FillRule,
}

#[derive(Clone, Debug)]
pub(crate) struct GroupTransform {
    pub matrix: Matrix,
    pub opacity: f64,
}

/// A style while it is built: `stylesList` of lottie-web with the state of `searchShapes`.
struct Building {
    css: String,
    opacity: f64,
    rule: FillRule,
    pre_transform: Matrix,
    closed: bool,
    transforms: Vec<Matrix>,
    nodes: Vec<Node>,
}

struct Builder {
    styles: Vec<Building>,
}

/// The matrix of a transform sequence: the last transform in the list is applied first.
fn sequence_matrix(transforms: &[Matrix]) -> Matrix {
    let mut result = Matrix::IDENTITY;
    for matrix in transforms.iter().rev() {
        result.multiply(matrix);
    }
    result
}

/// Build the styles of a shape layer from its items.
pub(crate) fn build_styles(items: &[Item]) -> Vec<Style> {
    let mut builder = Builder { styles: Vec::new() };
    builder.search(items, 1.0, &[]);
    builder
        .styles
        .into_iter()
        .map(|style| Style {
            css: style.css,
            opacity: style.opacity,
            rule: style.rule,
            pre_transform: style.pre_transform,
            nodes: style.nodes,
        })
        .collect()
}

impl Builder {
    /// `searchShapes` together with the values `renderShape` computes on the first frame.
    ///
    /// `parent_opacity` is the opacity of the enclosing group, `owners` the transforms of the
    /// enclosing groups from the outermost.
    fn search(&mut self, items: &[Item], parent_opacity: f64, owners: &[Matrix]) {
        let mut owners = owners.to_vec();
        let mut opened: Vec<usize> = Vec::new();
        let mut context_opacity = parent_opacity;
        for item in items.iter().rev() {
            match item {
                Item::Fill(fill) => {
                    self.styles.push(Building {
                        css: fill.css.clone(),
                        opacity: fill.opacity * context_opacity,
                        rule: fill.rule,
                        pre_transform: sequence_matrix(&owners),
                        closed: fill.hidden,
                        transforms: Vec::new(),
                        nodes: Vec::new(),
                    });
                    opened.push(self.styles.len() - 1);
                }
                Item::Group(group) => self.search(group, context_opacity, &owners),
                Item::Transform(transform) => {
                    context_opacity = parent_opacity * transform.opacity;
                    owners.push(transform.matrix);
                    for style in self.styles.iter_mut().filter(|style| !style.closed) {
                        style.transforms.push(transform.matrix);
                    }
                }
                Item::Path(path) => {
                    for style in self.styles.iter_mut().filter(|style| !style.closed) {
                        if !path.hidden {
                            let matrix = sequence_matrix(&style.transforms);
                            append_nodes(&mut style.nodes, path, &matrix);
                        }
                    }
                }
                Item::MergePaths => {}
            }
        }
        for style in self.styles.iter_mut().filter(|style| !style.closed) {
            style.transforms.pop();
        }
        for index in opened {
            self.styles[index].closed = true;
        }
    }
}

/// `renderStyledShape`: the path commands of one path under one transform.
fn append_nodes(nodes: &mut Vec<Node>, path: &PathData, matrix: &Matrix) {
    let vertices = &path.vertices;
    let length = vertices.len();
    if length == 0 {
        return;
    }
    // The loop of lottie-web starts at 1 and leaves `i == length`, or 1 for a single vertex.
    let end = length.max(1);
    let first = vertices[0].vertex;
    for i in 1..length {
        if i == 1 {
            let (x, y) = matrix.apply_to_point(f64::from(first[0]), f64::from(first[1]));
            nodes.push(Node::Move(x, y));
        }
        nodes.push(Node::Curve(matrix.apply_to_triple(
            vertices[i - 1].out_tangent,
            vertices[i].in_tangent,
            vertices[i].vertex,
        )));
    }
    if length == 1 {
        let (x, y) = matrix.apply_to_point(f64::from(first[0]), f64::from(first[1]));
        nodes.push(Node::Move(x, y));
    }
    if path.closed {
        nodes.push(Node::Curve(matrix.apply_to_triple(
            vertices[end - 1].out_tangent,
            vertices[0].in_tangent,
            first,
        )));
        nodes.push(Node::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32, y: f32) -> Vertex {
        Vertex {
            vertex: [x, y],
            out_tangent: [x, y],
            in_tangent: [x, y],
        }
    }

    fn square() -> PathData {
        PathData {
            hidden: false,
            closed: true,
            vertices: vec![
                vertex(0.0, 0.0),
                vertex(10.0, 0.0),
                vertex(10.0, 10.0),
                vertex(0.0, 10.0),
            ],
        }
    }

    fn fill(opacity: f64) -> FillData {
        FillData {
            hidden: false,
            css: "rgb(1,2,3)".to_owned(),
            opacity,
            rule: FillRule::NonZero,
        }
    }

    fn translate(x: f64, y: f64) -> Matrix {
        let mut matrix = Matrix::IDENTITY;
        matrix.translate(x, y);
        matrix
    }

    #[test]
    fn a_closed_square_has_a_move_four_curves_and_a_close() {
        let items = vec![Item::Group(vec![
            Item::Path(square()),
            Item::Fill(fill(1.0)),
            Item::Transform(GroupTransform {
                matrix: Matrix::IDENTITY,
                opacity: 1.0,
            }),
        ])];
        let styles = build_styles(&items);
        assert_eq!(styles.len(), 1);
        let nodes = &styles[0].nodes;
        assert_eq!(nodes.len(), 1 + 4 + 1);
        assert_eq!(nodes[0], Node::Move(0.0, 0.0));
        assert_eq!(nodes[5], Node::Close);
    }

    #[test]
    fn a_group_transform_goes_into_the_style_and_not_into_the_points() {
        let items = vec![Item::Group(vec![
            Item::Path(square()),
            Item::Fill(fill(1.0)),
            Item::Transform(GroupTransform {
                matrix: translate(5.0, 7.0),
                opacity: 1.0,
            }),
        ])];
        let styles = build_styles(&items);
        assert_eq!(
            styles[0].pre_transform.components(),
            [1.0, 0.0, 0.0, 1.0, 5.0, 7.0]
        );
        assert_eq!(styles[0].nodes[0], Node::Move(0.0, 0.0));
    }

    #[test]
    fn a_nested_group_transform_moves_the_points_of_its_paths() {
        let inner = Item::Group(vec![
            Item::Path(square()),
            Item::Transform(GroupTransform {
                matrix: translate(3.0, 4.0),
                opacity: 1.0,
            }),
        ]);
        let items = vec![Item::Group(vec![
            inner,
            Item::Fill(fill(1.0)),
            Item::Transform(GroupTransform {
                matrix: translate(100.0, 100.0),
                opacity: 1.0,
            }),
        ])];
        let styles = build_styles(&items);
        assert_eq!(styles[0].pre_transform.components()[4], 100.0);
        assert_eq!(styles[0].nodes[0], Node::Move(3.0, 4.0));
    }

    #[test]
    fn styles_come_in_reverse_source_order_and_paths_reach_every_open_style() {
        let first = Item::Group(vec![
            Item::Path(square()),
            Item::Fill(fill(1.0)),
            Item::Transform(GroupTransform {
                matrix: Matrix::IDENTITY,
                opacity: 1.0,
            }),
        ]);
        let mut second_fill = fill(0.5);
        second_fill.css = "rgb(9,9,9)".to_owned();
        let second = Item::Group(vec![
            Item::Path(square()),
            Item::Fill(second_fill),
            Item::Transform(GroupTransform {
                matrix: Matrix::IDENTITY,
                opacity: 1.0,
            }),
        ]);
        let styles = build_styles(&[first, second]);
        assert_eq!(styles.len(), 2);
        assert_eq!(styles[0].css, "rgb(9,9,9)");
        assert_eq!(styles[1].css, "rgb(1,2,3)");
        // Each group closes its styles at its end, so a path stays in its own group.
        assert_eq!(styles[0].nodes.len(), 6);
        assert_eq!(styles[1].nodes.len(), 6);
    }

    #[test]
    fn opacity_multiplies_down_the_groups() {
        let inner = Item::Group(vec![
            Item::Path(square()),
            Item::Fill(fill(0.5)),
            Item::Transform(GroupTransform {
                matrix: Matrix::IDENTITY,
                opacity: 0.5,
            }),
        ]);
        let items = vec![Item::Group(vec![
            inner,
            Item::Transform(GroupTransform {
                matrix: Matrix::IDENTITY,
                opacity: 0.5,
            }),
        ])];
        let styles = build_styles(&items);
        assert_eq!(styles[0].opacity, 0.5 * (0.5 * 0.5));
    }

    #[test]
    fn a_hidden_path_leaves_the_style_empty_and_a_hidden_fill_gets_no_paths() {
        let mut hidden_path = square();
        hidden_path.hidden = true;
        let mut hidden_fill = fill(1.0);
        hidden_fill.hidden = true;
        let items = vec![
            Item::Group(vec![
                Item::Path(hidden_path),
                Item::Fill(fill(1.0)),
                Item::Transform(GroupTransform {
                    matrix: Matrix::IDENTITY,
                    opacity: 1.0,
                }),
            ]),
            Item::Group(vec![
                Item::Path(square()),
                Item::Fill(hidden_fill),
                Item::Transform(GroupTransform {
                    matrix: Matrix::IDENTITY,
                    opacity: 1.0,
                }),
            ]),
        ];
        let styles = build_styles(&items);
        assert_eq!(styles.len(), 2);
        assert!(styles[0].nodes.is_empty());
        assert!(styles[1].nodes.is_empty());
    }

    #[test]
    fn a_single_vertex_makes_a_move_and_a_closing_curve() {
        let path = PathData {
            hidden: false,
            closed: true,
            vertices: vec![vertex(2.0, 3.0)],
        };
        let mut nodes = Vec::new();
        append_nodes(&mut nodes, &path, &Matrix::IDENTITY);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0], Node::Move(2.0, 3.0));
        assert_eq!(nodes[2], Node::Close);
    }

    #[test]
    fn an_open_path_has_no_closing_curve() {
        let mut path = square();
        path.closed = false;
        let mut nodes = Vec::new();
        append_nodes(&mut nodes, &path, &Matrix::IDENTITY);
        assert_eq!(nodes.len(), 1 + 3);
    }
}
