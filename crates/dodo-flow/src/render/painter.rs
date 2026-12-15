//! [`WindowPainter`] — the GPUI end of the paint-order contract.
//!
//! **This is the only file in the crate that paints**, and it is deliberately
//! dull. It implements [`PrimitiveSink`] and nothing else: three methods that
//! translate one pure primitive into one GPUI call. It cannot choose an order,
//! because [`PaintPlan::paint_into`] is what calls it and that is where the
//! order lives.
//!
//! Two things it *does* decide, both because only the GPUI side can:
//!
//! - **The pane→window offset.** Everything in a [`PaintPlan`] is in
//!   pane-relative screen pixels, matching [`crate::geometry::Viewport`]'s
//!   convention, so the canvas does not have to know where the sidebar put it.
//!   This painter adds the element's origin as the last step before painting.
//! - **The true upload size.** GPUI 0.3 bins a path's curves into tiles and
//!   uploads one paint record, the tiles and each tile's curve list, against a
//!   256 MiB instance buffer. `upload_units` counts exactly those records, in
//!   104-byte units — the unit [`crate::budgets`] is written about and the
//!   number the sink returns. The plan uses estimates to choose what to draw,
//!   and this painter separately caps the measured units before submitting
//!   paths.
//!
//! # §9's text wraps, and where it wraps is decided elsewhere
//!
//! Phase 10 drew one line however much was typed; Phase 10.5 wraps. The
//! shaping call is `shape_wrapped` below, which carries the correction Phase 10's
//! own note needs — the argument it was passing as a wrap width was
//! `force_width`, a per-glyph advance, and it was scattering long labels rather
//! than truncating them.
//!
//! **Two of the three things wrapping needs are not in this file, on purpose.**
//! The width a run wraps into is [`crate::render::scene`]'s, because only the
//! scene knows a node's box; the height of a line and the lift that keeps a
//! block centred are [`TextPrimitive`]'s, because both are arithmetic and
//! arithmetic below the UI-framework line is arithmetic a test can assert. What
//! is left here is the call, the cache and the loop — which is what "this file
//! is deliberately dull" is supposed to mean.
//!
//! ## The limitation a user meets: text can outgrow its box downwards
//!
//! A wrapped paragraph is as tall as it needs to be, and nothing clamps it to
//! the element's height — so enough text in a short node spills above and below
//! it. Excalidraw grows the container instead, which is a resize on every
//! keystroke and therefore an edit through
//! [`FlowEditor`](crate::commands::FlowEditor) on every keystroke; that is a
//! decision about the document, not about painting, and it belongs with
//! whatever gives an element an auto-height.
//!
//! `shape_text` has a `line_clamp` that would cut the paragraph off at the
//! box's height instead. It is deliberately not used: **overflowing text is
//! visible and a user can fix it by dragging a corner; clamped text is words
//! that are simply gone**, with nothing on screen to say so.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Background, BorderStyle, Bounds, ContentMask, Corners, Edges, FillOptions,
    Font, Hsla, PaintedPath, Path, PathBuilder, PathCurve, PathPaint as GpuiPathPaint, PathStyle,
    PathTile, Pixels, Point, Rgba, StrokeOptions, TextAlign, TextRun, Window, WrappedLine, point,
    px,
};

use crate::{
    budgets,
    geometry::{Rect, Vec2},
    models::{Color, FontFamily, NodeIndex},
    render::{
        cache::{CachedGeometry, GeometryCache, ScreenAnchor, ShapedLineCache},
        plan::{
            ImagePrimitive, PathPaint, PathPrimitive, PrimitiveSink, QuadPrimitive, TextPrimitive,
        },
        shapes::{Outline, SubpathCommand},
    },
};

/// **A built GPUI path, and what painting it uploads.**
///
/// GPUI 0.3 no longer tessellates. A [`Path`] is an opaque list of monotone
/// quadratic curves, and `Window::paint_path` bins those curves into tiles on
/// every paint; the GPU computes coverage per pixel from the tiles. There is no
/// vertex buffer left to count or to move, so this is what §23's cache holds
/// instead of `Path<Pixels>`:
///
/// - **the window-space outline it was built from**, because a built path can
///   no longer be translated in place. A reposition maps the outline and
///   rebuilds the curves — outline to curves is a linear pass with no
///   triangulation, which is what the old in-place vertex move existed to
///   avoid;
/// - **its cost in budget units**, measured exactly rather than estimated:
///   `upload_units` runs GPUI's own binning and counts the paint, curve and
///   tile records it would upload. It is measured again on every reposition:
///   the grid is anchored at the path's bounds, but how neighbouring cells
///   merge into tiles still depends on sub-pixel alignment, so a pan can move
///   the count by a few units either way, and a guard spends exact numbers.
#[derive(Clone)]
pub struct BuiltPath {
    path: Path,
    outline: Outline,
    paint: PathPaint,
    scale_factor: f32,
    units: u32,
}

impl BuiltPath {
    /// What painting this uploads, in [`budgets::METAL_BYTES_PER_UPLOADED_VERTEX`]
    /// units — the number [`crate::budgets`] is written about.
    pub fn units(&self) -> u32 {
        self.units
    }

    /// The GPUI path, for `paint_path`, which consumes its argument. Cheap: the
    /// curves are behind an `Arc`.
    pub fn path(&self) -> Path {
        self.path.clone()
    }
}

impl CachedGeometry for BuiltPath {
    fn vertex_count(&self) -> u32 {
        self.units
    }

    fn transform(&mut self, scale: f32, offset: Vec2) {
        let mut moved = Outline::with_capacity(self.outline.commands().len());
        let map = |p: Vec2| p * scale + offset;
        for command in self.outline.commands() {
            match *command {
                SubpathCommand::MoveTo(p) => moved.move_to(map(p)),
                SubpathCommand::LineTo(p) => moved.line_to(map(p)),
                SubpathCommand::CubicTo { c1, c2, to } => moved.cubic_to(map(c1), map(c2), map(to)),
                SubpathCommand::Close => moved.close(),
            };
        }
        self.outline = moved;
        if let Some(path) = gpui_path(&self.outline, self.paint) {
            self.units = upload_units(&path, self.scale_factor);
            self.path = path;
        }
    }
}

/// A pure [`Color`] as GPUI's.
///
/// Free-standing rather than a `From` impl because `Color` is defined in
/// `models/`, which may not name a UI framework — so the conversion has to live
/// on this side of the boundary. That is the boundary working, not chafing.
pub fn to_hsla(color: Color) -> Hsla {
    Rgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
    .into()
}

fn to_background(color: Color) -> Background {
    to_hsla(color).into()
}

fn to_point(v: Vec2) -> Point<Pixels> {
    point(px(v.x), px(v.y))
}

fn to_bounds(rect: Rect) -> Bounds<Pixels> {
    let rect = rect.normalized();
    Bounds {
        origin: to_point(rect.origin),
        size: gpui_kit::size(px(rect.size.x), px(rect.size.y)),
    }
}

/// GPUI's colour as the crate's pure one — the inverse of [`to_hsla`], and it
/// lives here for the same reason: `models/` may not name a UI framework, so a
/// theme colour can only be converted on this side of the boundary.
///
/// Two callers, which is why it is here rather than in either of them: the
/// canvas resolves its ink from the theme every frame
/// ([`FlowView`](crate::views::FlowView)), and the tool palette resolves its
/// glyph colour the same way.
pub fn from_hsla(color: Hsla) -> Color {
    let rgba: Rgba = color.into();
    Color::rgba(rgba.r, rgba.g, rgba.b, rgba.a)
}

/// Turns a window-space [`Outline`] into a [`BuiltPath`], measured for a
/// display at `scale_factor`.
///
/// Returns `None` for an outline GPUI refuses or one that bins to nothing — a
/// zero-area shape, a stroke of width zero. Both are ordinary states (a shape
/// being dragged out from a single click starts at zero size), so neither is an
/// error.
///
/// There is no tolerance argument any more: GPUI 0.3 flattens cubics to
/// quadratics at its own fixed 0.25 px and fills them analytically, so
/// [`RenderQuality::flattening_tolerance`](crate::models::RenderQuality) still
/// prices a path in [`Outline::estimated_vertices`] and still keys the cache,
/// but no longer changes what GPUI builds.
///
/// Public because §23's geometry cache needs exactly this and must not grow a
/// second copy of it.
pub fn build_path(outline: &Outline, paint: PathPaint, scale_factor: f32) -> Option<BuiltPath> {
    let path = gpui_path(outline, paint)?;
    let units = upload_units(&path, scale_factor);
    (units > 0).then(|| BuiltPath {
        path,
        outline: outline.clone(),
        paint,
        scale_factor,
        units,
    })
}

/// The GPUI half of [`build_path`]: the outline as GPUI curves.
fn gpui_path(outline: &Outline, paint: PathPaint) -> Option<Path> {
    if outline.is_empty() {
        return None;
    }

    let style = match paint {
        PathPaint::Fill(_) => PathStyle::Fill(FillOptions::default()),
        PathPaint::Stroke { width, .. } | PathPaint::DashedStroke { width, .. } => {
            if width <= 0.0 {
                return None;
            }
            PathStyle::Stroke(StrokeOptions {
                line_width: width,
                ..StrokeOptions::default()
            })
        }
    };

    let mut builder = PathBuilder::fill().with_style(style);
    if let PathPaint::DashedStroke { dash, .. } = paint {
        // `dash_array` duplicates an odd-length array to make it even, so the
        // two-element form is passed through exactly as written.
        builder = builder.dash_array(&[px(dash.on.max(0.0)), px(dash.off.max(0.0))]);
    }
    for command in outline.commands() {
        match *command {
            SubpathCommand::MoveTo(p) => builder.move_to(to_point(p)),
            SubpathCommand::LineTo(p) => builder.line_to(to_point(p)),
            SubpathCommand::CubicTo { c1, c2, to } => {
                builder.cubic_bezier_to(to_point(to), to_point(c1), to_point(c2))
            }
            SubpathCommand::Close => builder.close(),
        }
    }

    // A build failure (a non-finite point) is a shape GPUI would have dropped
    // anyway. Painting nothing is the same outcome without the panic, and dodo
    // installs no logger for a warning to reach.
    builder.build().ok()
}

/// **What painting `path` uploads, in budget units** — GPUI's own binning,
/// run once, counted record by record.
///
/// `Window::paint_path` builds exactly this [`PaintedPath`] and appends exactly
/// these records to the frame's instance buffer, so the count is the upload,
/// not a model of it. It is taken against an unbounded content mask, so it is
/// the whole path's cost: the real paint clips to the pane and uploads no more.
pub(crate) fn upload_units(path: &Path, scale_factor: f32) -> u32 {
    let unbounded = ContentMask {
        bounds: Bounds {
            origin: point(px(-1.0e7), px(-1.0e7)),
            size: gpui_kit::size(px(2.0e7), px(2.0e7)),
        },
    };
    let painted = PaintedPath::new(
        path.clone(),
        scale_factor,
        unbounded,
        Background::from(Hsla::default()),
    );
    let (mut paints, mut curves, mut tiles) = (Vec::new(), Vec::new(), Vec::new());
    painted.append_to(&mut paints, &mut curves, &mut tiles);
    if tiles.is_empty() {
        return 0;
    }
    let bytes = paints.len() * std::mem::size_of::<GpuiPathPaint>()
        + curves.len() * std::mem::size_of::<PathCurve>()
        + tiles.len() * std::mem::size_of::<PathTile>();
    bytes.div_ceil(budgets::METAL_BYTES_PER_UPLOADED_VERTEX as usize) as u32
}

/// **One label, shaped and wrapped** — what §23's text cache holds after
/// Phase 10.5.
///
/// `shape_text` returns one [`WrappedLine`] per *hard* newline, each of which
/// may itself have wrapped onto several visual lines. Both counts matter and
/// neither is derivable from the other, so both are measured once here, at
/// shaping time, rather than walked again on every frame that paints the label.
///
/// Held behind an [`Arc`] in the cache. A hit has to be cloned out before the
/// window can be borrowed to paint it — Phase 0 §3 correction 13, the same
/// constraint the geometry cache lives with — and a refcount bump is a strictly
/// cheaper clone than the `ShapedLine` copy this replaced.
#[derive(Debug)]
pub struct WrappedText {
    /// One entry per hard line; each carries its own wrap boundaries.
    pub lines: Vec<WrappedLine>,
    /// **Visual** lines: hard lines plus every wrap boundary inside them. What
    /// the vertical centring is computed from.
    pub visual_lines: u32,
    /// The widest line, in screen pixels, for
    /// [`TextAlign::offset`](crate::models::TextAlign::offset).
    pub width: f32,
    /// The count the sink reports, in the same units Phase 5 reported it: the
    /// laid-out byte length.
    pub glyphs: u32,
}

/// §23's text cache, as the canvas holds it.
///
/// An alias rather than the type written out, so the one file above the
/// UI-framework line that has to name it — [`FlowView`](crate::views::FlowView),
/// which owns the cache for the frame — names it in one place.
pub type TextCache = ShapedLineCache<Arc<WrappedText>>;

/// Paints a [`PaintPlan`](crate::render::plan::PaintPlan) into a window.
///
/// Borrows the window for the length of one frame, so it is constructed inside
/// the canvas paint closure and dropped there.
/// **One image element's picture, already laid out** — the bridge between
/// §10's plan and GPUI's element tree.
///
/// A picture is the one primitive this crate paints as an *element* rather than
/// through a `Window::paint_*` call, and the reason is per-element opacity:
/// `Window::paint_image` reads its alpha from `Window::element_opacity`, which
/// is `pub(crate)` in GPUI and is written by exactly one thing — a styled
/// element's own paint. So the Opacity row the property panel gives every kind
/// would have been a control that writes a field no painter reads, which is the
/// failure this crate has now met three times (Phase 7's dead bindings, Phase
/// 7.5's absent palette, Phase 11's unread `fill_style`).
///
/// The element is built and **prepainted** by `views::images` during the
/// canvas's prepaint, and painted here at the point in
/// [`PaintPlan::paint_into`](crate::render::PaintPlan::paint_into)'s order that
/// the image run occupies. That split is what lets a picture keep its place in
/// the paint order *and* carry an opacity, a crop clip and a corner radius,
/// none of which the raw call offers.
pub struct PictureElement {
    /// Which element this picture belongs to. Matched against
    /// [`ImagePrimitive::node`], rather than trusting two independently built
    /// lists to be in the same order.
    pub node: NodeIndex,
    /// Rotation consumed by this render half; prepaint and plan must agree.
    pub angle: f32,
    pub element: AnyElement,
}

pub struct WindowPainter<'a> {
    window: &'a mut Window,
    /// The canvas element's top-left in window coordinates.
    origin: Vec2,
    cx: &'a mut App,
    /// §23's tessellation cache. **Keyed in window space** — the anchor below
    /// folds the element's origin in — so a pane that moves is just another
    /// translation and nothing has to be rebuilt for it.
    geometry: &'a mut GeometryCache<BuiltPath>,
    text: &'a mut TextCache,
    fonts: FontSet,
    /// §10's prepainted pictures, one per visible image element. Empty on a
    /// painter nobody gave any — a test, or a frame with no pictures on it —
    /// and an image primitive with no entry paints nothing and says so through
    /// [`PaintStats::images`](crate::render::PaintStats::images).
    pictures: &'a mut [PictureElement],
    remaining_vertices: usize,
}

/// **The three faces §9's [`FontFamily`] resolves to**, chosen once per frame
/// rather than per label.
///
/// Resolved by the caller rather than here for the reason every colour in
/// `models/` is an `Option<Color>`: the theme is what knows which UI and
/// monospace faces this build is drawing with, and only `views/` may name a
/// theme. This painter is handed the answer.
///
/// **`hand_drawn` is honestly a preference, not a promise.** dodo ships no
/// hand-drawn face — see
/// [`FontFamily::preferred_faces`](crate::models::FontFamily::preferred_faces)
/// for why — so `views::flow` probes the text system for the platform's
/// candidates and falls back to `normal`. On a machine with none of them
/// installed, choosing Hand-drawn changes nothing on screen. That is a
/// limitation a user meets, and it is recorded here because this is where it is
/// caused.
#[derive(Debug, Clone)]
pub struct FontSet {
    pub normal: Font,
    pub hand_drawn: Font,
    pub code: Font,
}

impl FontSet {
    /// All three the same face — the honest default before a theme has been
    /// consulted, and what [`WindowPainter::new`] uses.
    pub fn uniform(font: Font) -> FontSet {
        FontSet {
            hand_drawn: font.clone(),
            code: font.clone(),
            normal: font,
        }
    }

    /// The face one family resolves to. `pub` because the rich half of the
    /// hybrid renderer draws its own labels and has to draw them in the same
    /// face this painter would — see `views::nodes`.
    pub fn face(&self, family: FontFamily) -> &Font {
        match family {
            FontFamily::Normal => &self.normal,
            FontFamily::HandDrawn => &self.hand_drawn,
            FontFamily::Code => &self.code,
        }
    }
}

impl<'a> WindowPainter<'a> {
    /// A painter with no caches — every path tessellated fresh, every label
    /// shaped fresh.
    ///
    /// Kept because it is what a test or a one-off render wants, and because it
    /// is the honest baseline the cached path is measured against. The canvas
    /// itself uses [`WindowPainter::with_fonts`], which also carries §9's three
    /// faces.
    pub fn new(
        window: &'a mut Window,
        cx: &'a mut App,
        bounds: Bounds<Pixels>,
        geometry: &'a mut GeometryCache<BuiltPath>,
        text: &'a mut TextCache,
    ) -> WindowPainter<'a> {
        let fonts = FontSet::uniform(window.text_style().font());
        WindowPainter::with_fonts(window, cx, bounds, geometry, text, fonts)
    }

    /// The same painter with the theme's three faces (§9). What the canvas
    /// uses; [`WindowPainter::new`] is the one-face form.
    pub fn with_fonts(
        window: &'a mut Window,
        cx: &'a mut App,
        bounds: Bounds<Pixels>,
        geometry: &'a mut GeometryCache<BuiltPath>,
        text: &'a mut TextCache,
        fonts: FontSet,
    ) -> WindowPainter<'a> {
        WindowPainter {
            window,
            origin: Vec2::new(bounds.origin.x.as_f32(), bounds.origin.y.as_f32()),
            cx,
            geometry,
            text,
            fonts,
            pictures: &mut [],
            remaining_vertices: budgets::current()
                .safe_path_vertex_ceiling
                .saturating_sub(budgets::CHROME_PATH_VERTEX_RESERVE)
                as usize,
        }
    }

    /// Hands the painter this frame's prepainted pictures (§10).
    ///
    /// A builder rather than a seventh constructor argument because almost
    /// nothing has any: a document with no images, and every test in this
    /// crate, passes none.
    pub fn with_pictures(mut self, pictures: &'a mut [PictureElement]) -> WindowPainter<'a> {
        self.pictures = pictures;
        self
    }

    /// The anchor a frame's caches should be started at: the camera, with the
    /// canvas element's origin folded in.
    ///
    /// Folding the origin in is what lets the cache hold **window-space**
    /// tessellations. The alternative — caching pane-relative and translating
    /// at paint time — would touch every vertex of every path on every frame,
    /// which is the cost the cache exists to remove.
    pub fn anchor(viewport: &crate::geometry::Viewport, bounds: Bounds<Pixels>) -> ScreenAnchor {
        let mut anchor = ScreenAnchor::of(viewport);
        anchor.origin += Vec2::new(bounds.origin.x.as_f32(), bounds.origin.y.as_f32());
        anchor
    }

    fn place(&self, rect: Rect) -> Bounds<Pixels> {
        to_bounds(rect.translated(self.origin))
    }

    /// The outline in window space, which is where the cache holds it.
    fn window_outline(&self, outline: &Outline) -> Outline {
        let mut moved = Outline::with_capacity(outline.commands().len());
        for command in outline.commands() {
            match *command {
                SubpathCommand::MoveTo(p) => moved.move_to(p + self.origin),
                SubpathCommand::LineTo(p) => moved.line_to(p + self.origin),
                SubpathCommand::CubicTo { c1, c2, to } => {
                    moved.cubic_to(c1 + self.origin, c2 + self.origin, to + self.origin)
                }
                SubpathCommand::Close => moved.close(),
            };
        }
        moved
    }
}

// Estimates choose LOD, but only GPUI's binning knows the actual upload size.
pub(crate) fn reserve_vertices(remaining: &mut usize, vertices: usize) -> bool {
    if vertices > *remaining {
        return false;
    }
    *remaining -= vertices;
    true
}

impl PrimitiveSink for WindowPainter<'_> {
    fn quad(&mut self, quad: &QuadPrimitive) {
        let bounds = self.place(quad.bounds);
        if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
            return;
        }

        self.window.paint_quad(gpui_kit::PaintQuad {
            bounds,
            corner_radii: Corners::all(px(quad.corner_radius.max(0.0))),
            background: to_background(quad.background),
            border_widths: Edges::all(px(quad.border_width.max(0.0))),
            border_color: to_hsla(quad.border_color),
            border_style: BorderStyle::Solid,
        });
    }

    /// **Paints one picture** — by painting the element `views::images`
    /// prepainted for it, at this point in the paint order.
    ///
    /// The lookup is by [`NodeIndex`] rather than by position, because the two
    /// lists are built by different passes: the prepaint walks the snapshot and
    /// the plan walks it again in *depth* order. Trusting them to agree would
    /// be a picture drawn in another picture's frame the first time somebody
    /// pressed a Layers button.
    ///
    /// Answers `0` when there is no entry, which is the honest report of a
    /// resource that could not be decoded — see [`PictureElement`].
    fn image(&mut self, image: &ImagePrimitive) -> u32 {
        let Some(entry) = self
            .pictures
            .iter_mut()
            .find(|picture| picture.node == image.node)
        else {
            return 0;
        };

        debug_assert_eq!(entry.angle, image.angle);
        entry.element.paint(self.window, self.cx);
        1
    }

    /// **Paints one path, through §23's cache.**
    ///
    /// The cache is asked first; a hit comes back already repositioned for this
    /// frame's camera. `paint_path` consumes its argument, so the cached path is
    /// cloned into it — under GPUI 0.3 that clone is an `Arc` bump on the
    /// curves, and the binning `paint_path` then does is GPUI's, every frame,
    /// cached or not.
    ///
    /// A path with no key — an overlay — skips the cache entirely, because §23
    /// says not to cache what changes every frame.
    fn path(&mut self, path: &PathPrimitive) -> u32 {
        if path.paint.color().is_invisible() {
            return 0;
        }

        let background = to_background(path.paint.color());

        if let Some(cached) = path.key.and_then(|key| self.geometry.get(&key)) {
            let units = cached.units();
            if !reserve_vertices(&mut self.remaining_vertices, units as usize) {
                return 0;
            }
            let built = cached.path();
            self.window.paint_path(built, background);
            return units;
        }

        // Translated into window space *before* it is built, so the built path
        // is the one the cache holds and no second transform is applied on the
        // way to the GPU.
        let outline = self.window_outline(&path.outline);
        let scale_factor = self.window.scale_factor();
        let Some(built) = build_path(&outline, path.paint, scale_factor) else {
            return 0;
        };

        let units = built.units();
        if !reserve_vertices(&mut self.remaining_vertices, units as usize) {
            return 0;
        }
        let gpui_path = built.path();
        if let Some(key) = path.key {
            self.geometry.insert(key, built);
        }
        self.window.paint_path(gpui_path, background);
        units
    }

    /// **Paints one label, through the engine's own text cache** (§9), wrapped
    /// to its host's width (§9, Phase 10.5).
    ///
    /// The size arriving here is already quantised onto the LOD ladder and the
    /// wrap width onto [`TextKey::quantize_wrap_width`](crate::render::cache::TextKey::quantize_wrap_width),
    /// so a zoom gesture asks for a handful of distinct layouts rather than one
    /// per frame — both are part of the cache key, and GPUI's own layout cache
    /// is only two frames deep. Shaping is ~7–11 µs against ~1.7 µs to paint a
    /// cached line, which at a thousand labels is the difference between 11.1 ms
    /// and 3.7 ms a frame.
    ///
    /// Text is **last** in the paint order, and that is settled by
    /// [`PaintPlan::paint_into`](crate::render::plan::PaintPlan::paint_into)
    /// rather than here.
    fn text(&mut self, text: &TextPrimitive) -> u32 {
        if text.color.is_invisible() || text.font_size <= 0.0 {
            return 0;
        }

        let wrapped = match self.text.get(&text.key) {
            // A refcount bump. The borrow has to end before the window can be
            // borrowed to paint, which is why this is cloned rather than held.
            Some(cached) => Arc::clone(cached),
            None => {
                // One run: the canvas draws a node's label in one style. Rich
                // text inside a node is its element's business, where GPUI's
                // own layout does it properly.
                let run = TextRun {
                    len: text.text.len(),
                    font: self.fonts.face(text.family).clone(),
                    color: to_hsla(text.color),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = Arc::new(shape_wrapped(
                    self.window,
                    text.text.as_ref(),
                    text.font_size,
                    text.wrap_width,
                    run,
                ));
                self.text.insert(text.key, Arc::clone(&shaped));
                shaped
            }
        };

        // **Alignment is applied here, from the shaped width**, and it could
        // not have been applied earlier: only the text system knows how wide a
        // run turned out, and `TextPrimitive::origin` is built before anything
        // is shaped. GPUI's own `TextAlign` is deliberately not used — it
        // aligns within the *wrap width* it is handed, which is a different
        // number from `max_width` and would therefore be a second, disagreeing
        // answer. One arithmetic offset, asserted with no window by
        // `TextAlign::offset`.
        let indent = text.align.offset(text.max_width, wrapped.width.max(0.0));
        // **And the vertical half of the same idea.** `origin` is the top-left
        // of a single line centred on the element, because that is all a scene
        // builder can know; the block has to rise by half of every line past
        // the first, which is `TextPrimitive::vertical_offset` and is zero for
        // one line.
        let lift = text.vertical_offset(wrapped.visual_lines);
        let mut local_origin = text.origin + Vec2::new(indent, lift);
        let line_height = px(text.line_height());

        for line in wrapped.lines.iter() {
            let origin = to_point(
                local_origin.rotated_about(text.rotation_center, text.angle) + self.origin,
            );
            // `align` is `Left` and `bounds` `None` because both alignments are
            // already in `origin` above; handing GPUI a second answer here is
            // exactly how the two would drift.
            let _ = line.paint(
                origin,
                line_height,
                TextAlign::Left,
                None,
                self.window,
                self.cx,
            );
            // Each hard line advances by its own wrapped height, so a paragraph
            // after a long one starts below it rather than on top of it.
            let lines = line.wrap_boundaries.len() as f32 + 1.0;
            local_origin.y += line_height.as_f32() * lines;
        }

        wrapped.glyphs
    }
}

/// **The shaping call, and the change that made §9's text more than one line.**
///
/// `shape_text` rather than `shape_line`, and the difference is not only that
/// one wraps. Phase 10 called
/// `shape_line(text, size, &runs, Some(px(max_width)))` and recorded that a
/// label longer than its box was "truncated by the wrap width". **That fourth
/// argument is not a wrap width and never was**: it is `force_width`, the
/// per-glyph advance a terminal grid uses, and passing a box width there scatters
/// the glyphs of any label longer than half the box onto a lattice of
/// `max_width` steps. Nothing truncated, nothing wrapped, and a long label came
/// apart. `shape_text`'s fourth argument *is* the wrap width, which is why the
/// three changes that doc named — `shape_text`, a `WrappedLine` in the cache,
/// and a line-height model — were the right three even though the reason given
/// for the first was wrong.
///
/// Newlines are kept rather than flattened to spaces: `shape_text` splits on
/// them itself and returns one [`WrappedLine`] each, so a typed paragraph
/// survives as a paragraph. `\r` is still flattened — the splitter only knows
/// `\n`, and a stray carriage return would otherwise shape as a glyph.
fn shape_wrapped(
    window: &Window,
    text: &str,
    font_size: f32,
    wrap_width: f32,
    run: TextRun,
) -> WrappedText {
    let content: String = text
        .chars()
        .map(|c| if c == '\r' { ' ' } else { c })
        .collect();
    let mut run = run;
    run.len = content.len();

    let lines = window
        .text_system()
        .shape_text(
            content.into(),
            px(font_size),
            &[run],
            Some(px(wrap_width.max(1.0))),
            None,
        )
        .unwrap_or_default();

    let mut visual_lines = 0_u32;
    let mut width = 0.0_f32;
    let mut glyphs = 0_u32;
    for line in lines.iter() {
        visual_lines += line.wrap_boundaries.len() as u32 + 1;
        width = width.max(line.width().as_f32());
        glyphs += line.len() as u32;
    }

    WrappedText {
        lines: lines.into_iter().collect(),
        // A `shape_text` that returned nothing still occupies one line's worth
        // of space, and reporting zero would make `vertical_offset` lift an
        // empty block by half a line.
        visual_lines: visual_lines.max(1),
        width,
        glyphs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::RenderQuality,
        render::{plan::DashSpec, shapes},
    };

    /// Every shape this phase draws, filled and stroked, across the tolerance
    /// range. Tessellation needs lyon but not a window, so this runs as an
    /// ordinary unit test.
    fn each_shape() -> Vec<(&'static str, Outline)> {
        let rect = Rect::new(Vec2::new(0.0, 0.0), Vec2::new(160.0, 90.0));
        vec![
            ("rectangle", shapes::rectangle(rect)),
            ("rounded rectangle", shapes::rounded_rectangle(rect, 16.0)),
            ("ellipse", shapes::ellipse(rect)),
            ("diamond", shapes::diamond(rect)),
            ("triangle", shapes::triangle(rect)),
            (
                "long diagonal",
                shapes::line_between(Vec2::ZERO, Vec2::new(1500.0, 1100.0)),
            ),
        ]
    }

    /// Shapes far larger than a node at working zoom — a canvas zoomed in on
    /// one element. Covered by the upper-bound test, not by the looseness test,
    /// because an axis-aligned fill's edge tiles merge and its real upload stops
    /// growing with size while the estimate's length term does not.
    fn zoomed_shapes() -> Vec<(&'static str, Outline)> {
        let big = Rect::new(Vec2::ZERO, Vec2::new(2000.0, 1000.0));
        vec![
            ("big rectangle", shapes::rectangle(big)),
            ("big ellipse", shapes::ellipse(big)),
            (
                "big rounded rectangle",
                shapes::rounded_rectangle(big, 64.0),
            ),
        ]
    }

    #[test]
    fn actual_vertex_guard_handles_oversized_and_crowded_frames_on_every_host() {
        use crate::budgets::for_host;
        use dodo_paths::HostOs;

        let outline = shapes::ellipse(Rect::new(Vec2::ZERO, Vec2::new(160.0, 90.0)));
        let built = build_path(&outline, PathPaint::Fill(Color::WHITE), 2.0).unwrap();
        let units = built.units() as usize;
        assert!(units > 0);
        for host in [HostOs::MacOs, HostOs::Windows, HostOs::Unix] {
            let budget = for_host(host);
            let ceiling = budget
                .safe_path_vertex_ceiling
                .saturating_sub(budgets::CHROME_PATH_VERTEX_RESERVE)
                as usize;
            let mut remaining = ceiling;
            assert!(!reserve_vertices(&mut remaining, ceiling + 1));
            let mut drawn = 0;
            for _ in 0..=ceiling / units {
                if reserve_vertices(&mut remaining, units) {
                    drawn += units;
                }
            }
            assert!(drawn > 0 && drawn <= ceiling, "{host:?}: {drawn}");
            assert!(drawn + units > ceiling);
            assert!(drawn < budget.hard_path_vertex_ceiling as usize);
        }
    }

    /// The scales the canvas is drawn at: a standard display and a Retina one.
    /// Binning happens in device pixels, so the same outline costs more at 2×.
    const SCALES: [f32; 2] = [1.0, 2.0];

    /// The estimate is conservative for the ordinary shapes on the canvas, at
    /// every tolerance rung and both display scales. The painter still caps the
    /// measured units before submitting a path, because a shape outside this
    /// list is not covered by this test.
    #[test]
    fn the_estimate_is_an_upper_bound_on_every_real_upload() {
        for quality in [
            RenderQuality::PRECISE,
            RenderQuality::BALANCED,
            RenderQuality::DRAFT,
        ] {
            for (name, outline) in each_shape().into_iter().chain(zoomed_shapes()) {
                for paint in [
                    PathPaint::Fill(Color::WHITE),
                    PathPaint::Stroke {
                        color: Color::WHITE,
                        width: 2.0,
                    },
                    PathPaint::DashedStroke {
                        color: Color::WHITE,
                        width: 2.0,
                        dash: DashSpec::new(8.0, 4.0),
                    },
                ] {
                    for scale in SCALES {
                        let estimated = outline.estimated_vertices(paint, quality);
                        let actual = build_path(&outline, paint, scale)
                            .map(|path| path.units())
                            .unwrap_or(0);

                        assert!(
                            estimated >= actual,
                            "{name} {paint:?} at tolerance {} and {scale}× under-estimated: \
                             {estimated} < {actual} actual units",
                            quality.flattening_tolerance
                        );
                    }
                }
            }
        }
    }

    /// The bound has to be *useful*, not merely safe — an estimate ten times
    /// the truth would throw away shapes the frame could easily have afforded.
    #[test]
    fn the_estimate_is_not_wastefully_loose() {
        for (name, outline) in each_shape() {
            let paint = PathPaint::Fill(Color::WHITE);
            let quality = RenderQuality::BALANCED;
            let estimated = outline.estimated_vertices(paint, quality);
            let actual = build_path(&outline, paint, 1.0)
                .map(|path| path.units())
                .unwrap_or(0);

            assert!(
                actual > 0 && estimated <= actual * 8,
                "{name}: estimate {estimated} against {actual} actual"
            );
        }
    }

    /// `build_path` returns `None` rather than panicking on the shapes a user
    /// produces mid-gesture.
    #[test]
    fn degenerate_input_declines_instead_of_failing() {
        let zero = Rect::new(Vec2::splat(10.0), Vec2::ZERO);

        assert!(build_path(&Outline::new(), PathPaint::Fill(Color::WHITE), 1.0).is_none());
        assert!(
            build_path(
                &shapes::rectangle(zero),
                PathPaint::Stroke {
                    color: Color::WHITE,
                    width: 0.0
                },
                1.0
            )
            .is_none(),
            "a zero-width stroke has no geometry"
        );
        assert!(
            build_path(&shapes::rectangle(zero), PathPaint::Fill(Color::WHITE), 1.0).is_none(),
            "a zero-area fill bins to nothing"
        );
    }

    /// A repositioned cache entry spends what the moved path really uploads,
    /// not what it uploaded where it was built — a pan alone moves the count
    /// (a 160×90 rounded rectangle, stroked, measured 35 and then 33 units).
    #[test]
    fn a_repositioned_path_is_measured_where_it_now_is() {
        for (name, outline) in each_shape() {
            for scale in SCALES {
                let paint = PathPaint::Stroke {
                    color: Color::WHITE,
                    width: 2.0,
                };
                let mut built = build_path(&outline, paint, scale)
                    .unwrap_or_else(|| panic!("{name} built nothing"));
                let before = built.units();

                built.transform(1.0, Vec2::new(311.0, -47.0));
                let panned = upload_units(&built.path(), scale);
                assert_eq!(
                    built.units(),
                    panned,
                    "{name} at {scale}×: stale after a pan"
                );
                assert!(
                    panned.abs_diff(before) <= before / 4,
                    "{name}: {before} → {panned}"
                );

                built.transform(3.0, Vec2::ZERO);
                let rescaled = upload_units(&built.path(), scale);
                assert_eq!(
                    built.units(),
                    rescaled,
                    "{name} at {scale}×: stale after a rescale"
                );
            }
        }
    }

    #[test]
    fn colour_survives_the_round_trip_into_gpuis_space() {
        let hsla = to_hsla(Color::rgba(0.2, 0.4, 0.6, 0.8));
        let back: Rgba = hsla.into();

        assert!((back.r - 0.2).abs() < 1e-3);
        assert!((back.g - 0.4).abs() < 1e-3);
        assert!((back.b - 0.6).abs() < 1e-3);
        assert!((back.a - 0.8).abs() < 1e-3);
    }
}
