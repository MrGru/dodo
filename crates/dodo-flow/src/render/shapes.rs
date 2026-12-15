//! [`Outline`] — the four canvas shapes as flattenable geometry, and the rule
//! for when a shape should not be a path at all.
//!
//! # Which shapes are paths, and which are quads
//!
//! Phase 0 measured a rectangle three ways and the answer was not close:
//! 20,000 quads hold 60 fps where 20,000 filled rectangular paths drop to 30,
//! and a quad carries corner radii, a border width and a border colour for
//! free. So an **axis-aligned rectangle or rounded rectangle is a quad**, and
//! [`prefers_quad`] is the single place that decides it. Ellipses and diamonds
//! have no quad form and are paths.
//!
//! That leaves an obvious question: why does this module build rectangle and
//! rounded-rectangle outlines at all, if they are painted as quads? Because
//! "axis-aligned" is a condition, not a property of the kind — a rotated
//! rectangle, a dashed border, a sketch-rendered body (§13) and a shape used as
//! a clip all need the real outline, and every one of those arrives in a later
//! phase. [`prefers_quad`] is the routing decision; the outlines are the
//! fallback it routes away from.
//!
//! # Why an ellipse is not two arcs
//!
//! Phase 0 measured an ellipse built from two `PathBuilder::arc_to` calls at
//! **337 vertices** — as expensive as a full-window Bézier, and about fourteen
//! times a diamond. [`ellipse`] uses the standard four-cubic construction with
//! the circular magic constant instead, which lyon flattens against the
//! *tolerance* rather than against whatever step `arc_to` picked. The shape is
//! within a quarter of a pixel of a true ellipse at any size a canvas shows and
//! it costs what the tolerance says it costs, which is the property the budget
//! needs.
//!
//! # One silhouette, and this is not where it lives
//!
//! The five closed shapes here are **not built in this file**. Each one walks a
//! [`Perimeter`] — the same unit-square boundary a
//! connector endpoint binds to — and turns it into drawing commands. That is
//! the whole reason `geometry::perimeter` exists: an arrow that stops beside an
//! ellipse instead of on it is what two silhouettes look like from the outside,
//! and the only durable fix is for there to be one.
//!
//! `the_painters_outline_is_the_binding_silhouette` in the tests below is the
//! assertion, and it is stated on the *points*, not on the source.
//!
//! # Screen space, not world space
//!
//! Outlines are built in **pane-relative screen pixels**, already transformed
//! by the viewport. Tessellating in screen space is what makes the flattening
//! tolerance mean what it says — pixels of deviation on the display — and it is
//! why [`crate::models::RenderQuality`] is expressed in pixels.
//!
//! **This file names no UI framework.**

use crate::{
    geometry::{Perimeter, PerimeterShape, Rect, Vec2},
    models::{RenderQuality, ShapeKind},
    render::plan::PathPaint,
    runtime::NodeShape,
};

/// One step of an outline. Deliberately smaller than SVG's vocabulary — every
/// shape the canvas draws reduces to lines and cubics, and quadratics and arcs
/// would be two more cases in the flattening estimate for no new shapes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SubpathCommand {
    MoveTo(Vec2),
    LineTo(Vec2),
    /// A cubic Bézier from the current point, with two control points.
    CubicTo {
        c1: Vec2,
        c2: Vec2,
        to: Vec2,
    },
    Close,
}

/// A shape's boundary, in pane-relative screen pixels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    commands: Vec<SubpathCommand>,
}

impl Outline {
    pub fn new() -> Outline {
        Outline::default()
    }

    pub fn with_capacity(commands: usize) -> Outline {
        Outline {
            commands: Vec::with_capacity(commands),
        }
    }

    pub fn commands(&self) -> &[SubpathCommand] {
        &self.commands
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn move_to(&mut self, to: Vec2) -> &mut Outline {
        self.commands.push(SubpathCommand::MoveTo(to));
        self
    }

    pub fn line_to(&mut self, to: Vec2) -> &mut Outline {
        self.commands.push(SubpathCommand::LineTo(to));
        self
    }

    pub fn cubic_to(&mut self, c1: Vec2, c2: Vec2, to: Vec2) -> &mut Outline {
        self.commands.push(SubpathCommand::CubicTo { c1, c2, to });
        self
    }

    pub fn close(&mut self) -> &mut Outline {
        self.commands.push(SubpathCommand::Close);
        self
    }

    /// Rotates every point in this outline about `centre`.
    pub fn rotated_about(mut self, centre: Vec2, angle: f32) -> Outline {
        if angle == 0.0 {
            return self;
        }
        for command in &mut self.commands {
            *command = match *command {
                SubpathCommand::MoveTo(point) => {
                    SubpathCommand::MoveTo(point.rotated_about(centre, angle))
                }
                SubpathCommand::LineTo(point) => {
                    SubpathCommand::LineTo(point.rotated_about(centre, angle))
                }
                SubpathCommand::CubicTo { c1, c2, to } => SubpathCommand::CubicTo {
                    c1: c1.rotated_about(centre, angle),
                    c2: c2.rotated_about(centre, angle),
                    to: to.rotated_about(centre, angle),
                },
                SubpathCommand::Close => SubpathCommand::Close,
            };
        }
        self
    }

    /// The outline's bounding box, control points included.
    ///
    /// A cubic never leaves its control hull, so this is a true bound rather
    /// than a tight one — which is what a cull test wants, since a false
    /// "visible" costs one wasted path and a false "hidden" is a missing shape.
    pub fn bounds(&self) -> Option<Rect> {
        let mut points = Vec::with_capacity(self.commands.len() * 3);
        for command in &self.commands {
            match *command {
                SubpathCommand::MoveTo(p) | SubpathCommand::LineTo(p) => points.push(p),
                SubpathCommand::CubicTo { c1, c2, to } => {
                    points.push(c1);
                    points.push(c2);
                    points.push(to);
                }
                SubpathCommand::Close => {}
            }
        }
        Rect::of_points(points)
    }

    /// How many points this outline flattens to at `tolerance`.
    ///
    /// Lines contribute their endpoint; a cubic contributes the segments lyon
    /// will split it into. The cubic term is the approximation — see
    /// [`cubic_segments`].
    pub fn flattened_points(&self, tolerance: f32) -> u32 {
        let tolerance = tolerance.max(RenderQuality::MIN_TOLERANCE);
        let mut current = Vec2::ZERO;
        let mut points = 0u32;

        for command in &self.commands {
            match *command {
                SubpathCommand::MoveTo(p) => {
                    points += 1;
                    current = p;
                }
                SubpathCommand::LineTo(p) => {
                    points += 1;
                    current = p;
                }
                SubpathCommand::CubicTo { c1, c2, to } => {
                    points += cubic_segments(current, c1, c2, to, tolerance);
                    current = to;
                }
                SubpathCommand::Close => {}
            }
        }

        points
    }

    /// **The pre-paint upload estimate the budget is spent against**, in the
    /// 104-byte units [`crate::budgets`] counts.
    ///
    /// GPUI 0.3 does not tessellate. Per path it uploads one paint record, the
    /// tiles its curves were binned into, and each tile's list of the curves
    /// crossing it — `render::painter::upload_units` counts exactly that after
    /// the fact. The model has a term for each:
    ///
    /// - [`PATH_BASE_UNITS`] for the paint record and the handful of tiles even
    ///   a compact shape is binned into;
    /// - one unit per flattened point, standing in for the curves: GPUI turns a
    ///   cubic into a few quadratics, never more than the line segments the
    ///   same cubic flattens to at the canvas's tolerances;
    /// - one unit per [`DEVICE_PIXELS_PER_UNIT`] of length at
    ///   [`MAX_SCALE_FACTOR`], because a curve is listed again in every tile it
    ///   crosses and a long diagonal edge crosses many.
    ///
    /// A stroke is outlined on both sides, so it is charged twice the fill. A
    /// dashed stroke is one subpath per dash, each with its own caps, so it is
    /// charged per dash — the dash count dominates, and the solid estimate is
    /// the floor for a pattern so coarse the whole path is one dash.
    ///
    /// The flattened-point term keeps the tolerance ladder meaningful to the
    /// planner — a looser rung still estimates less — even though GPUI itself
    /// no longer takes a tolerance. `render::painter`'s tests check the bound
    /// against GPUI's measured upload of every shape here, at 1× and 2×.
    pub fn estimated_vertices(&self, paint: PathPaint, quality: RenderQuality) -> u32 {
        let points = self.flattened_points(quality.flattening_tolerance);
        if points < 2 {
            return 0;
        }

        let device_length = self.approximate_length() * MAX_SCALE_FACTOR;
        let fill = PATH_BASE_UNITS
            .saturating_add(points)
            .saturating_add((device_length / DEVICE_PIXELS_PER_UNIT).ceil() as u32);

        match paint {
            PathPaint::Fill(_) => fill,
            PathPaint::Stroke { .. } => fill.saturating_mul(2),
            PathPaint::DashedStroke { dash, .. } => {
                let dashes = (self.approximate_length() / dash.period())
                    .ceil()
                    .clamp(1.0, MAX_DASHES as f32) as u32;
                dashes
                    .saturating_mul(UNITS_PER_DASH)
                    .max(fill.saturating_mul(2))
            }
        }
    }

    /// A conservative estimate of the outline's length, for the dash count.
    ///
    /// Cubics contribute their **control polygon**, which never underestimates
    /// the arc length — the right direction to be wrong in, because this feeds
    /// the ceiling that keeps the window from going black.
    pub fn approximate_length(&self) -> f32 {
        let mut current = Vec2::ZERO;
        let mut start = Vec2::ZERO;
        let mut length = 0.0;

        for command in &self.commands {
            match *command {
                SubpathCommand::MoveTo(p) => {
                    current = p;
                    start = p;
                }
                SubpathCommand::LineTo(p) => {
                    length += (p - current).length();
                    current = p;
                }
                SubpathCommand::CubicTo { c1, c2, to } => {
                    length += (c1 - current).length() + (c2 - c1).length() + (to - c2).length();
                    current = to;
                }
                SubpathCommand::Close => {
                    length += (start - current).length();
                    current = start;
                }
            }
        }

        length
    }
}

/// The paint record and the few tiles any path is binned into, in budget
/// units. GPUI's measured minimum on the shapes this module draws is 11 — a
/// filled rectangle of any size, whose edge tiles merge — and the model's other
/// two terms cover the rest of that floor.
pub const PATH_BASE_UNITS: u32 = 8;

/// The device-pixel length one budget unit of tile listings stands for. A
/// straight edge measured at about 0.016 units per device pixel (a 1,860 px
/// diagonal line, stroked, uploads 58 units at 2×); one unit per 40 pixels of
/// the *whole* outline's length is at least that on every shape measured.
pub const DEVICE_PIXELS_PER_UNIT: f32 = 40.0;

/// The display scale the estimate assumes. The planner works in logical
/// pixels and is not told the window's scale, so it prices the Retina case;
/// binning happens in device pixels, where the same outline costs more.
pub const MAX_SCALE_FACTOR: f32 = 2.0;

/// What one dash uploads, in budget units. Measured at 1.8–3.5 per dash across
/// the shapes here, dash-count dominated; six leaves room for the short paths
/// whose caps are a larger share.
pub const UNITS_PER_DASH: u32 = 6;

/// The most dashes one path's estimate may charge for.
///
/// The same kind of guard as [`MAX_CUBIC_SEGMENTS`]: a hairline dash pattern on
/// a path spanning a zoomed-in canvas would otherwise let one edge's estimate
/// run away with the whole frame budget. Any real pattern at any real length is
/// far below it.
pub const MAX_DASHES: u32 = 4_096;

/// The cubic step count, **owned by [`crate::geometry::curve`]** since Phase 4
/// and re-exported here because this module's estimator is one of its two
/// callers. The other is the selection narrow phase, which flattens a route in
/// world space; one formula, so the estimate and the geometry cannot disagree.
pub use crate::geometry::curve::{MAX_CUBIC_SEGMENTS, cubic_segments};

/// **The routing decision: is this shape cheaper as a quad than as a path?**
///
/// The one place that answers it, so a new call site cannot quietly decide a
/// rectangle is a path. `rotation` is in radians and is what disqualifies an
/// otherwise-quad shape — GPUI's quad is axis-aligned and there is no rotated
/// form of it.
pub fn prefers_quad(kind: ShapeKind, rotation: f32) -> bool {
    if rotation.abs() > 1e-4 {
        return false;
    }

    matches!(kind, ShapeKind::Rectangle | ShapeKind::RoundedRectangle)
}

/// **The same routing decision for the runtime's one-byte projection**
/// ([`NodeShape`]), which is what the paint loop actually reads.
///
/// A graph node's body is a rounded rectangle, so it is a quad too — and that
/// matters more than the drawn shapes do, because a graph of 100,000 nodes is
/// 100,000 of these and Phase 0 measured quads at twice the throughput.
pub fn node_prefers_quad(shape: NodeShape, rotation: f32) -> bool {
    rotation.abs() <= 1e-4
        && matches!(
            shape,
            NodeShape::Rectangle | NodeShape::RoundedRectangle | NodeShape::GraphNode
        )
}

/// The outline for a runtime node shape, or `None` for one whose painter is a
/// later phase's.
///
/// `None` rather than a rectangle: a kind that silently paints as something
/// else is a missing feature that looks implemented, which is the same
/// judgement [`NodeShape::of`] makes.
pub fn outline_for_node(shape: NodeShape, rect: Rect, corner_radius: f32) -> Option<Outline> {
    Some(match shape {
        // **Through [`NodeShape::perimeter`], not through a second `match`.**
        // A graph node's fallback radius is decided there, so the body painted
        // here and the silhouette an arrow binds to are the same curve.
        NodeShape::Rectangle
        | NodeShape::RoundedRectangle
        | NodeShape::GraphNode
        | NodeShape::Ellipse
        | NodeShape::Diamond
        | NodeShape::Triangle => outline_of(shape.perimeter(corner_radius), rect),
        NodeShape::Line => line(rect),
        NodeShape::Arrow => arrow(rect),
        // **A text element has no outline** — not an empty one and not its
        // rectangle. Its rectangle is where the glyphs are laid out, and
        // painting it would put a box around every piece of standalone text.
        // `None` for the same reason `Other` answers `None`: the caller has to
        // notice, and the caller is the one arm in `plan_nodes` that skips a
        // body entirely.
        // **An image has no outline either**, for a stronger version of the
        // same reason: its rectangle is filled by the picture, so a fill under
        // it would never be seen and a border drawn *by this path* would be
        // painted before the image rather than around it. What an image's
        // frame gets is `render::scene`'s own arm. See
        // [`NodeShape::Image`](crate::runtime::NodeShape::Image).
        NodeShape::Text | NodeShape::Image | NodeShape::Other => return None,
    })
}

/// **Whether a shape's outline is open** — a stroke with no interior.
///
/// Three separate decisions in the paint loop read this, and each of them is
/// wrong by default for an open shape:
///
/// - **The fill pass is skipped.** Filling a line tessellates a zero-area
///   region: no pixels, and the vertices are charged against the frame budget
///   anyway.
/// - **The stroke is not optional.** Every other body still reads as itself
///   when its border is dropped by §15's simplification; a line drops to
///   nothing at all, so it is always stroked and at a hairline minimum.
/// - **It is never degraded to its bounding quad.** A diagonal painted as the
///   solid box it spans is not a simplified line, it is a different shape —
///   and a large one, since the box is exactly the part of the canvas the line
///   is *not* covering.
pub fn is_open(shape: NodeShape) -> bool {
    matches!(shape, NodeShape::Line | NodeShape::Arrow)
}

/// **A free line (§7), as the diagonal of its bounding box**, from the
/// top-left corner to the bottom-right.
///
/// The *fallback* for a linear node with no
/// [`Connector`](crate::models::Connector) — a document written before ordered
/// endpoints existed and not yet migrated, or a linear kind that has no
/// straight segment. A connector answers through
/// [`outline_for_connector`] instead, which is what makes an arrow dragged
/// leftwards actually point left; the box's diagonal loses that fact by
/// construction, which is why it is no longer the authority.
pub fn line(rect: Rect) -> Outline {
    let rect = rect.normalized();
    line_between(rect.min(), rect.max())
}

/// A straight line from the true ordered `start` to `end`.
pub fn line_between(start: Vec2, end: Vec2) -> Outline {
    let mut outline = Outline::with_capacity(2);
    outline.move_to(start).line_to(end);
    outline
}

/// The fraction of a linear element's own length its head occupies.
///
/// A proportion rather than a constant because this outline is built in screen
/// pixels and the arrow has to read as an arrow at every zoom — a fixed 8 px
/// head is a blob on a short arrow and invisible on a long one. The bound below
/// stops a very long arrow growing a head the size of the diagram.
const ARROW_HEAD_FRACTION: f32 = 0.18;

/// The most screen pixels an arrow head may be.
const MAX_ARROW_HEAD: f32 = 24.0;

/// Half the angle between an arrow head's two barbs, in radians (≈ 26°).
const ARROW_HEAD_HALF_ANGLE: f32 = 0.45;

/// **A free arrow (§7)**: [`line`] with two barbs at the far end.
///
/// One open outline rather than a line plus a polygon, so an arrow is one path
/// and one geometry-cache entry instead of two. The barbs are part of the
/// stroke, which is also why the head follows the stroke width for free.
pub fn arrow(rect: Rect) -> Outline {
    let rect = rect.normalized();
    arrow_between(rect.min(), rect.max())
}

/// A straight arrow whose head is always at the true ordered `end`.
pub fn arrow_between(start: Vec2, tip: Vec2) -> Outline {
    let along = tip - start;
    let length = along.length();

    let mut outline = Outline::with_capacity(5);
    outline.move_to(start).line_to(tip);

    if length <= f32::EPSILON {
        return outline;
    }

    let head = (length * ARROW_HEAD_FRACTION).min(MAX_ARROW_HEAD);
    let direction = along * (1.0 / length);
    let (sin, cos) = ARROW_HEAD_HALF_ANGLE.sin_cos();

    // The two barbs are the reversed direction rotated by ±the half angle. Both
    // start at the tip, so the head is drawn as a `V` that the stroke joins to
    // the shaft rather than as a separate closed polygon.
    for sign in [1.0f32, -1.0] {
        let barb = Vec2::new(
            -direction.x * cos - sign * -direction.y * sin,
            -direction.y * cos + sign * -direction.x * sin,
        );
        outline.move_to(tip).line_to(tip + barb * head);
    }

    outline
}

/// The ordered outline for a straight connector body.
pub fn outline_for_connector(shape: NodeShape, start: Vec2, end: Vec2) -> Option<Outline> {
    match shape {
        NodeShape::Line => Some(line_between(start, end)),
        NodeShape::Arrow => Some(arrow_between(start, end)),
        _ => None,
    }
}

/// **A [`Perimeter`] as drawing commands**, scaled out of the unit square into
/// `rect`.
///
/// The one conversion between the two vocabularies, and it runs in the only
/// direction that makes sense: a perimeter is a list of independent pieces that
/// can be measured and projected onto, an outline is a pen with a current point
/// and a `Close`.
///
/// The last segment is dropped when it is the straight run back to the start,
/// because `Close` already draws it — which is what makes a rectangle four
/// commands rather than five, and keeps every vertex estimate in the crate
/// stated against the same shapes it was calibrated on.
fn outline_of(shape: PerimeterShape, rect: Rect) -> Outline {
    let rect = rect.normalized();
    let perimeter = Perimeter::of(shape, rect.size);
    let segments = perimeter.segments();
    let world = |unit: Vec2| rect.origin + unit.scale(rect.size);

    let mut outline = Outline::with_capacity(segments.len() + 2);
    let Some(first) = segments.first() else {
        return outline;
    };
    outline.move_to(world(first.from));

    for (index, segment) in segments.iter().enumerate() {
        let last = index + 1 == segments.len();
        match segment.controls {
            Some([c1, c2]) => {
                outline.cubic_to(world(c1), world(c2), world(segment.to));
            }
            None if last && segment.to == first.from => {}
            None => {
                outline.line_to(world(segment.to));
            }
        }
    }
    outline.close();
    outline
}

/// An axis-aligned rectangle, clockwise from the top-left.
pub fn rectangle(rect: Rect) -> Outline {
    outline_of(PerimeterShape::Rectangle, rect)
}

/// A rectangle with uniform rounded corners.
///
/// The radius is clamped to half the shorter side, so a radius larger than the
/// rectangle produces a stadium rather than an inverted corner — the same rule
/// CSS and GPUI's own quad use, and the reason the shape stays valid when a
/// user drags a node smaller than its own corner radius. The clamp lives in
/// [`Perimeter::of`], because the binding has to make exactly the same call.
pub fn rounded_rectangle(rect: Rect, radius: f32) -> Outline {
    outline_of(PerimeterShape::RoundedRectangle { radius }, rect)
}

/// An ellipse inscribed in `rect`, as four cubics. See the module doc for why
/// this is not two `arc_to` calls.
pub fn ellipse(rect: Rect) -> Outline {
    outline_of(PerimeterShape::Ellipse, rect)
}

/// A diamond inscribed in `rect`: the flowchart decision shape (§6).
pub fn diamond(rect: Rect) -> Outline {
    outline_of(PerimeterShape::Diamond, rect)
}

/// A triangle inscribed in `rect`, apex up.
///
/// Present because [`ShapeKind`] has the variant and a `match` that silently
/// fell through to a rectangle would be a wrong drawing rather than a missing
/// one.
pub fn triangle(rect: Rect) -> Outline {
    outline_of(PerimeterShape::Triangle, rect)
}

/// The outline for a shape kind. `corner_radius` is used only by
/// [`ShapeKind::RoundedRectangle`].
///
/// A custom kind falls back to a rectangle: the registry that knows how to draw
/// it is Phase 5's, and until then a visible box is a better answer than an
/// invisible element the user cannot find or delete.
pub fn outline_for(kind: &ShapeKind, rect: Rect, corner_radius: f32) -> Outline {
    outline_of(kind.perimeter(corner_radius), rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geometry::Perimeter,
        models::{Color, CustomKind},
    };

    const EPSILON: f32 = 1e-3;

    fn rect() -> Rect {
        Rect::new(Vec2::new(10.0, 20.0), Vec2::new(100.0, 60.0))
    }

    fn fill() -> PathPaint {
        PathPaint::Fill(Color::WHITE)
    }

    fn stroke() -> PathPaint {
        PathPaint::Stroke {
            color: Color::WHITE,
            width: 2.0,
        }
    }

    fn assert_near(a: Vec2, b: Vec2) {
        assert!((a - b).length() < EPSILON, "expected {b:?}, got {a:?}");
    }

    #[test]
    fn every_shape_stays_inside_its_rectangle() {
        for kind in [
            ShapeKind::Rectangle,
            ShapeKind::RoundedRectangle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
            ShapeKind::Triangle,
        ] {
            let bounds = outline_for(&kind, rect(), 12.0)
                .bounds()
                .expect("a shape has bounds");

            assert!(
                rect().inflate(EPSILON).contains_rect(bounds),
                "{kind:?} escaped its rectangle: {bounds:?}"
            );
        }
    }

    /// Control points included: an ellipse's cubic hull must not bulge out of
    /// the rectangle, or a cull test built on [`Outline::bounds`] would clip a
    /// visible shape.
    #[test]
    fn the_ellipse_touches_all_four_edges_and_leaves_none() {
        let bounds = ellipse(rect()).bounds().expect("an ellipse has bounds");

        assert!((bounds.min().x - rect().min().x).abs() < EPSILON);
        assert!((bounds.min().y - rect().min().y).abs() < EPSILON);
        assert!((bounds.max().x - rect().max().x).abs() < EPSILON);
        assert!((bounds.max().y - rect().max().y).abs() < EPSILON);
    }

    #[test]
    fn a_diamond_is_its_rectangles_four_edge_midpoints() {
        let outline = diamond(rect());
        let center = rect().center();

        assert_eq!(outline.commands().len(), 5);
        match outline.commands()[0] {
            SubpathCommand::MoveTo(p) => assert_near(p, Vec2::new(center.x, rect().min().y)),
            other => panic!("expected a move, got {other:?}"),
        }
        assert_eq!(outline.commands()[4], SubpathCommand::Close);
    }

    #[test]
    fn a_zero_radius_rounded_rectangle_is_a_rectangle() {
        assert_eq!(rounded_rectangle(rect(), 0.0), rectangle(rect()));
    }

    /// A node dragged smaller than its own corner radius must not invert its
    /// corners — the radius clamps to a stadium instead.
    #[test]
    fn an_over_large_radius_clamps_to_half_the_shorter_side() {
        let huge = rounded_rectangle(rect(), 1_000.0);
        let stadium = rounded_rectangle(rect(), rect().height() * 0.5);

        assert_eq!(huge, stadium);
        assert!(
            rect()
                .inflate(EPSILON)
                .contains_rect(huge.bounds().unwrap()),
            "a clamped radius still stays inside the rectangle"
        );
    }

    #[test]
    fn a_degenerate_rectangle_produces_an_outline_rather_than_a_panic() {
        let flat = Rect::new(Vec2::new(5.0, 5.0), Vec2::ZERO);
        for kind in [
            ShapeKind::Rectangle,
            ShapeKind::RoundedRectangle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
            ShapeKind::Triangle,
        ] {
            let outline = outline_for(&kind, flat, 4.0);
            assert!(!outline.is_empty());
            assert!(outline.flattened_points(0.25) > 0);
        }
    }

    /// The whole point of §33's routing rule, pinned: a plain rectangle is
    /// never a path, and a curve never becomes a quad.
    #[test]
    fn only_axis_aligned_rectangles_prefer_a_quad() {
        assert!(prefers_quad(ShapeKind::Rectangle, 0.0));
        assert!(prefers_quad(ShapeKind::RoundedRectangle, 0.0));
        assert!(!prefers_quad(ShapeKind::Ellipse, 0.0));
        assert!(!prefers_quad(ShapeKind::Diamond, 0.0));
        assert!(!prefers_quad(ShapeKind::Triangle, 0.0));
        assert!(!prefers_quad(
            ShapeKind::Custom(CustomKind::new("thing")),
            0.0
        ));
    }

    #[test]
    fn a_rotated_rectangle_needs_a_path_because_a_quad_cannot_rotate() {
        assert!(!prefers_quad(ShapeKind::Rectangle, 0.4));
        assert!(!prefers_quad(ShapeKind::RoundedRectangle, -0.4));
        assert!(
            prefers_quad(ShapeKind::Rectangle, 1e-6),
            "floating-point noise is not a rotation"
        );
    }

    /// The measured relationship the LOD ladder depends on: a shape made of
    /// lines costs the same at any tolerance, a shape made of curves does not.
    #[test]
    fn tolerance_moves_the_curve_shapes_and_leaves_the_polygons_alone() {
        let precise = RenderQuality::PRECISE.flattening_tolerance;
        let draft = RenderQuality::DRAFT.flattening_tolerance;

        assert_eq!(
            diamond(rect()).flattened_points(precise),
            diamond(rect()).flattened_points(draft),
        );
        assert!(
            ellipse(rect()).flattened_points(precise) > ellipse(rect()).flattened_points(draft),
            "a looser tolerance has to buy fewer vertices, or the knob is a lie"
        );
    }

    #[test]
    fn a_stroke_costs_more_than_a_fill_of_the_same_outline() {
        let outline = ellipse(rect());
        let quality = RenderQuality::BALANCED;

        assert!(
            outline.estimated_vertices(stroke(), quality)
                > outline.estimated_vertices(fill(), quality)
        );
    }

    /// Phase 0's ordering, still kept by the estimator: a polygon is cheap and
    /// an ellipse is not, which is what makes LOD degrade ellipses before
    /// rectangles. Under GPUI 0.3 the ratio is the estimator's conservatism
    /// more than the renderer's cost — the flattened points stand in for
    /// curves, and GPUI measures a 160×90 ellipse and diamond much closer
    /// together (23 and 20 units at 2×) than tessellation did.
    #[test]
    fn an_ellipse_costs_several_times_a_diamond() {
        let quality = RenderQuality::BALANCED;
        let diamond = diamond(rect()).estimated_vertices(fill(), quality);
        let ellipse = ellipse(rect()).estimated_vertices(fill(), quality);

        assert!(
            ellipse > diamond * 2,
            "ellipse {ellipse} vs diamond {diamond}"
        );
    }

    /// The runaway guard. Without it a shape at extreme zoom lets one curve's
    /// estimate dominate the frame's whole ceiling.
    #[test]
    fn one_cubic_can_never_estimate_past_the_clamp() {
        let vast = Rect::new(Vec2::ZERO, Vec2::splat(1.0e7));
        let segments = cubic_segments(
            Vec2::ZERO,
            Vec2::new(vast.width(), 0.0),
            Vec2::new(vast.width(), vast.height()),
            Vec2::new(0.0, vast.height()),
            RenderQuality::MIN_TOLERANCE,
        );

        assert_eq!(segments, MAX_CUBIC_SEGMENTS);
    }

    #[test]
    fn a_degenerate_cubic_still_costs_one_segment() {
        assert_eq!(
            cubic_segments(Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, 0.25),
            1
        );
    }

    #[test]
    fn an_empty_outline_estimates_nothing() {
        assert_eq!(
            Outline::new().estimated_vertices(fill(), RenderQuality::BALANCED),
            0
        );
        assert_eq!(Outline::new().bounds(), None);
    }

    #[test]
    fn a_custom_kind_falls_back_to_something_visible() {
        let outline = outline_for(&ShapeKind::Custom(CustomKind::new("mystery")), rect(), 0.0);
        assert_eq!(outline, rectangle(rect()));
    }

    // ---- §7's free linear elements --------------------------------------

    /// A line spans its box corner to corner, and it is **open** — no `Close`,
    /// because a closed line is a degenerate loop lyon would cap twice.
    #[test]
    fn an_arrowhead_is_built_at_the_true_ordered_end() {
        let start = Vec2::new(80.0, 60.0);
        let end = Vec2::new(10.0, 20.0);
        let outline = arrow_between(start, end);

        assert_eq!(outline.commands()[0], SubpathCommand::MoveTo(start));
        assert_eq!(outline.commands()[1], SubpathCommand::LineTo(end));
        assert_eq!(outline.commands()[2], SubpathCommand::MoveTo(end));
        assert_eq!(outline.commands()[4], SubpathCommand::MoveTo(end));
    }

    #[test]
    fn a_line_is_the_open_diagonal_of_its_box() {
        let rect = Rect::new(Vec2::new(10.0, 20.0), Vec2::new(100.0, 50.0));
        let outline = line(rect);

        assert_eq!(
            outline.commands(),
            &[
                SubpathCommand::MoveTo(Vec2::new(10.0, 20.0)),
                SubpathCommand::LineTo(Vec2::new(110.0, 70.0)),
            ]
        );
        assert!(is_open(NodeShape::Line));
    }

    /// The head sits at the far end and points along the shaft. A head at the
    /// wrong end is the classic silent geometry bug — it looks like an arrow.
    #[test]
    fn an_arrow_s_barbs_meet_at_its_far_corner_and_point_backwards() {
        let rect = Rect::new(Vec2::ZERO, Vec2::new(100.0, 0.0));
        let outline = arrow(rect);
        let tip = Vec2::new(100.0, 0.0);

        let barbs: Vec<Vec2> = outline
            .commands()
            .iter()
            .skip(2)
            .filter_map(|command| match *command {
                SubpathCommand::LineTo(p) => Some(p),
                _ => None,
            })
            .collect();

        assert_eq!(barbs.len(), 2, "an arrow head has two barbs");
        for barb in barbs {
            assert!(barb.x < tip.x, "a barb must trail the tip, not lead it");
            assert!((barb - tip).length() > 1.0);
        }
        // Symmetric about the shaft.
        assert!((outline.bounds().unwrap().center().y).abs() < 1e-4);
    }

    /// The head is a fraction of the arrow's own length, so it reads at any
    /// zoom — and it is bounded, so a very long arrow does not grow a head the
    /// size of the diagram.
    #[test]
    fn the_arrow_head_scales_with_the_arrow_and_stops_growing() {
        let head_of = |length: f32| {
            let outline = arrow(Rect::new(Vec2::ZERO, Vec2::new(length, 0.0)));
            let tip = Vec2::new(length, 0.0);
            match outline.commands()[3] {
                SubpathCommand::LineTo(p) => (p - tip).length(),
                other => panic!("unexpected command {other:?}"),
            }
        };

        assert!(
            head_of(200.0) > head_of(40.0),
            "the head follows the length"
        );
        assert!(head_of(10_000.0) <= MAX_ARROW_HEAD + 1e-3);
    }

    /// A zero-length arrow is an ordinary state — it is what a click produces
    /// before the pointer moves — and it must not divide by zero or emit a NaN.
    #[test]
    fn a_degenerate_arrow_is_a_point_rather_than_a_nan() {
        let outline = arrow(Rect::new(Vec2::new(5.0, 5.0), Vec2::ZERO));
        for command in outline.commands() {
            if let SubpathCommand::MoveTo(p) | SubpathCommand::LineTo(p) = *command {
                assert!(p.x.is_finite() && p.y.is_finite(), "{p:?}");
            }
        }
    }

    /// **The three decisions [`is_open`] guards**, stated together: an open
    /// shape is never a quad, and every closed one still is what it was.
    #[test]
    fn an_open_shape_is_never_routed_to_a_quad() {
        for shape in [NodeShape::Line, NodeShape::Arrow] {
            assert!(is_open(shape));
            assert!(!node_prefers_quad(shape, 0.0));
            assert!(
                outline_for_node(shape, Rect::new(Vec2::ZERO, Vec2::splat(50.0)), 0.0).is_some()
            );
        }
        for shape in [
            NodeShape::Rectangle,
            NodeShape::RoundedRectangle,
            NodeShape::GraphNode,
            NodeShape::Ellipse,
            NodeShape::Diamond,
            NodeShape::Triangle,
            NodeShape::Other,
        ] {
            assert!(!is_open(shape), "{shape:?}");
        }
    }

    /// **The painter's outline and the binding's silhouette are one curve.**
    ///
    /// Stated on the points rather than on the source: every command this
    /// module emits for a closed shape has to be a point of the same
    /// [`Perimeter`] a connector endpoint resolves against, in the same order.
    /// An arrow that stops beside an ellipse instead of on it is what two
    /// silhouettes look like from the outside, and this is the assertion that
    /// stops one being added back.
    #[test]
    fn the_painters_outline_is_the_binding_silhouette() {
        let rect = rect();
        for kind in [
            ShapeKind::Rectangle,
            ShapeKind::RoundedRectangle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
            ShapeKind::Triangle,
            ShapeKind::Custom(CustomKind::new("dodo.unknown")),
        ] {
            let radius = 12.0;
            let outline = outline_for(&kind, rect, radius);
            let perimeter = Perimeter::of(kind.perimeter(radius), rect.size);
            let world = |unit: Vec2| rect.origin + unit.scale(rect.size);

            let mut drawn = Vec::new();
            for command in outline.commands() {
                match *command {
                    SubpathCommand::MoveTo(p) | SubpathCommand::LineTo(p) => drawn.push(p),
                    SubpathCommand::CubicTo { c1, c2, to } => {
                        drawn.extend([c1, c2, to]);
                    }
                    SubpathCommand::Close => {}
                }
            }

            let mut expected = vec![world(perimeter.segments()[0].from)];
            for (index, segment) in perimeter.segments().iter().enumerate() {
                let last = index + 1 == perimeter.segments().len();
                match segment.controls {
                    Some([c1, c2]) => {
                        expected.extend([world(c1), world(c2), world(segment.to)]);
                    }
                    None if last => {}
                    None => expected.push(world(segment.to)),
                }
            }

            assert_eq!(
                drawn.len(),
                expected.len(),
                "{kind:?} drew a different shape"
            );
            for (drawn, expected) in drawn.iter().zip(&expected) {
                assert_near(*drawn, *expected);
            }
        }
    }

    /// **An arrow bound to a shape stops on it and points at it.**
    ///
    /// The two halves of the last acceptance criterion, and they are the same
    /// fact seen twice: the head sits on the silhouette, so the shaft does not
    /// run on into the fill, and it is built at the true ordered end, so it
    /// points along the direction the arrow actually travels — at the shape,
    /// whichever way round the outline the user aimed.
    #[test]
    fn an_arrow_bound_to_a_shape_stops_on_it_and_points_at_it() {
        let bounds = Rect::new(Vec2::new(200.0, 200.0), Vec2::new(160.0, 100.0));
        let shape = crate::geometry::PerimeterShape::Ellipse;
        let tail = Vec2::new(-200.0, -400.0);

        for step in 0..16 {
            let angle = step as f32 / 16.0 * std::f32::consts::TAU;
            let aim = bounds.center() + Vec2::new(angle.cos(), angle.sin()) * 200.0;
            let tip = crate::geometry::nearest_perimeter_point(shape, bounds, 0.0, aim).point;

            // On the outline, so the stroke does not enter the fill.
            let radius = ((tip.x - bounds.center().x) / (bounds.width() * 0.5)).powi(2)
                + ((tip.y - bounds.center().y) / (bounds.height() * 0.5)).powi(2);
            assert!(
                (radius - 1.0).abs() < 1e-2,
                "the tip left the ellipse: {tip:?}"
            );

            let outline = outline_for_connector(NodeShape::Arrow, tail, tip)
                .expect("an arrow has an outline");
            let mut points = outline
                .commands()
                .iter()
                .filter_map(|command| match command {
                    SubpathCommand::MoveTo(p) | SubpathCommand::LineTo(p) => Some(*p),
                    _ => None,
                });
            assert_eq!(points.next(), Some(tail), "the shaft starts at the tail");
            assert_eq!(points.next(), Some(tip), "the shaft ends on the outline");

            // Both barbs fall behind the tip, along the shaft — the head points
            // the way the arrow is going.
            let forward = tip - tail;
            for barb in points.skip(1).step_by(2) {
                let back = barb - tip;
                assert!(
                    back.x * forward.x + back.y * forward.y < 0.0,
                    "a barb ran past the tip at {barb:?}"
                );
            }
        }
    }

    /// A node body goes through the same table, graph-node radius fallback
    /// included — so the rounded body the painter draws is the one an edge
    /// stops on.
    #[test]
    fn a_node_body_is_drawn_from_the_same_table_as_its_binding() {
        for shape in [
            NodeShape::Rectangle,
            NodeShape::RoundedRectangle,
            NodeShape::GraphNode,
            NodeShape::Ellipse,
            NodeShape::Diamond,
            NodeShape::Triangle,
        ] {
            let painted = outline_for_node(shape, rect(), 0.0).expect("a body has an outline");
            let bound = outline_of(shape.perimeter(0.0), rect());
            assert_eq!(painted, bound, "{shape:?}");
        }
    }
}
