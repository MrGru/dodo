//! [`FlowView`] — the canvas pane: the grid, the shapes, pan, zoom and the
//! selection rectangle.
//!
//! # The shape of a frame
//!
//! `render` builds a `div` and a `canvas()` and does only bounded work: the
//! viewport snapshot, plus Phase 8's revision comparison that copies a document
//! only after an edit. Everything else happens in the canvas's paint closure,
//! and that split is a contract rather
//! than a style: dodo's root `AGENTS.md` records why `render` bodies must stay
//! cheap — a dirty child marks its whole ancestor path dirty, and an ancestor
//! redraw sets `Window::refreshing`, which bypasses the element cache for every
//! descendant. So this `render` re-runs whenever anything above it in the app
//! redraws, with nothing of its own changed. A `render` that generated the grid
//! would generate it for a progress tick in another tool.
//!
//! Inside the paint closure the order is fixed and each step earns its place:
//!
//! ```text
//! measure pane ─> resolve theme ink ─> clear plan ─> grid ─> shapes ─>
//! selection rect ─> enforce vertex ceiling ─> paint_into(WindowPainter) ─>
//! install input listeners
//! ```
//!
//! The plan is a field rather than a local, so a pan frame reuses its buffers
//! instead of reallocating them (§40 rules 13 and 14), and
//! `enforce_vertex_ceiling` runs before anything is painted because the ceiling
//! it guards is a **black window**, not a slow frame — see [`crate::budgets`].
//!
//! # Repaint is driven by change, never by a clock
//!
//! §35 and §40 rule 15 forbid a permanent frame loop, and Phase 0 measured the
//! idle cost of getting this right at 2 paints in 3 seconds. Every repaint here
//! comes from a `cx.notify()` in a mouse or key handler — a real event that
//! really changed something, which is why [`InteractionEffect::needs_repaint`]
//! exists rather than an unconditional notify.
//!
//! There is a trap immediately next to this and dodo's root `AGENTS.md` names
//! it: `WindowInvalidator::invalidate_view` only marks the window dirty in
//! `DrawPhase::None`, so a `cx.notify()` from inside prepaint or paint records
//! the dirty view and **schedules nothing**. Nothing in this file notifies from
//! paint. The paint closure does mutate `self` — it measures the pane, records
//! [`PaintStats`] and stores the grid level — but every one of those is
//! *derived from the frame being painted*, so none of them needs another frame.
//!
//! # Input, and what is actually known about it
//!
//! Listeners are registered from inside paint via `Window::on_mouse_event`,
//! which is the only place GPUI accepts them. There is **no implicit hit
//! testing** — a listener registered this way receives every mouse event in the
//! window — so every handler checks the canvas hitbox itself, and positions
//! arrive in *window* coordinates and have the element's origin subtracted
//! before they reach [`Viewport`].
//!
//! Drags use `Window::capture_pointer`, which routes moves and the mouse-up to
//! this hitbox regardless of where the pointer actually is, and auto-releases
//! on mouse up. That is what lets a pan continue off the edge of the pane.
//!
//! ## Every overlay the canvas draws over itself has to `occlude()`
//!
//! **This is the second half of "there is no implicit hit testing", and leaving
//! it out is silent.** The canvas's listeners gate on `hitbox.is_hovered`, and
//! a hitbox is "hovered" whenever it is in the frame's hit test — which holds
//! every hitbox under the pointer from the front backwards, stopping only at
//! one whose behaviour is `HitboxBehavior::BlockMouse`. An overlay built with a
//! plain `div()` gets `HitboxBehavior::Normal`, so the canvas's hitbox stays in
//! the set and **one press is delivered to the overlay and to the canvas
//! both** — the overlay first, because bubble-phase listeners run front to
//! back.
//!
//! It cost two of the three bugs the captain found by using the canvas:
//!
//! - Pressing a tool button armed the tool *and* was read by the canvas as the
//!   press that starts a creation. The release, under the drag threshold, made
//!   it a click, so picking Rectangle dropped a default-sized rectangle under
//!   the palette. `views::palette` carries it.
//! - Pressing a property control applied the edit *and* was read by the canvas
//!   as a press on empty canvas, which begins a rubber band whose release
//!   replaces the selection with nothing. The panel is drawn from the
//!   selection, so it disappeared. `views::properties` carries it.
//!
//! Neither could have been noticed by a test in this crate: it is a fact about
//! how GPUI composes two hitboxes, and every test here is windowless. What is
//! testable is that the overlays *declare* it, which is
//! [`tests::every_overlay_the_canvas_draws_over_itself_blocks_the_press`].
//!
//! The rule, therefore: **anything this view stacks over the canvas — the
//! palette, the property panel, the caret — is `occlude()`d where it is
//! built.** The rich node layer deliberately is not: a press on a node is
//! supposed to reach the canvas, which is what resolves it to a target.
//!
//! **`DODO_FLOW_TRACE_INPUT=1` prints every event this view receives.** It is
//! here because Phase 0 could not trigger a single real input event — macOS
//! discards synthetic ones from an untrusted process — so everything known
//! about how mouse, scroll and pinch arrive was read from GPUI's source rather
//! than observed. The trace is how that gets checked on a real machine, and it
//! costs one atomic load per event when it is off.
//!
//! **Keyboard input has a precondition the mouse does not**: it goes down the
//! *focus* path. See [`KEY_CONTEXT`] — a canvas that never takes focus has
//! every one of its bindings silently dead, which is what Phase 2's `Esc` and
//! space-to-pan turned out to be. This view focuses on mount and refocuses on
//! every press.
//!
//! # Where an edit goes
//!
//! Nothing here changes the document. The view holds a
//! [`FlowEditor`] rather than a [`GraphWorld`] and there is **no
//! `world_mut`**;
//! every gesture that means an edit goes through
//! [`apply_gesture`](crate::commands::gesture::apply_gesture),
//! which turns §25's effects into §30's commands. `commands::editor`'s module
//! doc says why that is enforced by ownership rather than by convention, and
//! `commands::gesture`'s says why the mapping is not in this file.
//!
//! Two effects stay here because they are not the document's: `PanBy` moves the
//! camera, and `CommitBoxSelect` needs the spatial broad phase to say what its
//! rectangle contains.

use std::cell::Cell;
use std::sync::{Arc, OnceLock};

use dodo_i18n::{flow, t};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState, Textarea, TextareaState},
    notification::Notification,
    slider::{SliderEvent, SliderState},
};
use gpui_kit::{
    App, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable, FontWeight, Hitbox,
    HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathPromptOptions, PinchEvent,
    Pixels, Point, Render, ScrollEvent, ScrollHandle, SharedString, Styled, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::{AppContext as _, Div};

use crate::{
    budgets::RenderBudgets,
    commands::{FlowEditor, gesture},
    geometry::{Attachment, EdgeRoute, Rect, RouteOptions, Vec2, Viewport, route},
    instrument::{Instruments, Probe},
    interaction::{
        BoxSelection, CanvasTool, InputModifiers, InteractionEffect, InteractionEvent,
        InteractionMachine, PointerButton, TextTarget, resize_keeps_aspect,
    },
    models::{
        BoardId, Color, EdgeIndex, EdgeRouting, ElementKind, FlowDocument, FlowWorkbook,
        FontFamily, ImageFormat, ImageResource, NodeIndex, RenderQuality, RenderStyle, SketchStyle,
        TextAlign, VerticalAlign,
    },
    properties::{ArrowKind, Availability, ControlState, SelectionKind},
    render::{
        GridInk, GridLevel, GridLimits, GridSettings, PaintPlan, PaintStats, SceneInk,
        SceneOptions, SceneStats, WindowPainter,
        cache::{CacheStats, GeometryCache},
        edges,
        lod::LodPlan,
        painter::{self, BuiltPath, FontSet, PictureElement, TextCache, from_hsla, to_hsla},
        plan::{PathPrimitive, QuadPrimitive, TextPrimitive},
        registry::NodeRendererRegistry,
        scene,
        scene::GRAPH_NODE_RADIUS,
        shapes,
        snapshot::{RenderSnapshot, SnapshotCounts},
    },
    runtime::{
        BoxQuery, ConnectorSnap, EdgeEnd, GraphWorld, HitTolerance, PointerTarget, SelectionSet,
    },
    services::document_store::{DiskDocumentStore, DocumentStore},
    spatial::{SpatialIndex, SyncReport, VisibleSet},
    views::{
        images::{self, ImageCache},
        keymap::{
            CommitText, Delete, Group, InsertImage, Redo, SelectTool, ToggleToolLock, Undo, Ungroup,
        },
        nodes, palette, properties,
    },
};

/// **One image file, read** — the whole of what happens off the UI thread when
/// a picker returns.
///
/// `None` covers an extension dodo has no decoder for and a file that cannot be
/// read, and the two are deliberately one answer: they mean the same thing to a
/// user, and the caller says it once.
///
/// The *dimensions* are not here, and that is the interesting half. They are the
/// decoder's answer and the decoder is `gpui`'s — reachable only with an `App`,
/// which a background task does not have. **No new package was worth the
/// difference**: `image` is already in the graph under `gpui`, but naming it
/// here would be a new direct edge in `Cargo.lock` and a line in
/// `THIRD-PARTY-NOTICES.md` to save one decode per inserted picture, on a path
/// that has just waited for a human to click through a file dialog. So the
/// insert decodes once on the UI thread, reads the size off the result, and
/// primes [`ImageCache`] with it so the next frame does not decode it again.
fn read_image_bytes(path: &std::path::Path) -> Option<(ImageFormat, Vec<u8>)> {
    let format = path
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(ImageFormat::of_extension)?;

    Some((format, std::fs::read(path).ok()?))
}

/// The key-binding context the canvas establishes on its root, so canvas
/// bindings fire only while it holds focus and never leak into another tool —
/// the same scoping every other dodo tool uses.
///
/// **The scoping has a precondition that is easy to miss and silent when it is
/// missed**: GPUI dispatches a key event down the *focus* path, and
/// `Window::dispatch_key_event` falls back to the dispatch tree's **root node**
/// when nothing is focused. A canvas that never takes focus therefore has its
/// context, its key handlers and its actions outside the path entirely — every
/// binding is dead and nothing says so. [`FlowView::new`] focuses on mount and
/// the mouse-down handler refocuses, which is what makes this constant mean
/// anything.
///
/// dodo's `gpui-component-recipes` skill already states this — *"with nothing
/// focused, the dispatch path is the window root alone"* — and says to focus in
/// the constructor. This canvas did not, from Phase 2 until Phase 7 needed a
/// binding that anybody would notice was missing. The lesson is about the
/// failure mode rather than the fact: a dead binding produces no error, no
/// warning and no wrong behaviour, only an absence, so it survives every review
/// that is not specifically looking for it.
pub const KEY_CONTEXT: &str = "FlowCanvas";

/// **The context every text field the canvas opens establishes over itself**,
/// and the reason [`BINDING_SCOPE`] is a predicate rather than
/// [`KEY_CONTEXT`] alone.
///
/// §45's tool letters are bare characters — `r`, `o`, `t`, `a`, `l`, `n`, `d`,
/// `v`, `h`, plus `q` and `i` — and [`views::keymap`](crate::views::keymap)'s
/// doc already records that a binding with no context is treated as the
/// *deepest* match and would be swallowed before every text field in dodo. It
/// concluded that scoping them to the canvas meant "they reach nothing else",
/// **and that conclusion was wrong for the canvas's own fields**: §9's caret
/// and Phase 11's hex prompt are *descendants* of the root that carries
/// `FlowCanvas`, so `FlowCanvas` is on the dispatch path while one of them has
/// the focus. GPUI matches a binding against the whole context stack, and
/// `gpui-component`'s `Input` context binds no bare letter — so the canvas's
/// binding was the only match, the keystroke was consumed as an action, and
/// every one of those actions calls `focus_handle.focus(…)` and takes the
/// caret's focus away for good.
///
/// The symptom is that text cannot be typed into a node, and it looks exactly
/// like a focus bug caused by repainting. It is not: the field is focused, it
/// stays focused across any number of repaints, and the *first bound letter* is
/// what ends it. A word made only of unbound letters — "bus", "sum" — types
/// perfectly.
pub const TYPING_CONTEXT: &str = "FlowTyping";

/// **The scope every canvas binding is registered under**: the canvas's own
/// context, and not while one of its text fields is being typed into.
///
/// Written out rather than assembled from the two constants above because
/// `KeyBinding::new` takes a parsed predicate and there is nothing to assemble
/// it with in a `const`; [`views::keymap`](crate::views::keymap)'s
/// `no_canvas_binding_survives_a_text_field_inside_the_canvas` is what holds
/// the three in step, by evaluating the real predicate against the real
/// context stacks through GPUI's own matcher.
pub const BINDING_SCOPE: &str = "FlowCanvas && !FlowTyping";

/// **The scope the one binding that belongs to the caret is registered
/// under** — a canvas text field, and specifically the widget inside it.
///
/// `FlowTyping` alone would be the obvious spelling and it does not work. GPUI
/// scores a binding by the *depth* at which its predicate matches the context
/// stack and gives the deepest match the keystroke;
/// [`TYPING_CONTEXT`] sits on the wrapper and `gpui-component`'s own `Input`
/// context sits one node below it, on the focused widget — which binds
/// `Cmd`/`Ctrl`+`Enter` itself, to insert a line break. A predicate naming the
/// wrapper alone therefore always loses to the widget.
///
/// Naming both makes the two match at the same depth, and GPUI breaks that tie
/// by **registration order, later wins**. `flow::init` runs after
/// `gpui_kit::component::init` for exactly this reason — `src/main.rs` says so, and
/// `settings`, `api_explorer` and `database` all depend on the same ordering.
/// `the_commit_keystroke_outranks_the_field_s_own_line_break` in
/// [`views::keymap`](crate::views::keymap) is that sentence driven through
/// GPUI's real matcher rather than asserted here.
pub const TYPING_BINDING_SCOPE: &str = "FlowTyping > Input";

/// The key that turns a left-drag into a pan, alongside the middle button.
///
/// §26 asks for configurable bindings rather than hard-coded platform keys, and
/// this is not that yet — it is one named constant in the one place that reads
/// it, which is the shape a binding table replaces without touching the state
/// machine.
const PAN_KEY: &str = "space";

/// How many screen pixels one line of wheel scroll moves the view.
///
/// A wheel reports `ScrollDelta::Lines` and a trackpad reports
/// `ScrollDelta::Pixels`; `ScrollDelta::pixel_delta` normalises them against a
/// line height, and this is the line height the canvas uses. It is not a text
/// line height — nothing here has text — so it is stated rather than borrowed
/// from a font.
const SCROLL_LINE_HEIGHT: f32 = 20.0;

/// The zoom a pinch of `delta` applies: `1 + delta`.
///
/// macOS's `NSEvent.magnification` is already a *relative* factor — 0.1 means
/// ten per cent bigger — so this is the identity, written out because the fact
/// is not obvious and the alternative reading (an absolute scale) silently
/// inverts the gesture.
fn pinch_factor(delta: f32) -> f32 {
    (1.0 + delta).clamp(0.1, 10.0)
}

/// Wheel-notch zoom, for a mouse with no pinch gesture. Cmd or Ctrl plus the
/// wheel, which is what every other canvas application binds.
fn wheel_zoom_factor(vertical_pixels: f32) -> f32 {
    Viewport::ZOOM_STEP.powf(vertical_pixels / SCROLL_LINE_HEIGHT)
}

fn tracing_input() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("DODO_FLOW_TRACE_INPUT").is_some())
}

/// Whether to print one line after the first painted frame.
///
/// Here rather than in the launcher for one reason: everything worth reporting
/// — the LOD rung, the element count, the cache — only exists **after** a frame
/// has been extracted *and* painted, and a wrapper view's `render` runs before
/// its child's. A launcher can only see those numbers on the second frame, and
/// a window nobody is looking at may never produce one.
fn reporting() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("DODO_FLOW_REPORT").is_some())
}

/// The width the connection preview is drawn at, in screen pixels.
const PREVIEW_WIDTH: f32 = 1.5;

/// Endpoint snapping distance in screen pixels.
const CONNECTOR_SNAP_PIXELS: f32 = 12.0;

/// **The margin `gpui-component`'s `Input` wraps inside but does not align
/// inside**, in screen pixels.
///
/// `RIGHT_MARGIN` in the pinned checkout's `crates/ui/src/input/element.rs`.
/// A soft-wrapped multi-line field breaks its lines at `bounds.width -
/// RIGHT_MARGIN` and then *aligns* them within the full `bounds.width` — two
/// different numbers, and the caret needs both to be the label's box. It is
/// recorded here rather than worked around because the difference is a
/// constant: [`editor_band`] hands the field a box this much wider than the
/// label's, placed so the two agree on the wrap width **and** on where a
/// left-, centre- or right-aligned run starts.
///
/// A private constant of a vendored crate, so it is a fact about the pinned
/// revision rather than an API. `the_editor_wraps_and_aligns_on_the_label_s_box`
/// is what fails if a `cargo update` moves it.
const EDITOR_WRAP_MARGIN_PIXELS: f32 = 10.0;

/// The most rows §9's caret grows to before it starts scrolling instead.
///
/// `gpui-component`'s auto-grow mode needs an upper bound and this is it. Far
/// past any label anybody types into a diagram, and the behaviour past it is a
/// scrolling field rather than a broken one.
const EDITOR_MAX_ROWS: usize = 64;

/// The Flow Canvas.
pub struct FlowView {
    /// **The world, and the only door to it** (§30). Held as a
    /// [`FlowEditor`] rather than as a [`GraphWorld`] on purpose: this view is
    /// where every gesture lands, so it is where a mutation that bypasses the
    /// undo history would be written, and an editor lends no `&mut` to the
    /// world it owns. `commands::editor`'s module doc has the whole argument.
    editor: FlowEditor,
    /// Serialized boards; only `editor` is a live runtime, for the active board.
    workbook: FlowWorkbook,
    active_editor_revision: u64,
    active_viewport: Viewport,
    viewport: Viewport,
    budgets: RenderBudgets,
    focus_handle: FocusHandle,

    grid: GridSettings,
    grid_limits: GridLimits,
    interaction: InteractionMachine,

    /// §21's index over the world, and the visible set it answers into. Both
    /// are fields rather than locals so a pan reuses their buffers (§40 rule
    /// 14) — the visible set is refilled sixty times a second during a drag.
    spatial: SpatialIndex,
    visible: VisibleSet,
    last_sync: SyncReport,
    last_scene: SceneStats,

    /// Broad-phase scratch for a committed rubber band. Kept for the same
    /// reason, and cleared rather than reallocated.
    node_candidates: Vec<NodeIndex>,
    edge_candidates: Vec<EdgeIndex>,

    /// §39's probes. Off unless `DODO_FLOW_INSTRUMENT` is set; see
    /// [`crate::instrument`] for what that costs.
    instruments: Instruments,

    /// §24's extraction, and the two caches it feeds. All three are fields
    /// rather than locals for the same reason the plan is: a pan refills them
    /// and must not reallocate them.
    snapshot: RenderSnapshot,
    geometry_cache: GeometryCache<BuiltPath>,
    text_cache: TextCache,
    /// **§10's decoded pictures**, byte-bounded and keyed by handle — one entry
    /// per distinct picture, never per element. See [`views::images`](crate::views::images).
    image_cache: ImageCache,
    /// §43's registry. Held here so a launcher or an embedding app can register
    /// its own node kinds against a mounted canvas.
    registry: NodeRendererRegistry,

    /// The node the pointer is over, or `None`. §44's other half: a hovered
    /// node gets controls, and nothing else does.
    hovered: Option<NodeIndex>,

    /// The pane's size as of the last paint.
    ///
    /// **`render` runs before layout**, so this is the only size it can extract
    /// a snapshot against. It is exact on every frame but the first and on a
    /// resize, and `paint` requests one animation frame when it changes — see
    /// `FlowView::paint`.
    pane: Vec2,

    /// Whether the camera zoomed since the last frame. The geometry cache needs
    /// it to tell a live pinch (scale the cached tessellation, stay responsive)
    /// from a settled camera (re-tessellate, be correct) — see
    /// [`crate::render::cache`].
    zooming: bool,
    /// The status bar's element count, stamped with the editor revision it was
    /// counted at. Counting walks every slot, so it is redone only when the
    /// document changes rather than on every shell repaint — the root
    /// `AGENTS.md`'s cheap-`render` contract. A `Cell` because the shell reads
    /// it through `&self`.
    element_count: Cell<Option<(u64, usize)>>,
    /// Whether [`reporting`]'s one-shot line has been printed.
    reported: bool,

    /// The text colour the text cache was filled at. A shaped line bakes its
    /// colour at shape time, and dodo applies a theme change live, so a changed
    /// ink is a cache that has to go.
    text_ink: Option<Color>,

    /// §9's three faces, and the theme's two font names they were resolved
    /// from. Recomputed only when those names change — see
    /// [`FlowView::sync_fonts`], which walks every installed font.
    fonts: Option<painter::FontSet>,
    font_names: Option<(SharedString, SharedString)>,

    /// **The text editor, when a caret is out** (§9).
    ///
    /// `None` most of the time, and that is the whole footprint text editing
    /// has on an idle canvas: one `Option` and no element. What is being edited
    /// is [`InteractionMachine`]'s — see
    /// [`InteractionState::EditingText`](crate::interaction::InteractionState::EditingText)
    /// — so this holds only the widget collecting the characters, which is the
    /// half that needs a `Window` to exist.
    editing: Option<TextEditor>,

    /// Reused across frames. See the module doc: a pan must not allocate.
    plan: PaintPlan,
    last_paint: PaintStats,
    last_grid: GridLevel,
    /// Paths the black-window guard had to drop last frame. Non-zero means
    /// culling is not doing its job; Phase 4's harness asserts on it.
    dropped_paths: u32,

    /// Whether [`PAN_KEY`] is held. The one piece of keyboard state the
    /// interaction machine needs and cannot see for itself.
    pan_key_held: bool,

    /// Routes rebuilt on the last frame. Zero on an idle frame and on a pure
    /// pan; equal to the dragged node's degree while a node is being dragged.
    /// The §19 number, observable from outside for a benchmark or a test.
    rebuilt_routes: u32,

    /// The connection preview's route, kept so that dragging one out rebuilds
    /// into the same buffers instead of allocating per mouse move (§40 rule 14).
    preview_route: EdgeRoute,

    // ---- Phase 11's property panel ------------------------------------
    /// The property panel's persistent scroll position and scrollbar state.
    panel_scroll: ScrollHandle,

    /// The opacity slider's own state, which is `gpui-component`'s and needs a
    /// window to exist. Built once and reused: a slider rebuilt per frame would
    /// lose the drag the moment anything else repainted.
    opacity: Entity<SliderState>,

    /// The percent the slider was last *told*. **The panel is a view of the
    /// document, and the slider is a widget with state of its own**, so
    /// something has to push one into the other; this is what keeps that from
    /// happening every frame. `set_value` notifies, and a notify per frame is a
    /// repaint loop.
    opacity_shown: Option<u8>,

    /// Whether the slider is mid-drag, so the gesture is opened once on the
    /// first tick and closed on the release rather than per tick.
    opacity_dragging: bool,

    /// The panel's single-line editor, when one is open — the hex field behind
    /// the current-colour swatch, or the Link action's. One `Option` for both,
    /// because they can never be open at once.
    prompt: Option<PanelPrompt>,
    renaming_board: Option<BoardRename>,

    // ---- Phase 8's app persistence ------------------------------------
    document_store: Option<Arc<dyn DocumentStore>>,
    storage_ready: bool,
    workbook_revision: u64,
    saved_revision: u64,
    saving_revision: Option<u64>,
}

/// The panel's open text field.
struct PanelPrompt {
    kind: properties::PromptKind,
    input: Entity<InputState>,
}

struct BoardRename {
    id: BoardId,
    input: Entity<InputState>,
}

impl FlowView {
    /// The app-facing canvas: loads and saves `flow.json` beneath dodo's data
    /// directory. Disk work always runs on the background executor.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> FlowView {
        Self::with_store(window, cx, Some(Arc::new(DiskDocumentStore::new())))
    }

    /// A canvas with no app persistence, for the standalone benchmark/demo
    /// launcher that installs its own document.
    pub fn new_unpersisted(window: &mut Window, cx: &mut Context<Self>) -> FlowView {
        Self::with_store(window, cx, None)
    }

    fn with_store(
        window: &mut Window,
        cx: &mut Context<Self>,
        document_store: Option<Arc<dyn DocumentStore>>,
    ) -> FlowView {
        // Resolved once, here, rather than read per frame: it is a compile-time
        // property of the build. Held on the view rather than reached for
        // globally so a benchmark or a test can mount a view against another
        // platform's budgets.
        let budgets = crate::budgets::current();

        // **Focused on mount, and refocused on every press** — see
        // `KEY_CONTEXT`. Without a focus the canvas's key context is not on
        // GPUI's dispatch path at all, and every binding scoped to it is dead.
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut view = FlowView {
            editor: FlowEditor::new(),
            workbook: FlowWorkbook::new(),
            active_editor_revision: 0,
            active_viewport: Viewport::default(),
            viewport: Viewport::default(),
            grid: GridSettings::default(),
            grid_limits: GridLimits::from_budgets(&budgets),
            budgets,
            focus_handle,
            interaction: InteractionMachine::new(),
            spatial: SpatialIndex::new(crate::spatial::DEFAULT_CELL_SIZE),
            visible: VisibleSet::new(),
            last_sync: SyncReport::default(),
            last_scene: SceneStats::default(),
            node_candidates: Vec::new(),
            edge_candidates: Vec::new(),
            instruments: Instruments::from_env(),
            snapshot: RenderSnapshot::new(),
            geometry_cache: GeometryCache::new(&budgets),
            text_cache: TextCache::new(&budgets),
            image_cache: ImageCache::new(),
            registry: NodeRendererRegistry::with_generic_kinds(),
            hovered: None,
            pane: Vec2::ZERO,
            zooming: false,
            element_count: Cell::new(None),
            reported: false,
            text_ink: None,
            fonts: None,
            font_names: None,
            editing: None,
            plan: PaintPlan::new(),
            last_paint: PaintStats::default(),
            last_grid: GridLevel::empty(),
            dropped_paths: 0,
            pan_key_held: false,
            rebuilt_routes: 0,
            preview_route: EdgeRoute::default(),
            panel_scroll: ScrollHandle::default(),
            opacity: cx.new(|_| {
                SliderState::new()
                    .min(0.0)
                    .max(100.0)
                    .step(1.0)
                    .default_value(100.0)
            }),
            opacity_shown: None,
            opacity_dragging: false,
            prompt: None,
            renaming_board: None,
            storage_ready: document_store.is_none(),
            document_store,
            workbook_revision: 0,
            saved_revision: 0,
            saving_revision: None,
        };

        // **The slider drives the document, and it is the one control that
        // emits sixty events for one gesture.** `Change` opens the gesture on
        // its first tick and `Release` closes it, so the whole drag is one undo
        // step — and `EditCommand::supersedes` keeps it at one history entry
        // rather than sixty. See `commands::edit`.
        cx.subscribe_in(
            &view.opacity,
            window,
            |this: &mut FlowView, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    if !this.opacity_dragging {
                        this.opacity_dragging = true;
                        this.editor.begin_gesture();
                    }
                    let percent = value.start().clamp(0.0, 100.0).round() as u8;
                    this.opacity_shown = Some(percent);
                    this.apply_panel_change(properties::Change::Opacity(percent), window, cx);
                }
                SliderEvent::Release(_) => {
                    if this.opacity_dragging {
                        this.opacity_dragging = false;
                        this.editor.end_gesture();
                    }
                }
            },
        )
        .detach();

        view.load_persisted_document(window, cx);
        view
    }

    fn load_persisted_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.document_store.clone() else {
            return;
        };

        cx.spawn_in(window, async move |view, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { store.load() })
                .await;

            let _ = view.update_in(cx, |this, window, cx| match loaded {
                Ok(workbook) if this.editor.revision() == 0 => {
                    this.set_workbook(workbook);
                    this.saved_revision = this.workbook_revision;
                    this.storage_ready = true;
                    cx.notify();
                }
                Ok(_) => {
                    // Do not replace edits made while a large saved document
                    // was loading, and do not overwrite that saved document
                    // with a canvas that never adopted it.
                    this.storage_ready = false;
                    window.push_notification(
                        Notification::error(t(flow::Text::StorageLoadConflict, cx)),
                        cx,
                    );
                }
                Err(error) => {
                    // A corrupt/future document remains untouched. Saving is
                    // disabled for this view so the first edit cannot replace
                    // it with an empty canvas.
                    this.storage_ready = false;
                    window.push_notification(
                        Notification::error(t(flow::Text::StorageProblem(error.to_string()), cx)),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Starts at most one workbook write. The active document is copied only
    /// after its editor changed; inactive boards are already serializable data.
    fn persist_if_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_active_board_if_changed();
        let revision = self.workbook_revision;
        if !self.storage_ready || revision == self.saved_revision || self.saving_revision.is_some()
        {
            return;
        }
        let Some(store) = self.document_store.clone() else {
            return;
        };

        let workbook = self.workbook.clone();
        self.saving_revision = Some(revision);
        cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store.persist(&workbook) })
                .await;

            let _ = view.update_in(cx, |this, window, cx| {
                if this.saving_revision == Some(revision) {
                    this.saving_revision = None;
                }
                match result {
                    Ok(()) => {
                        this.saved_revision = revision;
                        cx.notify();
                    }
                    Err(error) => {
                        this.storage_ready = false;
                        window.push_notification(
                            Notification::error(t(
                                flow::Text::StorageProblem(error.to_string()),
                                cx,
                            )),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }

    /// The runtime graph — the stores, the adjacency index and the dirty state.
    pub fn world(&self) -> &GraphWorld {
        self.editor.world()
    }

    /// The editor: the world plus §30's history, and every door that may change
    /// the document.
    ///
    /// **There is deliberately no `world_mut`.** It existed until Phase 7 and it
    /// was the bypass — a caller holding `&mut GraphWorld` moves a node without
    /// the history hearing, and the corruption surfaces three undos later with
    /// nothing to trace it to. Everything that went through it goes through
    /// [`FlowEditor::apply`] or one of the editor's named non-recording doors.
    pub fn editor(&self) -> &FlowEditor {
        &self.editor
    }

    pub fn editor_mut(&mut self) -> &mut FlowEditor {
        &mut self.editor
    }

    /// The active world written back out as a document. Allocates; for a save
    /// or a test, never for a frame.
    pub fn to_document(&self) -> FlowDocument {
        self.editor.world().to_document()
    }

    pub fn workbook(&self) -> &FlowWorkbook {
        &self.workbook
    }

    fn save_active_board_if_changed(&mut self) {
        let document_changed = self.editor.revision() != self.active_editor_revision;
        let viewport_changed = self.viewport != self.active_viewport;
        if !document_changed && !viewport_changed {
            return;
        }
        if document_changed {
            self.workbook
                .save_active_board(self.editor.to_document(), self.viewport);
            self.workbook_revision += 1;
        } else {
            self.workbook.active_board_mut().viewport = self.viewport;
        }
        self.active_editor_revision = self.editor.revision();
        self.active_viewport = self.viewport;
    }

    fn set_workbook(&mut self, workbook: FlowWorkbook) {
        self.workbook = workbook;
        let board = self.workbook.active_board().clone();
        self.load_board_document(board.document, board.viewport);
        self.workbook_revision = 0;
    }

    fn load_board_document(&mut self, document: FlowDocument, viewport: Viewport) {
        self.editor.load_document(document);
        self.editor.rebuild_all_geometry();
        self.rebuild_spatial_index();
        self.viewport = viewport;
        // The viewport *size* tracks the pane, never the board: a stored board
        // carries its camera (pan + zoom) but a freshly created board's default
        // viewport has zero size, and `sync_pane` only re-applies the pane when
        // it *changes* — which it has not, since only the viewport was replaced.
        // Leaving a zero size makes the visibility query return nothing, so no
        // node body is extracted while the selection box still draws from the
        // selection: the "drawn shape shows handles but no body" regression.
        self.viewport.set_size(self.pane);
        self.active_viewport = self.viewport;
        self.interaction = InteractionMachine::new();
        self.hovered = None;
        self.editing = None;
        self.prompt = None;
        self.active_editor_revision = self.editor.revision();
    }

    pub fn create_board(&mut self) {
        self.save_active_board_if_changed();
        self.workbook.create_board();
        let board = self.workbook.active_board().clone();
        self.load_board_document(board.document, board.viewport);
        self.workbook_revision += 1;
    }

    pub fn switch_board(&mut self, id: BoardId) -> bool {
        self.save_active_board_if_changed();
        if !self.workbook.select_board(id) {
            return false;
        }
        let board = self.workbook.active_board().clone();
        self.load_board_document(board.document, board.viewport);
        self.workbook_revision += 1;
        true
    }

    pub fn rename_board(&mut self, id: BoardId, name: String) -> bool {
        if self.workbook.rename_board(id, name) {
            self.workbook_revision += 1;
            return true;
        }
        false
    }

    pub fn delete_board(&mut self, id: BoardId) -> bool {
        self.save_active_board_if_changed();
        let was_active = self.workbook.active_board == id;
        if !self.workbook.delete_board(id) {
            return false;
        }
        if was_active {
            let board = self.workbook.active_board().clone();
            self.load_board_document(board.document, board.viewport);
        }
        self.workbook_revision += 1;
        true
    }

    fn begin_board_rename(&mut self, id: BoardId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.workbook.board(id) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(board.name.clone()));
        window.focus(&input.focus_handle(cx), cx);
        self.renaming_board = Some(BoardRename { id, input });
        cx.notify();
    }

    fn commit_board_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.renaming_board.take() else {
            return;
        };
        let name = rename.input.read(cx).value().trim().to_owned();
        if !name.is_empty() {
            self.rename_board(rename.id, name);
        }
        self.focus_handle.clone().focus(window, cx);
        cx.notify();
    }

    fn cancel_board_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming_board = None;
        self.focus_handle.clone().focus(window, cx);
        cx.notify();
    }

    /// Replaces the document, **rebuilding the runtime from it**.
    ///
    /// The viewport is left alone: opening a document does not move the camera,
    /// because session restore decides where the camera was and it is not this
    /// method's business.
    ///
    /// Anything the document held that the runtime could not represent comes
    /// back in the [`LoadReport`](crate::runtime::LoadReport) — a dangling edge
    /// is a fact about the file, and swallowing it here would be the loader
    /// deciding on the caller's behalf.
    /// **The undo history goes with it.** A stored delta names runtime indices,
    /// and every index means something else in a different document.
    pub fn set_document(&mut self, document: FlowDocument) -> crate::runtime::LoadReport {
        let report = self.editor.load_document(document.clone());
        self.editor.rebuild_all_geometry();
        self.rebuild_spatial_index();
        self.workbook.save_active_board(document, self.viewport);
        self.active_editor_revision = self.editor.revision();
        self.active_viewport = self.viewport;
        self.workbook_revision += 1;
        report
    }

    /// Rebuilds the spatial index from the whole world, and spends the dirty
    /// queues the build filled.
    ///
    /// Document-proportional, so it belongs to loading rather than to a frame;
    /// [`SpatialIndex::sync`] is the per-frame call. Public because a caller
    /// that has replaced the world wholesale — a launcher building a scene, a
    /// benchmark — has to say so.
    pub fn rebuild_spatial_index(&mut self) {
        self.spatial = SpatialIndex::for_world(self.editor.world());
        self.editor.clear_spatial_updates();
        // Every cached tessellation and every shaped line is filed under a
        // runtime index, and a rebuilt world means those indices point at
        // something else. Keeping them would paint one document's geometry for
        // another's.
        self.geometry_cache.clear();
        self.text_cache.clear();
        self.snapshot.reset();
    }

    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    pub fn viewport_mut(&mut self) -> &mut Viewport {
        &mut self.viewport
    }

    /// The render ceilings this build is working under. See [`crate::budgets`];
    /// every painter asks this rather than naming a number.
    pub fn budgets(&self) -> &RenderBudgets {
        &self.budgets
    }

    pub fn grid_settings(&self) -> &GridSettings {
        &self.grid
    }

    pub fn set_grid_settings(&mut self, settings: GridSettings) {
        self.grid = settings;
    }

    pub fn interaction(&self) -> &InteractionMachine {
        &self.interaction
    }

    /// **What the last frame actually painted.** The accounting hook Phase 4's
    /// benchmark harness asserts against; see [`crate::render::plan`] for why
    /// the vertex count is a correctness signal rather than a statistic.
    pub fn last_paint_stats(&self) -> PaintStats {
        self.last_paint
    }

    /// What the grid chose last frame — its level, spacing and cost.
    pub fn last_grid_level(&self) -> GridLevel {
        self.last_grid
    }

    /// Paths dropped by the black-window guard last frame. Always zero in a
    /// healthy scene.
    pub fn dropped_paths(&self) -> u32 {
        self.dropped_paths
    }

    /// **Edge routes rebuilt on the last frame** — §19's number, from outside.
    ///
    /// Zero on an idle frame and on a pure pan; while a node is dragged it is
    /// that node's degree, and nothing else. `runtime::world`'s property test
    /// asserts the rule; this is how the launcher shows it happening.
    pub fn rebuilt_routes(&self) -> u32 {
        self.rebuilt_routes
    }

    /// **What is selected** (§28), as compact runtime ids.
    pub fn selection(&self) -> &SelectionSet {
        self.editor.world().selection()
    }

    /// The spatial index over the world.
    pub fn spatial(&self) -> &SpatialIndex {
        &self.spatial
    }

    /// **What the viewport could see on the last frame** — §16's number, from
    /// outside. A 100,000-node document must make this tens, not thousands.
    pub fn visible(&self) -> &VisibleSet {
        &self.visible
    }

    /// What the last frame's extraction produced.
    pub fn last_scene(&self) -> SceneStats {
        self.last_scene
    }

    /// **§24's snapshot from the last frame** — what the canvas and the element
    /// tree were both drawn from.
    pub fn snapshot(&self) -> &RenderSnapshot {
        &self.snapshot
    }

    /// What the last frame's snapshot decided, in counts. `rich_nodes` is §16's
    /// number.
    pub fn snapshot_counts(&self) -> SnapshotCounts {
        self.snapshot.counts()
    }

    /// **Every GPUI element the last frame created** (§16). Tens on any
    /// document, however large.
    pub fn element_count(&self) -> u32 {
        self.snapshot.element_count()
    }

    /// The LOD rung the last frame ran at (§15), or `None` before the first.
    pub fn last_lod(&self) -> Option<LodPlan> {
        self.snapshot.lod()
    }

    /// **§23's cache, from the last frame.** `hit_rate` is ~1.0 during a pure
    /// pan and `translated` is what it did about it.
    pub fn geometry_cache_stats(&self) -> CacheStats {
        self.geometry_cache.frame_stats()
    }

    /// The bytes the geometry cache is holding. Never above
    /// [`RenderBudgets::geometry_cache_max_bytes`].
    pub fn geometry_cache_bytes(&self) -> usize {
        self.geometry_cache.bytes()
    }

    /// The engine's own shaped-line cache (§9).
    pub fn text_cache_stats(&self) -> CacheStats {
        self.text_cache.stats()
    }

    /// §43's registry, so a launcher can register node kinds against a mounted
    /// canvas.
    pub fn registry_mut(&mut self) -> &mut NodeRendererRegistry {
        &mut self.registry
    }

    /// The node under the pointer, or `None`.
    pub fn hovered(&self) -> Option<NodeIndex> {
        self.hovered
    }

    /// What the last frame's spatial sync had to do. `nodes_moved` is zero for
    /// a pure pan and small for a drag; see [`SyncReport`].
    pub fn last_sync(&self) -> SyncReport {
        self.last_sync
    }

    /// §39's probes. Off unless `DODO_FLOW_INSTRUMENT` is set.
    pub fn instruments(&self) -> &Instruments {
        &self.instruments
    }

    pub fn instruments_mut(&mut self) -> &mut Instruments {
        &mut self.instruments
    }

    /// §13's render style. **A renderer strategy, not document geometry.**
    pub fn render_style(&self) -> RenderStyle {
        self.editor.world().settings().render_style
    }

    /// **Switches between clean and hand-drawn** (§13).
    ///
    /// One field and a repaint. Nothing is recreated, nothing is marked dirty,
    /// no route is rebuilt and no element is touched — which is what makes this
    /// a rendering strategy rather than a second document, and it is asserted
    /// by `runtime::world`'s
    /// `switching_render_style_touches_no_element`. The geometry cache keeps
    /// both hands' entries apart by key ([`GeometryKey::sketch`](crate::render::cache::GeometryKey::sketch)),
    /// so switching back finds the old tessellations still warm.
    ///
    /// **Cheap to draw is not the same as free to change.** It is still an
    /// edit — the style is the author's choice and it is saved with the
    /// document — so it travels
    /// [`FlowEditor::set_render_style`](crate::commands::FlowEditor::set_render_style)
    /// and lands on the undo stack like every other change to the document.
    pub fn set_render_style(&mut self, style: RenderStyle, cx: &mut Context<Self>) {
        if self.editor.set_render_style(style) {
            cx.notify();
        }
    }

    pub fn toggle_render_style(&mut self, cx: &mut Context<Self>) {
        let next = match self.render_style() {
            RenderStyle::Clean => RenderStyle::Sketch,
            RenderStyle::Sketch => RenderStyle::Clean,
        };
        self.set_render_style(next, cx);
    }

    /// **§45's active tool**: what the next press on the canvas means.
    pub fn tool(&self) -> CanvasTool {
        self.interaction.tool()
    }

    /// **Picks up a tool.** The palette's click handler and the key bindings
    /// both land here.
    ///
    /// It goes through the interaction machine as an event rather than setting
    /// a field, because §45's rule is that tool activation *is* an interaction
    /// state change — and because the machine is then the only thing that knows
    /// which tool is active, so there is no second copy to drift.
    ///
    /// A tool change while a gesture is in progress is refused by the machine;
    /// see [`InteractionEvent::SelectTool`]. `Esc` is the way out, and
    /// [`FlowView::on_key_down`] sends the cancel first for exactly that
    /// reason.
    pub fn set_tool(&mut self, tool: CanvasTool, window: &mut Window, cx: &mut Context<Self>) {
        // The palette is a sibling element, so clicking it moves the focus off
        // the canvas and every binding scoped to `KEY_CONTEXT` would go dead
        // until the next press on the canvas itself — the exact failure Phase 7
        // found, arriving through a control this phase added. Taking the focus
        // back here is the whole fix.
        self.focus_handle.clone().focus(window, cx);

        let effect = self.interaction.handle(InteractionEvent::SelectTool(tool));
        if effect.needs_repaint() {
            cx.notify();
        }
    }

    /// **§45's tool lock**: whether finishing a drawing keeps the tool.
    pub fn tool_locked(&self) -> bool {
        self.interaction.tool_locked()
    }

    /// Switches the lock. The tool palette toggle and the `q` binding both land
    /// here, for the same reason [`FlowView::set_tool`] exists: one door, and
    /// the interaction machine is the only place the answer is kept.
    pub fn set_tool_locked(&mut self, locked: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The palette is a sibling element; clicking it moves the focus off the
        // canvas and every binding scoped to `KEY_CONTEXT` goes dead until the
        // next press on the canvas itself. See `set_tool`.
        self.focus_handle.clone().focus(window, cx);

        let effect = self
            .interaction
            .handle(InteractionEvent::SetToolLock(locked));
        if effect.needs_repaint() {
            cx.notify();
        }
    }

    /// **Removes whatever is selected**, through §30's one applier.
    ///
    /// Both delete keys and the tool palette's Delete action come here, and there is
    /// nothing between this and [`FlowEditor::delete_selection`] but the focus
    /// and the repaint — which is the whole point of the phase's state model.
    /// A view that assembled the command would be a second removal path, and
    /// the first thing to drift from it would be the incident-edge cascade.
    pub fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.clone().focus(window, cx);

        if self.editor.delete_selection() {
            // A deleted node may have been the hovered one, and §44's controls
            // are drawn from that field rather than from the snapshot. Left
            // set, they would hang over a node that is no longer there until
            // the pointer moved.
            self.hovered = None;
            cx.notify();
        }
    }

    /// Whether the tool palette's Delete action would do anything — §28's selection,
    /// asked as the question the button needs.
    pub fn can_delete(&self) -> bool {
        !self.editor.world().selection().is_empty()
    }

    /// The hand [`RenderStyle::Sketch`] draws with (§13).
    pub fn sketch_style(&self) -> SketchStyle {
        self.editor.world().settings().sketch
    }

    /// Changes the hand. A different style is a different cache key, so the
    /// visible set re-tessellates once and then stays cached.
    pub fn set_sketch_style(&mut self, style: SketchStyle, cx: &mut Context<Self>) {
        if self.editor.world().settings().sketch == style {
            return;
        }
        self.editor.set_sketch_style(style);
        cx.notify();
    }

    /// What the palette needs to know about the canvas.
    ///
    /// Three cheap reads, assembled here rather than in `render`'s `div` chain
    /// so the palette's inputs are one named thing — and so a fourth (Phase
    /// 11's) is added in one place.
    /// **What the property panel draws, this frame.**
    ///
    /// `None` when nothing is selected, which is the honest answer: an empty
    /// panel is a card of section labels over nothing.
    ///
    /// The whole of "which sections?" is [`crate::properties::sections_for`]'s
    /// and is asserted with no window; what this method does is read the
    /// selection's kinds and its *first* element's style. First rather than a
    /// merge, and that is a decision worth naming: a mixed selection with two
    /// different stroke colours has no honest single answer, so the panel shows
    /// the leading element's and a press writes to all of them. Excalidraw does
    /// the same, and the alternative — a tri-state on every control — is a lot
    /// of machinery for a case that resolves itself the moment anybody presses
    /// anything.
    fn panel_state(&self) -> Option<properties::PanelState> {
        let world = self.editor.world();
        let selection = world.selection();
        let (nodes, edges) = (selection.nodes(), selection.edges());
        if nodes.is_empty() && edges.is_empty() {
            return None;
        }

        let items = crate::properties::selection_items(world);
        let align_count = self.editor.alignment_subject_count();
        let mut sections = crate::properties::sections_for(&items);
        if align_count < 2 {
            sections.retain(|section| *section != crate::properties::PanelSection::Align);
        }
        if sections.is_empty() {
            return None;
        }

        // The Actions row's list is the *leading* kind's, which is the same
        // rule every other control on a mixed selection follows — see
        // `crate::properties`' decision 3. A selection holding an image and a
        // shape has no Crop, because `sections_for` intersects and the two
        // kinds' action lists differ.
        let leading_kind = items
            .first()
            .map(|item| item.kind)
            .unwrap_or(SelectionKind::Node);
        let grouped = selection
            .single_node()
            .is_some_and(|node| matches!(world.nodes().kind(node), ElementKind::Group));
        let actions = crate::properties::ElementAction::for_selection(
            leading_kind,
            selection.len() >= 2,
            grouped,
        );

        let style = nodes
            .iter()
            .find(|&&node| world.node_is_live(node))
            .and_then(|&node| {
                if matches!(world.nodes().kind(node), ElementKind::Group) {
                    world
                        .descendants(node)
                        .into_iter()
                        .find(|child| !matches!(world.nodes().kind(*child), ElementKind::Group))
                        .map(|child| world.nodes().style(child))
                } else {
                    Some(world.nodes().style(node))
                }
            })
            .or_else(|| {
                edges
                    .iter()
                    .find(|&&edge| world.edge_is_live(edge))
                    .map(|&edge| world.edges().style(edge))
            })?;

        let arrow = edges
            .iter()
            .find(|&&edge| world.edge_is_live(edge))
            .map(|&edge| ArrowKind::of(world.edges().routing(edge)))
            .unwrap_or_default();

        // The title names a lone labelled element, else says how many there are.
        let detail = match (selection.len(), nodes.first(), edges.first()) {
            (1, Some(&node), _) => world
                .nodes()
                .cold(node)
                .label
                .as_ref()
                .map(|it| it.to_string()),
            (1, None, Some(&edge)) => world.edges().label(edge).map(|it| it.to_string()),
            (count, ..) => Some(count.to_string()),
        }
        .filter(|detail| !detail.trim().is_empty());

        Some(properties::PanelState {
            detail,
            sections,
            controls: ControlState::of(style),
            arrow,
            sloppiness: Availability::of_sloppiness(
                world.settings().render_style == RenderStyle::Sketch,
            ),
            has_link: self.editor.selection_link().is_some(),
            crop: self.editor.selection_crop(),
            actions,
            align_count,
        })
    }

    /// **One press on the property panel, as an edit.**
    ///
    /// Every button on every row lands here, which is the point: a control that
    /// was drawn and never wired is a missing `match` arm below rather than a
    /// button that quietly does nothing — the failure Phase 7.5 recorded and
    /// this phase has forty more chances to repeat.
    ///
    /// Every style row goes through
    /// [`FlowEditor::restyle_selection`](crate::commands::FlowEditor::restyle_selection),
    /// so it is undoable, it applies to the whole selection, and it is one
    /// press of undo. Nothing here reaches the world.
    pub fn apply_panel_change(
        &mut self,
        change: properties::Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = match &change {
            properties::Change::Arrow(kind) => self.editor.reroute_selection(kind.routing()),
            properties::Change::Layer(action) => self.editor.reorder_selection(*action),
            properties::Change::Arrange(alignment) => self.editor.align_selection(*alignment),
            properties::Change::Action(action) => match action {
                crate::properties::ElementAction::Duplicate => self.editor.duplicate_selection(),
                crate::properties::ElementAction::Delete => self.editor.delete_selection(),
                crate::properties::ElementAction::Group => self.editor.group_selection(),
                crate::properties::ElementAction::Ungroup => self.editor.ungroup_selection(),
                // **§10's crop, and the whole of it is one call.** What a press
                // means is decided per element by
                // `properties::crop_choice`, and a press when it would mean
                // nothing changes nothing — the button is drawn muted for
                // exactly that case, so this arm is also the answer if somebody
                // reaches it another way.
                crate::properties::ElementAction::Crop => self.editor.crop_selection(),
                _ => {
                    self.open_prompt(properties::PromptKind::Link, window, cx);
                    false
                }
            },
            properties::Change::Prompt(kind) => {
                self.open_prompt(*kind, window, cx);
                false
            }
            other => match other.as_style_edit() {
                Some(edit) => self.editor.restyle_selection(edit),
                None => false,
            },
        };

        if changed {
            // A resize, a duplicate or a restyle can move what the spatial
            // index holds, and the next frame culls against it.
            self.editor.rebuild_dirty_geometry();
            // The slider is a widget with state; a change that came from
            // somewhere else has to be pushed back into it, and this is what
            // makes `render` notice.
            if !matches!(change, properties::Change::Opacity(_)) {
                self.opacity_shown = None;
            }
        }
        cx.notify();
    }

    /// Opens one of the panel's two single-line editors, seeded with whatever
    /// the selection already holds — the same "seed it, do not blank it"
    /// argument §9's caret is built on. A blank hex field is a field that
    /// *replaces* rather than edits.
    fn open_prompt(
        &mut self,
        kind: properties::PromptKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seed = match kind {
            properties::PromptKind::Link => {
                self.editor.selection_link().unwrap_or_default().to_owned()
            }
            properties::PromptKind::StrokeColor => self
                .panel_state()
                .and_then(|state| state.controls.stroke)
                .map(crate::properties::hex)
                .unwrap_or_default(),
            properties::PromptKind::BackgroundColor => self
                .panel_state()
                .and_then(|state| state.controls.background)
                .map(crate::properties::hex)
                .unwrap_or_default(),
        };

        let placeholder = kind.placeholder();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t(placeholder, cx))
                .default_value(seed)
        });
        window.focus(&input.focus_handle(cx), cx);
        self.prompt = Some(PanelPrompt { kind, input });
        cx.notify();
    }

    /// **Commits the open editor.** An empty value clears — a link, or a colour
    /// that goes back to the theme's — which is the same decision
    /// [`FlowEditor::commit_text`](crate::commands::FlowEditor::commit_text)
    /// makes for §9's caret and is made here for the same reason: "the user
    /// selected all and deleted" is a thing they said.
    ///
    /// **A hex that does not parse is refused rather than applied**, and the
    /// editor stays open with what was typed still in it. Applying black for
    /// `#12345` would be a control quietly disagreeing with its input.
    fn commit_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let text = prompt.input.read(cx).value().to_string();

        let changed = match prompt.kind {
            properties::PromptKind::Link => self.editor.set_selection_link(&text),
            kind => {
                let color = if text.trim().is_empty() {
                    None
                } else {
                    match crate::properties::parse_hex(&text) {
                        Some(color) => Some(color),
                        None => {
                            // Put it back rather than swallow it.
                            self.prompt = Some(prompt);
                            cx.notify();
                            return;
                        }
                    }
                };
                let change = if kind == properties::PromptKind::StrokeColor {
                    properties::Change::Stroke(color)
                } else {
                    properties::Change::Background(color)
                };
                match change.as_style_edit() {
                    Some(edit) => self.editor.restyle_selection(edit),
                    None => false,
                }
            }
        };

        self.close_prompt(changed, window, cx);
    }

    fn cancel_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt = None;
        self.close_prompt(false, window, cx);
    }

    /// Both endings: give the canvas its focus back — or every binding scoped
    /// to it is dead, which is Phase 7's lesson and `after_text_edit` says the
    /// same thing four lines up — and repaint.
    fn close_prompt(&mut self, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.clone().focus(window, cx);
        if changed {
            self.editor.rebuild_dirty_geometry();
        }
        cx.notify();
    }

    fn board_bar(&self, view: Entity<FlowView>, cx: &App) -> impl IntoElement {
        div()
            .occlude()
            .h(px(34.0))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.0))
            .px(px(8.0))
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(dodo_ui::surface(cx))
            .text_size(dodo_ui::scaled(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(dodo_ui::faint(cx))
            .children(self.workbook.boards.iter().map(|board| {
                let id = board.id;
                let active = id == self.workbook.active_board;
                let name = board.name.clone();
                let rename = self
                    .renaming_board
                    .as_ref()
                    .filter(|rename| rename.id == id)
                    .map(|rename| rename.input.clone());
                // The last board can never be closed (see `delete_board`), so
                // the control that closes it only exists when there is more than
                // one — mirroring `dodo-database`'s tab `close()`.
                let closable = self.workbook.boards.len() > 1;
                div()
                    .id(format!("flow-board-{}", id.get()))
                    .relative()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(10.0))
                    .map(|this| {
                        if active {
                            this.text_color(cx.theme().foreground).child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left(px(8.0))
                                    .right(px(8.0))
                                    .h(px(2.0))
                                    .rounded_full()
                                    .bg(cx.theme().primary),
                            )
                        } else {
                            let hover = cx.theme().foreground;
                            this.hover(move |this| this.text_color(hover))
                        }
                    })
                    .when_some(rename, |this, input| {
                        // **The context that lets a letter be a letter** — see
                        // [`TYPING_CONTEXT`]. Without it the tab's own name field
                        // sits on the canvas's dispatch path, so every bare-letter
                        // tool binding wins and typing switches tools instead of
                        // editing the name. `occlude` keeps the click that places
                        // the caret from also reaching the tab's press handler.
                        this.child(
                            div()
                                .key_context(TYPING_CONTEXT)
                                .occlude()
                                .child(Input::new(&input).small().w(px(140.0))),
                        )
                    })
                    .when(
                        self.renaming_board
                            .as_ref()
                            .is_none_or(|rename| rename.id != id),
                        |this| this.child(name),
                    )
                    .when(closable, |this| {
                        this.child(
                            div()
                                .id(format!("close-flow-board-{}", id.get()))
                                .px(px(4.0))
                                .text_color(dodo_ui::faint(cx))
                                .child(t(flow::Text::BoardClose, cx))
                                .on_mouse_down(MouseButton::Left, {
                                    let view = view.clone();
                                    move |_, window, cx| {
                                        view.update(cx, |this, cx| {
                                            this.delete_board(id);
                                            cx.notify();
                                            this.focus_handle.clone().focus(window, cx);
                                        });
                                    }
                                }),
                        )
                    })
                    .on_mouse_down(MouseButton::Left, {
                        let view = view.clone();
                        move |event, window, cx| {
                            view.update(cx, |this, cx| {
                                if event.click_count == 2 {
                                    window.prevent_default();
                                    this.begin_board_rename(id, window, cx);
                                } else {
                                    this.switch_board(id);
                                    cx.notify();
                                }
                            });
                        }
                    })
            }))
            .child(
                div()
                    .id("add-flow-board")
                    .size(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(cx.theme().radius)
                    .text_size(dodo_ui::scaled(14.0))
                    .hover({
                        let hover = cx.theme().list_hover;
                        move |this| this.bg(hover)
                    })
                    .child(t(flow::Text::BoardAdd, cx))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.create_board();
                            this.focus_handle.clone().focus(window, cx);
                            cx.notify();
                        });
                    }),
            )
    }

    fn palette_state(&self) -> palette::PaletteState {
        palette::PaletteState {
            tool: self.interaction.tool(),
            tool_locked: self.interaction.tool_locked(),
            can_delete: self.can_delete(),
        }
    }

    /// What [`crate::render::scene`] is given each frame.
    fn scene_options(&self) -> SceneOptions {
        SceneOptions::new(self.grid, self.grid_limits)
    }

    /// Frames the whole document, or resets to 1:1 if it is empty.
    pub fn zoom_to_fit(&mut self) {
        match self.editor.world().content_bounds() {
            Some(content) => self.viewport.zoom_to_fit(content, 48.0),
            None => self.viewport.reset(),
        }
    }

    /// One zoom notch in (`steps` positive) or out, about the pane's centre:
    /// the zoom pill's − and +. A wheel notch anchors at the cursor; a button
    /// has no cursor over the canvas, so the centre of what is shown is the
    /// point that stays put. Not flagged as a live gesture, so the frame after
    /// re-tessellates rather than scaling the cached geometry.
    pub fn zoom_steps(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.viewport.zoom_steps(self.pane / 2.0, steps);
        cx.notify();
    }

    /// The zoom as the pill and the status bar print it.
    fn zoom_percent(&self) -> u32 {
        (self.viewport.zoom() * 100.0).round() as u32
    }

    /// **The shell status bar's Diagram line**: live elements, then the zoom.
    ///
    /// Read by the shell in its own `render`, so it has to be cheap: the zoom
    /// is a field, and the element count — a walk over every slot, because
    /// removal is a tombstone — is cached against
    /// [`FlowEditor::revision`], which moves on every change that could alter
    /// it (an edit, an undo, a board switch's `load_document`) and on nothing
    /// else.
    pub fn status_detail(&self, cx: &App) -> SharedString {
        let revision = self.editor.revision();
        let elements = match self.element_count.get() {
            Some((counted_at, count)) if counted_at == revision => count,
            _ => {
                let world = self.editor.world();
                let count =
                    world.nodes().live_indices().count() + world.edges().live_indices().count();
                self.element_count.set(Some((revision, count)));
                count
            }
        };
        t(
            flow::Text::Status {
                elements,
                zoom: self.zoom_percent(),
            },
            cx,
        )
    }

    // ---- painting -------------------------------------------------------

    /// Pulls the grid's colours out of the active theme.
    ///
    /// Done per frame rather than at construction because dodo applies a theme
    /// change live — `dodo-theming-settings` is the rule — and a grid cached at
    /// startup would stay dark on a light theme until the app restarted.
    fn sync_theme(&mut self, cx: &App) -> SceneInk {
        let theme = cx.theme();
        // The redesign's dot grid: the muted ink, faint, and every dot alike so
        // the field reads as one texture.
        let dot = GridInk::new(from_hsla(theme.muted_foreground).with_alpha(0.18), 1.25);
        self.grid.minor = dot;
        self.grid.major = dot;

        SceneInk {
            fill: from_hsla(theme.secondary),
            stroke: from_hsla(theme.foreground).with_alpha(0.7),
            edge: from_hsla(theme.foreground).with_alpha(0.55),
            handle: from_hsla(theme.primary),
            accent: from_hsla(theme.selection),
            text: from_hsla(theme.foreground),
        }
    }

    /// **§9's three faces, resolved against the theme and the installed
    /// fonts.**
    ///
    /// Cached on the view and recomputed only when the theme's own two font
    /// names change: resolving a family means asking the text system for the
    /// list of every installed font, which is not a per-frame question.
    ///
    /// The hand-drawn face is a *preference* — dodo ships no font of its own,
    /// see [`FontFamily::preferred_faces`](crate::models::FontFamily::preferred_faces)
    /// — so the first candidate the machine actually has wins and the theme's
    /// UI font is the fallback. **On a machine with none of them, choosing
    /// Hand-drawn changes nothing on screen.** That is checked here rather than
    /// hoped for: GPUI's `resolve_font` silently substitutes a fallback for a
    /// name it cannot find, so a family that is simply named would draw in
    /// something arbitrary with nothing to say so.
    fn sync_fonts(&mut self, window: &Window, cx: &App) -> painter::FontSet {
        let theme = cx.theme();
        let names = (theme.font_family.clone(), theme.mono_font_family.clone());
        if self.font_names.as_ref() == Some(&names) {
            return self
                .fonts
                .clone()
                .unwrap_or_else(|| painter::FontSet::uniform(window.text_style().font()));
        }

        let base = window.text_style().font();
        let normal = gpui_kit::Font {
            family: names.0.clone(),
            ..base.clone()
        };
        let code = gpui_kit::Font {
            family: names.1.clone(),
            ..base.clone()
        };

        let installed = window.text_system().all_font_names();
        let hand_drawn = FontFamily::HandDrawn
            .preferred_faces(crate::budgets::current_host())
            .iter()
            .find(|face| installed.iter().any(|name| name == *face))
            .map(|face| gpui_kit::Font {
                family: (*face).into(),
                ..base.clone()
            })
            .unwrap_or_else(|| normal.clone());

        let fonts = painter::FontSet {
            normal,
            hand_drawn,
            code,
        };
        self.font_names = Some(names);
        self.fonts = Some(fonts.clone());
        fonts
    }

    /// The connection being dragged out of a handle, if there is one (§8).
    ///
    /// Routed exactly like a committed edge — same router, same options — so
    /// the preview bends the way the edge will and there is no second opinion
    /// about where it would go. The loose end faces back the way the source
    /// leaves, which is what makes the curve settle instead of kinking as the
    /// pointer crosses the node.
    fn plan_connection_preview(&mut self, ink: SceneInk) {
        let Some(pending) = self.interaction.pending_connection() else {
            return;
        };

        let source = self.editor.world().attachment(
            EdgeEnd::handle(pending.source.node, pending.source.handle),
            pending.current_world,
        );
        let target = Attachment::new(pending.current_world, source.side.opposite());

        route::route_into(
            &mut self.preview_route,
            EdgeRouting::Bezier,
            source,
            target,
            &RouteOptions::DEFAULT,
        );

        edges::plan_connection_preview(
            &mut self.plan,
            &self.preview_route,
            ink.accent,
            self.viewport.screen_to_world_length(PREVIEW_WIDTH),
            RenderQuality::BALANCED,
            &self.viewport,
        );
    }

    /// **The element about to be created** (§45), drawn where it will land.
    ///
    /// Painted through the same [`shapes::outline_for_node`] the committed
    /// element will use, from the same rectangle
    /// [`creation_rect`](crate::interaction::creation_rect) resolved — so the
    /// preview is not an approximation of the result, it is the result drawn
    /// early. A potential click stays invisible while held; only crossing the
    /// screen-space drag threshold makes this preview appear, while release
    /// still resolves a click to the default-size box.
    ///
    /// Not cached, for the same reason the rubber band is not: §23 says not to
    /// cache what changes every frame.
    fn plan_creation_preview(&mut self, ink: SceneInk) {
        let Some((tool, world)) = self.interaction.creation_preview() else {
            return;
        };
        let Some(kind) = tool.element_kind() else {
            return;
        };

        let screen = self.viewport.world_rect_to_screen(world);
        let shape = crate::runtime::NodeShape::of(&kind);
        let radius = self.viewport.world_to_screen_length(GRAPH_NODE_RADIUS);
        let outline = if let Some((_, mut creation)) = self.interaction.connector_creation() {
            let end_snap = self.connector_snap_at(creation.end, None);
            creation.end_target = end_snap.map(|snap| snap.target);
            let connector = self.editor.connector_between(
                creation.start,
                creation.end,
                creation.start_target,
                creation.end_target,
            );
            if let Some(target) = creation.start_target {
                self.plan_connector_snap_feedback(target, ink);
            }
            if let Some(snap) = end_snap {
                self.plan_connector_snap_feedback(snap.target, ink);
            }
            shapes::outline_for_connector(
                shape,
                self.viewport.world_to_screen(connector.start.point),
                self.viewport.world_to_screen(connector.end.point),
            )
        } else {
            shapes::outline_for_node(shape, screen, radius)
        };
        let Some(outline) = outline else {
            return;
        };

        if !shapes::is_open(shape) {
            self.plan.push_path(PathPrimitive::fill(
                outline.clone(),
                ink.accent.with_alpha(0.12),
                RenderQuality::BALANCED,
            ));
        }
        self.plan.push_path(PathPrimitive::stroke(
            outline,
            ink.accent,
            PREVIEW_WIDTH,
            RenderQuality::BALANCED,
        ));
    }

    fn plan_connector_snap_feedback(&mut self, target: NodeIndex, ink: SceneInk) {
        let screen = self
            .viewport
            .world_rect_to_screen(self.editor.world().nodes().bounds(target));
        self.plan.push_path(PathPrimitive::stroke(
            shapes::rectangle(screen.inflate(3.0)),
            ink.accent,
            PREVIEW_WIDTH,
            RenderQuality::BALANCED,
        ));
    }

    /// The box-selection rectangle: **a quad**, so it adds no path batch on top
    /// of the frame it is drawn over.
    fn plan_selection_rect(&mut self, ink: SceneInk) {
        let Some(world) = self.interaction.selection_rect() else {
            return;
        };

        let accent = ink.accent;
        self.plan.push_quad(
            QuadPrimitive::filled(
                self.viewport.world_rect_to_screen(world),
                accent.with_alpha(0.16),
            )
            .with_border(1.0, accent.with_alpha(0.9)),
        );
    }

    /// **Brings the graph, the index and the snapshot up to date**, and is the
    /// one step whose order matters.
    ///
    /// Rebuild first, so routes are current; sync the index from those routes;
    /// query; extract only what came back. Syncing before the rebuild would
    /// index an edge where it used to be, and querying before the sync would
    /// return the same.
    ///
    /// An idle frame finds both queues empty and does no work at all, which is
    /// what makes §40 rule 6 hold by construction rather than by care.
    ///
    /// **Called from `render`, not from paint.** GPUI builds the element tree
    /// in `render` and paints afterwards, so a snapshot extracted during paint
    /// would be a frame late for the elements built from it. The cost of moving
    /// it earlier is that `render` only knows the pane size the last paint
    /// measured — see [`FlowView::pane`].
    fn refresh_snapshot(&mut self) {
        let timer = self.instruments.start();
        self.rebuilt_routes = self.editor.rebuild_dirty_geometry();
        self.instruments.record(Probe::EdgeRoute, timer);

        let timer = self.instruments.start();
        self.last_sync = self.spatial.sync(self.editor.world());
        self.editor.clear_spatial_updates();
        self.instruments.record(Probe::SpatialUpdate, timer);

        let timer = self.instruments.start();
        self.spatial
            .query_visible(self.editor.world(), &self.viewport, &mut self.visible);
        self.instruments.record(Probe::VisibilityQuery, timer);

        let timer = self.instruments.start();
        self.snapshot.extract(
            self.editor.world(),
            &self.visible,
            &self.viewport,
            &self.budgets,
            &self.registry,
            self.hovered,
            // **The caret's target, so the canvas does not draw the label the
            // caret is already drawing** — see `render::snapshot`'s module doc.
            self.editing.as_ref().map(|editing| editing.target),
            Rect::new(Vec2::ZERO, self.viewport.size()),
        );
        self.instruments.record(Probe::RenderExtract, timer);
    }

    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        pictures: &mut [PictureElement],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ink = self.sync_theme(cx);

        // A shaped line bakes its colour at shape time and dodo applies a
        // theme change live, so a changed ink is a cache that has to go. One
        // comparison a frame, against a re-shape of every visible label the
        // first time somebody switches theme.
        if self.text_ink != Some(ink.text) {
            self.text_cache.clear();
            self.text_ink = Some(ink.text);
        }

        // Normally already done by `prepaint_pictures`, one phase earlier —
        // see there for why it moved. This is kept because a paint can happen
        // with no prepaint before it in the same frame only if the canvas
        // element is ever built differently, and a stale pane is silent.
        if self.sync_pane(bounds) {
            // A `cx.notify()` here would record the dirty view and schedule
            // nothing — `WindowInvalidator::invalidate_view` only acts in
            // `DrawPhase::None` — so this asks for a frame the supported way.
            window.request_animation_frame();
        }

        let timer = self.instruments.start();
        let options = self.scene_options();
        self.last_scene = scene::plan_scene(
            &mut self.plan,
            self.editor.world(),
            &self.snapshot,
            &self.viewport,
            ink,
            &options,
        );
        // The two overlays are the view's own, and both are on screen by
        // construction — a preview follows the pointer and a rubber band is
        // drawn where it is being dragged. Neither is cached: §23 says not to
        // cache what changes every frame.
        self.plan_connection_preview(ink);
        self.plan_selection_rect(ink);
        self.plan_creation_preview(ink);
        if let Some((_, _, Some(target))) = self.interaction.dragging_connector_endpoint() {
            self.plan_connector_snap_feedback(target, ink);
        }
        self.instruments.record(Probe::RenderExtract, timer);

        self.last_grid = self.last_scene.grid;
        self.dropped_paths = self.plan.enforce_vertex_ceiling(&self.budgets);

        let timer = self.instruments.start();
        let anchor = WindowPainter::anchor(&self.viewport, bounds);
        let zooming = self.zooming;
        // §9's three faces. Resolved here rather than in the painter because
        // only this layer may name a theme, and cached on the view because
        // resolving one walks every installed font.
        let fonts = self.sync_fonts(window, cx);
        // Split so the plan can be read while the caches are written — both are
        // fields of `self`, and `paint_into` borrows one of each.
        let FlowView {
            plan,
            geometry_cache,
            text_cache,
            ..
        } = self;
        geometry_cache.begin_frame(anchor, zooming);
        text_cache.begin_frame();
        let mut painter =
            WindowPainter::with_fonts(window, cx, bounds, geometry_cache, text_cache, fonts)
                .with_pictures(pictures);
        self.last_paint = plan.paint_into(&mut painter);
        self.geometry_cache.end_frame();
        self.text_cache.end_frame();
        self.instruments.record(Probe::CanvasPaint, timer);

        // The gesture is over unless another zoom event arrives before the next
        // frame, which is what makes the cache re-tessellate once a pinch
        // settles rather than leaving the canvas with scaled strokes.
        self.zooming = false;

        if reporting() && !self.reported {
            self.reported = true;
            self.report_frame();
        }

        self.install_input(bounds, hitbox, window, cx);
    }

    /// **Brings the viewport and §24's snapshot up to the pane's real size**,
    /// and answers whether anything had to change.
    ///
    /// `render` cannot do it: GPUI hands an element its bounds during layout,
    /// which is after the tree was built, so `render` always extracts against
    /// the *previous* frame's pane. This is the one place that notices, and it
    /// runs in prepaint so that everything built from the snapshot — the
    /// pictures — and everything built from the plan agree about the frame.
    fn sync_pane(&mut self, bounds: Bounds<Pixels>) -> bool {
        let pane = Vec2::new(bounds.size.width.as_f32(), bounds.size.height.as_f32());
        if self.pane == pane {
            return false;
        }

        self.pane = pane;
        self.viewport.set_size(pane);
        self.refresh_snapshot();
        true
    }

    /// **§10's pictures, laid out for this frame.**
    ///
    /// Runs in the canvas's prepaint, which is where it has to run: an element
    /// may be prepainted in that phase and in no other, and a picture is an
    /// element because that is the only way GPUI lets a sprite carry an opacity
    /// — `views::images`'s doc has the whole argument.
    ///
    /// It reads §24's snapshot, which `render` refreshed a phase earlier, so
    /// the rectangles here are the ones the plan will use. It writes only the
    /// decode cache, and it asks for no repaint: a `cx.notify()` from prepaint
    /// records a dirty view and schedules nothing (see the module doc).
    fn prepaint_pictures(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<PictureElement> {
        // **The pane is measured here now, not in paint**, and that is a fix
        // rather than a tidy-up. `render` extracts against the *previous*
        // pane — it has no bounds — so on the first frame and on the frame
        // after a resize the snapshot is for the wrong size. Paint used to
        // notice and re-extract, which was fine while everything it fed was
        // built in paint; a picture is laid out one phase earlier, so the
        // prepaint would have used the stale set and the plan the fresh one,
        // and a picture that had just come on screen would be planned and not
        // painted for one frame. The launcher's first-frame report is what
        // showed it: two pictures planned, one painted.
        self.sync_pane(bounds);

        if self.snapshot.canvas().is_empty() {
            return Vec::new();
        }

        let origin = Vec2::new(bounds.origin.x.as_f32(), bounds.origin.y.as_f32());
        let FlowView {
            snapshot,
            editor,
            image_cache,
            ..
        } = self;
        images::prepaint(snapshot, editor.world(), image_cache, origin, window, cx)
    }

    /// One line describing what the hybrid renderer decided on this frame.
    ///
    /// Off unless `DODO_FLOW_REPORT` is set. It is the launcher's acceptance
    /// check made printable — §16's element count, §15's rung and §23's cache
    /// on real geometry, rather than on a benchmark scene.
    fn report_frame(&self) {
        let Some(lod) = self.snapshot.lod() else {
            return;
        };
        let counts = self.snapshot.counts();
        let cache = self.geometry_cache.frame_stats();

        println!(
            "first frame: zoom {:.2} -> {:?} detail, edges {:?}, labels {:?} px",
            lod.zoom, lod.detail, lod.edges, lod.label_font_size
        );
        println!(
            "  §16  {} GPUI elements ({} rich nodes, {} handles, {} selection rings, \
             {} resize grips) from {} document nodes",
            self.snapshot.element_count(),
            counts.rich_nodes,
            counts.interactive_handles,
            u32::from(self.snapshot.overlay().is_some()),
            self.snapshot.overlay().map_or(0, |overlay| {
                if overlay.shows_resize_grips {
                    crate::geometry::ResizeCorner::ALL.len()
                } else {
                    0
                }
            }),
            self.editor.world().nodes().len(),
        );
        println!(
            "  §15  {} canvas nodes, {} of {} visible edges drawn, {} skipped, {} labels",
            counts.canvas_nodes,
            counts.edges,
            self.visible.edge_count(),
            counts.skipped_edges,
            self.last_scene.labels,
        );
        println!(
            "  §13  style {:?}{} — {} bodies drawn by hand",
            self.editor.world().settings().render_style,
            match (self.editor.world().settings().sketch_request(), lod.sketch) {
                (Some(_), Some(_)) => ", hand kept",
                (Some(_), None) => ", hand degraded to clean by the ladder",
                _ => "",
            },
            self.last_scene.sketched_bodies,
        );
        // §10's pictures: how many the frame planned, how many the painter
        // could actually draw, and what the decode cache is holding. The two
        // counts differ exactly when a resource could not be decoded, which is
        // otherwise a hole on screen with nothing to say why.
        if self.last_scene.images > 0 || !self.image_cache.is_empty() {
            println!(
                "  §10  {} pictures planned, {} painted, {} decoded ({:.1} MB)",
                self.last_scene.images,
                self.last_paint.images,
                self.image_cache.len(),
                self.image_cache.bytes() as f32 / (1024.0 * 1024.0),
            );
        }
        println!(
            "  §23  geometry cache {} lookups / {} misses, {:.1} KB; text {} shaped",
            cache.lookups(),
            cache.misses,
            self.geometry_cache.bytes() as f64 / 1e3,
            self.text_cache.len(),
        );
        println!(
            "  paint {} quads, {} paths, {} vertices, {} batches, {} glyphs",
            self.last_paint.quads,
            self.last_paint.paths,
            self.last_paint.path_vertices,
            self.last_paint.path_batches,
            self.last_paint.glyphs,
        );
    }

    /// **Resolves a committed rubber band into a selection** (§28).
    ///
    /// Broad phase from the spatial index, narrow phase in the world — the two
    /// halves §21 and §28 both ask for, and neither of them a scan. The
    /// candidate buffers are fields, so a rubber band released sixty times over
    /// a session allocates once.
    fn commit_box_selection(&mut self, selection: BoxSelection) -> bool {
        let timer = self.instruments.start();

        self.node_candidates.clear();
        self.edge_candidates.clear();
        self.spatial
            .node_candidates(selection.rect, &mut self.node_candidates);
        self.spatial
            .edge_candidates(selection.rect, &mut self.edge_candidates);

        let query =
            BoxQuery::at_zoom(selection.rect, self.viewport.zoom()).additive(selection.additive);
        let changed = self.editor.apply_box_selection(
            query,
            self.node_candidates.iter().copied(),
            self.edge_candidates.iter().copied(),
        );

        self.instruments.record(Probe::HitTest, timer);
        // A band that selected nothing and replaced a selection still changed
        // something; `apply_box_selection` counts additions, and the clear is
        // the other half.
        changed > 0 || !selection.additive
    }

    // ---- input ----------------------------------------------------------

    /// **§9's text effects, reachable from two places.**
    ///
    /// [`FlowView::apply`] gets them from a press, and `on_key_down` gets them
    /// from `Esc` and `Enter` — which arrive on a path that has no hitbox,
    /// because a keystroke starts no drag. Splitting it out is what stops the
    /// keyboard route quietly dropping them, which is what happened the first
    /// time: `Esc` while editing produced a `CancelTextEdit` that was handed to
    /// `apply_gesture`, which has no arm for it, and the caret stayed on screen
    /// with nothing to say why.
    ///
    /// Answers whether the effect was one of the three.
    fn apply_text_effect(
        &mut self,
        effect: InteractionEffect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match effect {
            InteractionEffect::BeginTextEdit(target) => {
                self.begin_text_edit(target, window, cx);
                true
            }
            InteractionEffect::CommitTextEdit(target) => {
                self.commit_text_edit(target, window, cx);
                true
            }
            InteractionEffect::CancelTextEdit => {
                self.cancel_text_edit(window, cx);
                true
            }
            _ => false,
        }
    }

    /// Applies one effect from the interaction machine, and says whether the
    /// canvas has to be repainted.
    fn apply(
        &mut self,
        effect: InteractionEffect,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if effect.starts_a_drag() {
            // Keeps the drag alive once the pointer leaves the pane. Auto-
            // releases on mouse up, so there is nothing to undo.
            window.capture_pointer(hitbox.id);
        }

        match effect {
            // The camera is this view's, and nothing below it knows the camera
            // exists.
            InteractionEffect::PanBy(delta) => self.viewport.pan_by(delta),

            // **The seam Phase 2 left open.** The machine hands back a world
            // rectangle and says nothing about what is in it; this is where the
            // broad phase and the narrow phase answer that (§28).
            InteractionEffect::CommitBoxSelect(selection) => {
                return self.commit_box_selection(selection) | effect.needs_repaint();
            }

            // **§9's three text effects stay here for the same reason `PanBy`
            // does**: what they need is a widget, and a widget needs a
            // `Window`. `commands::gesture` deals in effects that become
            // commands, and none of these is one — the *commit* becomes a
            // command, through `FlowEditor::commit_text`, which is on the far
            // side of the UI line where every other edit is.
            InteractionEffect::BeginTextEdit(_)
            | InteractionEffect::CommitTextEdit(_)
            | InteractionEffect::CancelTextEdit => {
                self.apply_text_effect(effect, window, cx);
            }

            // **Everything that touches the document goes through §30's
            // commands**, and the mapping lives in `commands::gesture` rather
            // than here — see that module for why, and for the drag it lets a
            // test perform with no window. A refusal is silent on the canvas
            // and visible under `DODO_FLOW_TRACE_INPUT`: the connection tool
            // that colours a handle by its reason is a later phase's, and the
            // reason is already carried for it.
            other => {
                let report = gesture::apply_gesture(&mut self.editor, other);
                match report.connection {
                    Some(Ok(edge)) => trace(format_args!("Connect ok, edge={edge}")),
                    Some(Err(error)) => trace(format_args!("Connect refused: {error}")),
                    None => {}
                }
            }
        }

        effect.needs_repaint()
    }

    /// The pane-local position of a window-space event.
    fn local(&self, position: Point<Pixels>, bounds: Bounds<Pixels>) -> Vec2 {
        Vec2::new(
            position.x.as_f32() - bounds.origin.x.as_f32(),
            position.y.as_f32() - bounds.origin.y.as_f32(),
        )
    }

    fn pointer_event(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        button: PointerButton,
        modifiers: gpui_kit::Modifiers,
    ) -> InteractionEvent {
        let screen = self.local(position, bounds);
        let world = self.viewport.screen_to_world(screen);
        let target = if matches!(
            self.interaction.tool(),
            CanvasTool::Line | CanvasTool::Arrow
        ) {
            self.connector_snap_at(world, None)
                .map_or(PointerTarget::Empty, |snap| {
                    PointerTarget::Node(snap.target)
                })
        } else {
            self.target_at(world)
        };
        let modifiers = InputModifiers {
            shift: modifiers.shift,
            control: modifiers.control,
            alt: modifiers.alt,
            command: modifiers.platform,
        };

        if let Some(node) = target.rotation_grip() {
            let centre = self
                .snapshot
                .overlay()
                .filter(|overlay| overlay.node == node)
                .map(|overlay| self.viewport.screen_to_world(overlay.screen.center()))
                .unwrap_or_else(|| self.editor.world().nodes().bounds(node).center());
            return InteractionEvent::BeginRotate {
                node,
                centre,
                pointer: world,
            };
        }

        // **An endpoint press is its own event too**, and for the same reason a
        // grip press is: the machine is world-free, so the geometry the drag
        // has to be able to cancel back to is handed to it here.
        if let Some((node, end)) = target.connector_endpoint()
            && let Some(connector) = self.editor.world().nodes().connector(node)
        {
            return InteractionEvent::BeginConnectorEndpointDrag {
                node,
                end,
                connector,
            };
        }

        // **A grip press is its own event, not a press with a grip target.**
        // The resize needs the element's current rectangle and the machine is
        // deliberately world-free, so what it cannot look up is handed to it —
        // the same rule that makes `PointerDown` carry a resolved target. See
        // [`InteractionEvent::BeginResize`].
        if let Some((node, corner)) = target.resize_grip() {
            return InteractionEvent::BeginResize {
                node,
                corner,
                frame: self
                    .snapshot
                    .overlay()
                    .filter(|overlay| overlay.node == node)
                    .map(|overlay| self.viewport.screen_rect_to_world(overlay.screen))
                    .unwrap_or_else(|| self.editor.world().nodes().bounds(node)),
                keeps_aspect: resize_keeps_aspect(
                    self.editor.world().nodes().shape(node),
                    modifiers.shift,
                ),
            };
        }

        InteractionEvent::PointerDown {
            screen,
            world,
            button,
            modifiers,
            pan_key_held: self.pan_key_held,
            target,
        }
    }

    /// **Opens the hyperlink on whatever is under the pointer**, and says
    /// whether it found one.
    ///
    /// The other half of Phase 11's Link action: the panel sets a link, and
    /// this is what "followed" means. `App::open_url` hands the string to the
    /// platform, which is the only thing that knows what a user's default
    /// browser is — and is also why nothing here validates the URL. A link is
    /// stored verbatim (see [`FlowNode::link`](crate::models::FlowNode::link)),
    /// so a `mailto:` or a `file:` works exactly as well as an `https:`, and a
    /// string the platform cannot open is refused by the platform with its own
    /// message rather than by a guess made here.
    ///
    /// **Which element the press landed on is `target_at`'s answer**, so a node
    /// wins over an edge exactly as it does for every other gesture; the lookup
    /// itself is [`FlowEditor::link_at`], which is asserted with no window.
    fn follow_link_at(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        cx: &mut App,
    ) -> bool {
        let world = self.viewport.screen_to_world(self.local(position, bounds));
        let Some(link) = self.editor.link_at(self.target_at(world)) else {
            return false;
        };
        cx.open_url(link);
        true
    }

    /// **What an endpoint at `world` would bind to**, aimed at `world` itself.
    ///
    /// The second argument used to be the connector's other end, and dropping
    /// it is the free binding in one line: the endpoint lands on the outline
    /// under the pointer, so the same position answers *which node* and *where
    /// on it*.
    fn connector_snap_at(&self, world: Vec2, exclude: Option<NodeIndex>) -> Option<ConnectorSnap> {
        let radius = self.viewport.screen_to_world_length(CONNECTOR_SNAP_PIXELS);
        let mut candidates = Vec::new();
        self.spatial.nodes_at(world, radius, &mut candidates);
        self.editor
            .world()
            .snap_connector_endpoint(world, candidates, exclude, radius)
    }

    /// **What is under the pointer** — §29's two phases, both of them present.
    ///
    /// Broad phase from the spatial index, narrow phase in the world. Phase 3
    /// wrote `hit_test` to take its candidates as an argument precisely so that
    /// this line, and only this line, would change; `nodes().indices()` used to
    /// be the argument and now a grid query is.
    ///
    /// The broad phase is asked for the *tolerance*-inflated point rather than
    /// the point, because a handle sits on its node's border and a press within
    /// grabbing distance of one can land in a neighbouring cell.
    ///
    /// A **locked** node reads as empty canvas, so a press on one starts a box
    /// selection instead of a drag that would be refused — §26's behaviour, and
    /// cheaper to answer here than to explain after the fact.
    fn target_at(&self, world: Vec2) -> PointerTarget {
        let tolerance = HitTolerance::at_zoom(self.viewport.zoom());
        let radius = tolerance.handle_radius;

        let screen = self.viewport.world_to_screen(world);
        if let Some(overlay) = self.snapshot.overlay()
            && (overlay.rotation_grip - screen).length_squared()
                <= HitTolerance::GRIP_SCREEN_RADIUS * HitTolerance::GRIP_SCREEN_RADIUS
        {
            return PointerTarget::RotationGrip { node: overlay.node };
        }

        // A selected connector has exactly two endpoint handles. They replace
        // rectangle resize corners and are hit-tested from the same snapshot
        // that drew them.
        if let Some(overlay) = self.snapshot.overlay()
            && overlay.connector_endpoints.is_some()
            && let Some(end) =
                self.editor
                    .world()
                    .hit_test_connector_endpoint(world, overlay.node, tolerance)
        {
            return PointerTarget::ConnectorEndpoint {
                node: overlay.node,
                end,
            };
        }

        // **Grips are asked first**, which is the opposite end of the ranking
        // from edges and for the mirror of the reason: a grip is drawn on top
        // of everything and is the smallest target on the canvas, so a press
        // inside one means the resize rather than the drag underneath it.
        //
        // Asked only of the element whose grips are actually **on screen** —
        // `snapshot.overlay()` is the one the selection ring is drawn around,
        // and its size gate says whether the grips fit. A hit test that answered
        // `ResizeGrip` on a frame that drew none would be an invisible control
        // stealing every press near a corner.
        if let Some(overlay) = self.snapshot.overlay()
            && overlay.shows_resize_grips
            && let Some(corner) = crate::geometry::ResizeCorner::ALL
                .iter()
                .copied()
                .map(|corner| {
                    let point = corner
                        .of(overlay.screen)
                        .rotated_about(overlay.screen.center(), overlay.angle);
                    (corner, (point - screen).length_squared())
                })
                .filter(|(_, distance)| {
                    *distance <= HitTolerance::GRIP_SCREEN_RADIUS * HitTolerance::GRIP_SCREEN_RADIUS
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(corner, _)| corner)
        {
            return PointerTarget::ResizeGrip {
                node: overlay.node,
                corner,
            };
        }

        let mut candidates = Vec::new();
        self.spatial.nodes_at(world, radius, &mut candidates);

        let target = match self.editor.world().hit_test(world, candidates, tolerance) {
            PointerTarget::Node(node) if self.editor.world().nodes().is_locked(node) => {
                PointerTarget::Empty
            }
            target => target,
        };
        if !target.is_empty() {
            return target;
        }

        // **Edges are asked only once nothing else was hit**, which is the
        // ranking `runtime::hit`'s doc records: an edge passing under a node is
        // still the node when you press it. The broad phase is the index's edge
        // grid over the tolerance-inflated point — never a scan (§40 rule 1).
        let mut edges = Vec::new();
        self.spatial.edge_candidates(
            Rect::new(world, Vec2::ZERO).inflate(tolerance.edge_radius),
            &mut edges,
        );
        let flatten = self
            .viewport
            .screen_to_world_length(1.0)
            .max(f32::MIN_POSITIVE);

        match self
            .editor
            .world()
            .hit_test_edge(world, edges, tolerance, flatten)
        {
            Some(edge) => PointerTarget::Edge(edge),
            None => PointerTarget::Empty,
        }
    }

    /// Registers this frame's mouse listeners.
    ///
    /// Must be called from paint — `Window::on_mouse_event` asserts on it — and
    /// the listeners last exactly one frame, so this runs every time.
    fn install_input(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity();

        {
            let (hitbox, view) = (hitbox.clone(), view.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }
                let Some(button) = to_pointer_button(event.button) else {
                    return;
                };
                trace(format_args!(
                    "MouseDown button={button:?} window_pos=({}, {}) mods={:?} clicks={}",
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    event.modifiers,
                    event.click_count
                ));

                view.update(cx, |this, cx| {
                    // Takes the focus back from whatever had it, so the
                    // canvas's bindings keep working after the pointer has been
                    // somewhere else — a palette button, another pane. **Not
                    // while a caret is out**: the field has the focus on
                    // purpose, and stealing it here would send every letter to
                    // the tool palette instead of into the text.
                    if this.editing.is_none() {
                        this.focus_handle.clone().focus(window, cx);
                    }

                    // **Following a link, before the machine sees the press.**
                    //
                    // Deliberately not an interaction transition, and the line
                    // is the same one `PanBy` and `CommitBoxSelect` sit on:
                    // §25's machine models what a *gesture on the document*
                    // means, and opening a URL changes no document, raises no
                    // command and has no state to be in. It is a modifier-click
                    // — the same chord every editor with this feature uses — so
                    // an ordinary press still selects and drags.
                    if button == PointerButton::Left
                        && (event.modifiers.platform || event.modifiers.control)
                        && this.follow_link_at(event.position, bounds, cx)
                    {
                        return;
                    }

                    // **§9's double-click**, raised instead of a press rather
                    // than beside it — see `InteractionEvent::DoubleClick` for
                    // why the two are separate events. The count is the
                    // platform's, which is the only thing that knows this
                    // machine's double-click interval.
                    let interaction = if button == PointerButton::Left && event.click_count >= 2 {
                        let screen = this.local(event.position, bounds);
                        let world = this.viewport.screen_to_world(screen);
                        let target = this.target_at(world);
                        // A group owns double-click before the label editor:
                        // enter one level; once the target is a leaf, the
                        // existing event below opens its caret.
                        if let PointerTarget::Node(group) = target
                            && matches!(this.editor.world().nodes().kind(group), ElementKind::Group)
                            && this.editor.drill_into_group(
                                group,
                                world,
                                HitTolerance::at_zoom(this.viewport.zoom()),
                                this.viewport.screen_to_world_length(1.0),
                            )
                        {
                            cx.notify();
                            return;
                        }
                        InteractionEvent::DoubleClick { world, target }
                    } else {
                        this.pointer_event(event.position, bounds, button, event.modifiers)
                    };
                    let effect = this.interaction.handle(interaction);
                    if this.apply(effect, &hitbox, window, cx) {
                        cx.notify();
                    }
                });
            });
        }

        {
            let (hitbox, view) = (hitbox.clone(), view.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }

                trace(format_args!(
                    "MouseMove window_pos=({}, {}) pressed={:?} mods={:?}",
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    event.pressed_button,
                    event.modifiers
                ));

                view.update(cx, |this, cx| {
                    // **§44's hover half.** A hovered node gets controls, so
                    // the canvas has to know which one — but only a *change*
                    // repaints, which is what keeps a pointer moving across one
                    // node from driving a 60 fps loop.
                    if this.interaction.is_idle() {
                        let world = this
                            .viewport
                            .screen_to_world(this.local(event.position, bounds));
                        // §44's hover is a *node's* — an edge gets no controls
                        // and no ring — so an edge under the pointer is the
                        // same answer as empty canvas.
                        let hovered = this.target_at(world).node();
                        if this.hovered != hovered {
                            this.hovered = hovered;
                            cx.notify();
                        }
                        return;
                    }
                    let screen = this.local(event.position, bounds);
                    let world = this.viewport.screen_to_world(screen);
                    let interaction_event = if let Some((node, _, _)) =
                        this.interaction.dragging_connector_endpoint()
                    {
                        let target = this
                            .connector_snap_at(world, Some(node))
                            .map(|snap| snap.target);
                        InteractionEvent::MoveConnectorEndpoint { world, target }
                    } else if this.interaction.is_rotating() {
                        InteractionEvent::MoveRotate {
                            world,
                            shift: event.modifiers.shift,
                        }
                    } else {
                        InteractionEvent::PointerMove { screen, world }
                    };
                    let effect = this.interaction.handle(interaction_event);
                    if this.apply(effect, &hitbox, window, cx) {
                        cx.notify();
                    }
                });
            });
        }

        {
            let (hitbox, view) = (hitbox.clone(), view.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }
                let Some(button) = to_pointer_button(event.button) else {
                    return;
                };
                trace(format_args!("MouseUp button={button:?}"));

                view.update(cx, |this, cx| {
                    let world = this
                        .viewport
                        .screen_to_world(this.local(event.position, bounds));
                    // **Snapped at the connector's own end, not at the
                    // pointer.** A click with a linear tool produces a
                    // default-length segment whose end is not where the button
                    // came up, and the machine commits that same end — see
                    // `interaction::tool::connector_endpoints`.
                    let target = if let Some((_, creation)) = this.interaction.connector_creation()
                    {
                        this.connector_snap_at(creation.end, None)
                            .map_or(PointerTarget::Empty, |snap| {
                                PointerTarget::Node(snap.target)
                            })
                    } else {
                        this.target_at(world)
                    };
                    let effect = this.interaction.handle(InteractionEvent::PointerUp {
                        button,
                        world,
                        target,
                    });
                    if this.apply(effect, &hitbox, window, cx) {
                        cx.notify();
                    }
                });
            });
        }

        {
            let (hitbox, view) = (hitbox.clone(), view.clone());
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let pixels = event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT));
                trace(format_args!(
                    "Scroll window_pos=({}, {}) delta={:?} px=({}, {}) mods={:?} phase={:?}",
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    event.delta,
                    pixels.x.as_f32(),
                    pixels.y.as_f32(),
                    event.modifiers,
                    event.touch_phase
                ));

                view.update(cx, |this, cx| {
                    let anchor = this.local(event.position, bounds);
                    // Cmd or Ctrl plus the wheel zooms; a bare wheel or a
                    // two-finger trackpad swipe pans. Both are what every other
                    // canvas application does, and the mouse-only path matters
                    // because a wheel has no pinch gesture.
                    if event.modifiers.platform || event.modifiers.control {
                        this.viewport
                            .zoom_by(anchor, wheel_zoom_factor(pixels.y.as_f32()));
                        this.zooming = true;
                    } else {
                        this.viewport
                            .pan_by(Vec2::new(pixels.x.as_f32(), pixels.y.as_f32()));
                    }
                    cx.notify();
                });
                cx.stop_propagation();
            });
        }

        {
            let (hitbox, view) = (hitbox.clone(), view.clone());
            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }
                trace(format_args!(
                    "Pinch window_pos=({}, {}) delta={} mods={:?} phase={:?}",
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    event.delta,
                    event.modifiers,
                    event.phase
                ));

                view.update(cx, |this, cx| {
                    // **Cursor-anchored zoom.** The world point under the pinch
                    // centre stays under it, and the arithmetic is
                    // `Viewport::zoom_by`'s alone — §22 forbids a transform
                    // formula anywhere else, and this is the call site that
                    // would otherwise have grown one.
                    let anchor = this.local(event.position, bounds);
                    this.viewport.zoom_by(anchor, pinch_factor(event.delta));
                    this.zooming = true;
                    cx.notify();
                });
            });
        }
    }

    /// §26's undo, reached through the action bound in [`crate::init`].
    ///
    /// An open gesture is closed by [`FlowEditor::undo`] itself, so pressing
    /// undo mid-drag takes a whole step rather than folding into the drag.
    fn on_undo(&mut self, _: &Undo, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.undo() {
            cx.notify();
        }
    }

    fn on_redo(&mut self, _: &Redo, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.redo() {
            cx.notify();
        }
    }

    /// §45's tool activation, reached through the binding registered in
    /// [`crate::init`] or through the palette.
    fn on_select_tool(&mut self, action: &SelectTool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_tool(action.tool, window, cx);
    }

    /// `Delete` and `Backspace`, reached through the bindings registered in
    /// [`crate::init`]. The palette's button calls
    /// [`FlowView::delete_selection`] directly, so both routes are the same
    /// method rather than two that have to agree.
    fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selection(window, cx);
    }

    fn on_group(&mut self, _: &Group, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.group_selection() {
            cx.notify();
        }
    }

    fn on_ungroup(&mut self, _: &Ungroup, _window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.ungroup_selection() {
            cx.notify();
        }
    }

    /// `i`, and the palette's Insert image button.
    fn on_insert_image(&mut self, _: &InsertImage, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_image(window, cx);
    }

    /// **§10's Insert image**, from the palette or from `i`.
    ///
    /// Opens the platform's picker and does nothing else on this frame: the
    /// read, the decode and the edit all happen when the user has chosen, which
    /// may be a minute later or never. Cancelling is not an outcome anybody has
    /// to handle — the continuation simply does not run, which is the same
    /// shape `dodo-api-explorer`'s file picker uses.
    ///
    /// **The bytes are read and measured off the UI thread.** A photograph is
    /// tens of megabytes and `image`'s dimension probe is a decode of the
    /// header; doing either on the main thread would drop frames on a canvas
    /// that is deliberately repainted only when something changed.
    pub fn insert_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The palette is a sibling element, so clicking it moves the focus off
        // the canvas and every binding scoped to `KEY_CONTEXT` would go dead —
        // the same fix `set_tool` makes and for the same reason.
        self.focus_handle.clone().focus(window, cx);

        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });

        cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            let loaded = cx
                .background_executor()
                .spawn(async move { read_image_bytes(&path) })
                .await;

            let _ = view.update_in(cx, |this, window, cx| {
                if this.place_read_image(loaded, cx) {
                    return;
                }
                // **Said out loud rather than swallowed.** A picker that
                // accepted a file and then did nothing is the "control that
                // produces nothing" failure this crate keeps meeting; the
                // message is the honest half of a format dodo cannot read.
                window.push_notification(
                    Notification::error(t(flow::Text::ImageNotReadable, cx)),
                    cx,
                );
            });
        })
        .detach();
    }

    /// **Decodes what the picker returned and places it**, answering whether it
    /// could.
    ///
    /// The decode is here rather than in the background task because it is
    /// `gpui`'s and needs an `App` — see [`read_image_bytes`] — and its result
    /// is kept twice on purpose: the pixel dimensions go into the document,
    /// where every later question about the picture's shape reads them without
    /// touching a byte, and the decoded image is primed into the cache so the
    /// frame after this one does not repeat the work.
    fn place_read_image(
        &mut self,
        loaded: Option<(ImageFormat, Vec<u8>)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((format, bytes)) = loaded else {
            return false;
        };
        let Some(decoded) = images::decode_bytes(format, &bytes, cx) else {
            return false;
        };

        let (width, height) = images::decoded_size(&decoded);
        let resource = ImageResource::new(format, width, height, bytes);
        self.image_cache.prime(resource.handle(), decoded);
        self.place_image(resource, cx);
        true
    }

    /// **Puts a read picture on the canvas**, centred on the view.
    ///
    /// Centred rather than placed under the pointer, because the pointer is
    /// wherever it was left while a modal file dialog was open — which is
    /// nowhere in particular, and often outside the window. The middle of what
    /// the user is looking at is the one position that is never a surprise.
    ///
    /// `room` is three quarters of the visible world, so the picture lands
    /// inside the view with its grips reachable rather than filling it edge to
    /// edge.
    fn place_image(&mut self, resource: ImageResource, cx: &mut Context<Self>) {
        let visible = self.viewport.visible_world_rect();
        let room = Vec2::new(visible.size.x * 0.75, visible.size.y * 0.75);

        if self
            .editor
            .insert_image(resource, visible.center(), room)
            .is_some()
        {
            self.refresh_snapshot();
            cx.notify();
        }
    }

    /// **§10's Crop action**, from the property panel.
    ///
    /// One press, one undo step, whatever the selection holds — the decision
    /// per element and the edit are both
    /// [`FlowEditor::crop_selection`](crate::commands::FlowEditor::crop_selection)'s,
    /// so this is the focus and the repaint and nothing else. See
    /// [`crop_choice`](crate::properties::crop_choice) for what a press means.
    pub fn crop_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.clone().focus(window, cx);

        if self.editor.crop_selection() {
            self.refresh_snapshot();
            cx.notify();
        }
    }

    /// **`Cmd`/`Ctrl`+`Enter`: the keyboard's way to finish a label** (§9).
    ///
    /// `Enter` was this until the caret became a paragraph field, and it was
    /// never a binding — it was the key `gpui-component`'s *single-line*
    /// `Input` declines, arriving at a raw key handler. A multi-line field
    /// keeps that key, correctly, so the ending needs a keystroke of its own;
    /// `commands::keys` carries which one on each host and
    /// [`TYPING_BINDING_SCOPE`] carries why it has to outrank the field's.
    ///
    /// Nothing else about finishing an edit changed: clicking away still
    /// commits — `EditingText + PointerDown` — and `Escape` still abandons.
    ///
    /// A no-op with no caret open, which is reachable: the binding is scoped to
    /// any canvas text field, and the property panel's hex prompt is one.
    fn on_commit_text(&mut self, _: &CommitText, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_none() {
            return;
        }
        let effect = self.interaction.handle(InteractionEvent::FinishTextEdit);
        self.apply_text_effect(effect, window, cx);
    }

    /// `q`, and the palette's toggle.
    fn on_toggle_tool_lock(
        &mut self,
        _: &ToggleToolLock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_tool_locked(!self.interaction.tool_locked(), window, cx);
    }

    /// **`Esc` means two things, in order**: abandon whatever is in progress,
    /// then put the Select tool back.
    ///
    /// Two events rather than one, so the interaction machine keeps its
    /// one-effect-per-event rule — and in this order, because a tool change is
    /// refused while a gesture is running. `commands::keys` records why this
    /// keystroke is handled raw here instead of joining the binding table.
    ///
    /// Both effects go through the ordinary [`FlowView::apply`], so an
    /// abandoned creation and an abandoned drag are undone the same way they
    /// always were.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // **While a caret is out, the canvas answers one key and ignores the
        // rest** (§9). It sees `escape` at all because the text field is a
        // descendant of this element and `gpui-component`'s `Input` declines
        // that key with `cx.propagate()`, so it bubbles up here.
        //
        // **`enter` used to be the other one, and it is not any more.** It
        // reached this handler only because the field was *single-line*: that
        // is the mode in which `Input` declines the key. §9's caret is a
        // paragraph field now, so `Enter` is a line break inside it and never
        // arrives — see `text_editor_element`. The keyboard's way to finish an
        // edit is [`keymap::CommitText`](crate::views::keymap::CommitText),
        // which is a real binding rather than a key the widget happened not to
        // want. Falling through to `FinishTextEdit` here would be a second,
        // disagreeing answer on any path where the field does propagate
        // `enter` — a context menu being open is one.
        //
        // The early `return` is the part that matters beyond the two keys:
        // without it, typing a space into a label would set `pan_key_held`, and
        // the *next* press anywhere on the canvas would pan instead of doing
        // what the tool said.
        if self.editing.is_some() {
            if event.keystroke.key.as_str() == "escape" {
                let effect = self.interaction.handle(InteractionEvent::Cancel);
                self.apply_text_effect(effect, window, cx);
            }
            return;
        }

        // **The panel's field answers the same two keys**, and it reaches this
        // handler by the same route: it is a descendant of this element, and a
        // single-line `Input` calls `cx.propagate()` for both. It is *not* run
        // through the interaction machine — the machine models what a gesture
        // on the canvas means, and typing a hex code into a chrome control is
        // not one, which is the same line `PanBy` and `CommitBoxSelect` sit on.
        if self.prompt.is_some() {
            match event.keystroke.key.as_str() {
                "enter" => self.commit_prompt(window, cx),
                "escape" => self.cancel_prompt(window, cx),
                _ => {}
            }
            return;
        }

        if self.renaming_board.is_some() {
            match event.keystroke.key.as_str() {
                "enter" => self.commit_board_rename(window, cx),
                "escape" => self.cancel_board_rename(window, cx),
                _ => {}
            }
            return;
        }

        match event.keystroke.key.as_str() {
            PAN_KEY => self.pan_key_held = true,
            "escape" => {
                if self.interaction.is_idle()
                    && self.interaction.tool() == CanvasTool::Select
                    && self.editor.step_out_selection()
                {
                    self.focus_handle.clone().focus(window, cx);
                    cx.notify();
                    return;
                }
                let cancelled = self.interaction.handle(InteractionEvent::Cancel);
                let mut repaint = cancelled.needs_repaint();
                if repaint {
                    let report = gesture::apply_gesture(&mut self.editor, cancelled);
                    repaint |= report.changed;
                }

                let restored = self
                    .interaction
                    .handle(InteractionEvent::SelectTool(CanvasTool::Select));
                if repaint || restored.needs_repaint() {
                    // The canvas may have lost the focus to the palette; a
                    // keystroke that reached this handler proves it has it now,
                    // and taking it again is free.
                    self.focus_handle.clone().focus(window, cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == PAN_KEY {
            self.pan_key_held = false;
        }
    }
}

/// GPUI's button vocabulary as the machine's.
///
/// `None` for the navigation buttons: the canvas has no back/forward, and
/// mapping them onto `Left` would make a thumb button start a box selection.
fn to_pointer_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Left),
        MouseButton::Middle => Some(PointerButton::Middle),
        MouseButton::Right => Some(PointerButton::Right),
        MouseButton::Navigate(_) => None,
    }
}

fn trace(args: std::fmt::Arguments<'_>) {
    if tracing_input() {
        eprintln!("[flow-input] {args}");
    }
}

/// **The caret, while there is one** (§9).
///
/// A `gpui-component` [`InputState`] and the target it is editing. The target
/// is duplicated from [`InteractionMachine`]'s state on purpose and it is the
/// one duplication in this file: the machine is the authority on *whether* a
/// caret is out, and this is what the commit handler reads when the machine has
/// already returned to `Idle` — the effect carries the target precisely so the
/// two can never be asked in the wrong order.
struct TextEditor {
    target: TextTarget,
    input: Entity<TextareaState>,
    /// Where the editor is drawn, in pane-relative screen pixels, as of the
    /// frame it was opened on.
    ///
    /// **Recomputed every frame for an existing element** — see
    /// [`FlowView::editor_bounds`] — so an editor over a node that is panned or
    /// zoomed stays on it. A pending element has no world position but its own,
    /// so it carries the world rectangle instead and is projected the same way.
    world: Rect,
}

impl FlowView {
    /// **Opens a caret** (§9), seeded with whatever text the target already has.
    ///
    /// The seeding is what makes existing text *editable* rather than merely
    /// replaceable, which the phase brief calls out by name: an editor that
    /// always opened blank would silently discard a label the moment anybody
    /// double-clicked one to read it.
    fn begin_text_edit(&mut self, target: TextTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(world) = self.text_edit_bounds(target) else {
            // The target went away between the press and here — a document
            // swap, or an undo from another handler. Nothing to edit, and the
            // machine is told so rather than left holding a caret.
            self.interaction.handle(InteractionEvent::Cancel);
            return;
        };

        let seed = self.editor.text_of(target).unwrap_or_default().to_owned();
        let selection_end = seed.len();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                // **A label is a paragraph, so the field is one** (§9). Three
                // things follow from it and all three are the point:
                // `Enter` inserts a line break rather than escaping to the
                // canvas — `gpui-component` only propagates that key from a
                // *single*-line field, which is the whole of why the canvas saw
                // it at all; the text soft-wraps at the label's own width, so
                // the caret breaks its lines where the committed label breaks
                // them; and the field is exactly as tall as the block it holds,
                // which is what `editor_band` places.
                //
                // Auto-grow rather than `multi_line(true)`: a plain multi-line
                // field asks for one line's height and paints however many it
                // has, so the box the band aligns would have been a line tall
                // over a paragraph. The cap is [`EDITOR_MAX_ROWS`].
                .auto_grow(1, EDITOR_MAX_ROWS)
                .placeholder(t(flow::Text::TextPlaceholder, cx))
                .default_value(seed)
        });
        self.editing = Some(TextEditor {
            target,
            input: input.clone(),
            world,
        });
        // The real inline control owns focus before this handler returns, and
        // existing text follows the editor convention of opening selected so
        // typing replaces it immediately rather than requiring a second click.
        input.update(cx, |input, cx| {
            input.set_selected_range(0..selection_end, cx);
            input.focus(window, cx);
        });
        // **And keeps it once this handler returns**, which focusing alone did
        // not buy.
        //
        // The canvas root carries `track_focus`, and GPUI answers that by
        // registering a bubble-phase `MouseDownEvent` listener of its own which
        // focuses the tracked handle — see `Interactivity::paint_mouse_listeners`
        // in the pinned gpui. Bubble listeners run in **reverse** registration
        // order, the root registers before its children paint, so that listener
        // is the *last* thing to touch the focus for the very press that opened
        // this caret: the field was focused here and the canvas took it back a
        // moment later, on the same event. `prevent_default` is the flag that
        // listener reads, and it is exactly what it is for — this handler has
        // already decided where the keyboard goes.
        //
        // Why the second click then worked, and why that is not a fix: by then
        // the field is painted and `occlude`d, so the root's hitbox is no longer
        // under the pointer and its listener does nothing. A caret that has to
        // be clicked to be typed in is a caret nobody asked for.
        //
        // Harmless on the keyboard path (`Esc`/`Enter` reach `apply_text_effect`
        // too): the flag is reset at the top of every event dispatch and no key
        // listener in this crate reads it.
        window.prevent_default();
        cx.notify();
    }

    /// **Commits what is in the editor**, through §30's one applier.
    fn commit_text_edit(
        &mut self,
        target: TextTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editing.take() else {
            return;
        };
        let text = editor.input.read(cx).value().to_string();
        // The effect's target wins over the editor's when they disagree, which
        // they cannot today — both come from the same machine transition — but
        // the effect is the one the state machine actually decided on.
        let _ = editor.target;

        let changed = self.editor.commit_text(target, &text);
        self.after_text_edit(changed, window, cx);
    }

    /// Abandons the editor. Nothing reaches the document, including for a
    /// pending element — which is what makes an escaped Text-tool gesture free.
    fn cancel_text_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.after_text_edit(false, window, cx);
    }

    /// The two things both endings do: give the canvas its focus back — or
    /// every binding scoped to it is dead, which is Phase 7's whole lesson —
    /// and repaint.
    fn after_text_edit(&mut self, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.clone().focus(window, cx);
        if changed {
            // A new or resized element has to reach the spatial index before
            // the next frame culls against it. `sync` is the per-frame call and
            // `refresh_snapshot` runs it, so this is only the notify.
            self.editor.rebuild_dirty_geometry();
        }
        cx.notify();
    }

    /// **Where an editor for `target` belongs, in world units.**
    ///
    /// `None` when the target no longer exists, which is the honest answer for
    /// a node an undo took away between the double-click and the open.
    fn text_edit_bounds(&self, target: TextTarget) -> Option<Rect> {
        match target {
            TextTarget::New(rect) => Some(rect.normalized()),
            TextTarget::Node(node) => {
                let nodes = self.editor.world().nodes();
                if !nodes.contains(node) || !nodes.is_live(node) {
                    return None;
                }
                if let Some(connector) = nodes.connector(node) {
                    Some(
                        self.boxless_label_bounds(
                            connector
                                .midpoint()
                                .rotated_about(connector.bounds().center(), nodes.angle(node)),
                        ),
                    )
                } else if *nodes.kind(node) == ElementKind::Text {
                    // A text element has no border to keep clear of, so its
                    // label is laid into its whole box — `plan_labels` says so
                    // where it is drawn and this is the same sentence.
                    Some(nodes.bounds(node))
                } else {
                    let padding = self
                        .viewport
                        .screen_to_world_length(scene::LABEL_PADDING_PIXELS);
                    Some(nodes.bounds(node).inflate(-padding))
                }
            }
            TextTarget::Edge(edge) => {
                let route = self.editor.world().route(edge)?;
                let flatten = self
                    .viewport
                    .screen_to_world_length(1.0)
                    .max(f32::MIN_POSITIVE);
                Some(
                    self.boxless_label_bounds(route.midpoint(flatten).rotated_about(
                        route.bounds().center(),
                        self.editor.world().edges().angle(edge),
                    )),
                )
            }
        }
    }

    /// **The world-space twin of [`scene::boxless_label_box`]** — the box an
    /// edge's or a connector's label is laid into, projected back so the editor
    /// opens over the same rectangle the painter will use.
    ///
    /// The two are a screen constant each, so this is the only place they have
    /// to be turned back into world units, and it is why the caret and the label
    /// cannot disagree about where the words go.
    fn boxless_label_bounds(&self, center: Vec2) -> Rect {
        let size = Vec2::new(
            self.viewport
                .screen_to_world_length(scene::EDGE_LABEL_MAX_PIXELS),
            self.viewport
                .screen_to_world_length(scene::EDGE_LABEL_BAND_PIXELS),
        );
        Rect::new(center - size * 0.5, size)
    }

    /// **How the thing being edited draws its own label**, so the field can
    /// draw it the same way.
    ///
    /// The editor used to be a control: a bordered box on the theme's
    /// background, with the theme's face at the widget's size. That is four
    /// ways for the words to move the instant a caret opens or closes — a
    /// different size, a different face, a different colour and a plate behind
    /// them — on top of the box itself, which is the thing the captain asked to
    /// be rid of. Reading the label's own style here is what makes the field
    /// invisible: what is left on screen is the label, plus a caret.
    ///
    /// The style comes from the document; the *size* is asked of the **ladder**,
    /// because that is the one property the frame changes. `render::lod`
    /// quantises a label onto the ladder before it is shaped, so the authored
    /// size times the zoom is **not** what is on screen — see
    /// [`crate::render::lod`].
    ///
    /// **It is asked of `LodPlan::font_size_for` rather than read back out of
    /// the snapshot**, and that is a consequence of the fix beside it: the
    /// snapshot now deliberately carries *no* `label_font_size` for the element
    /// the caret is open on (see `render::snapshot`'s module doc), so a scan for
    /// it would find `None` every time and the caret would open at the
    /// unquantised size — the text resizing the instant somebody double-clicks,
    /// which is exactly what this value exists to prevent. The ladder's answer
    /// is a pure function of the plan, the thresholds and the element's own
    /// step, which is what the snapshot computed anyway; asking for it directly
    /// is also O(1) rather than a scan, and right for an element the frame
    /// culled.
    ///
    /// `None` from the ladder means the label would not be shaped at all at
    /// this zoom, and then the authored size projected to the screen is the
    /// honest answer — the same fallback a brand-new element gets.
    ///
    /// The default style answers for a text element that does not exist yet,
    /// which is exactly what `commit_text` is about to seed it with.
    fn text_edit_ink(&self, target: TextTarget, cx: &App) -> EditorInk {
        let world = self.editor.world();
        let theme = cx.theme();
        let (style, angle) = match target {
            TextTarget::New(_) => (&world.settings().default_style, 0.0),
            TextTarget::Node(node) => {
                if world.nodes().contains(node) && world.node_is_live(node) {
                    (world.nodes().style(node), world.nodes().angle(node))
                } else {
                    (&world.settings().default_style, 0.0)
                }
            }
            TextTarget::Edge(edge) => {
                if world.edges().contains(edge) && world.edge_is_live(edge) {
                    (world.edges().style(edge), world.edges().angle(edge))
                } else {
                    (&world.settings().default_style, 0.0)
                }
            }
        };

        let world_size = style.font.world_size();
        let drawn = self
            .snapshot
            .lod()
            .and_then(|lod| lod.font_size_for(&self.budgets.lod, world_size));

        EditorInk {
            font_size: drawn.unwrap_or_else(|| self.viewport.world_to_screen_length(world_size)),
            color: style
                .text_color()
                .map(to_hsla)
                .unwrap_or(theme.foreground)
                .opacity(style.opacity.clamp(0.0, 1.0)),
            family: style.font.family,
            align: style.font.align,
            vertical_align: style.font.vertical_align,
            angle,
        }
    }

    /// The editor's element, positioned over whatever is being edited.
    ///
    /// Projected from world units **every frame**, which is what keeps the
    /// field on its node while the canvas is panned or zoomed underneath it.
    /// Returns a concrete `Div` rather than an `impl IntoElement`, and that is
    /// not a style choice: an opaque return type captures the `&self` borrow
    /// for as long as the element lives, and this one is built at the top of
    /// `render` and consumed at the bottom — with every other builder reading
    /// `self` in between.
    ///
    /// # Nothing here draws anything
    ///
    /// **There is no box.** No border, no fill, no corner, no plate — the whole
    /// element is a position, a key context, a hitbox and the label's own text
    /// style. What a user sees while editing is the words and a caret, sitting
    /// where the finished label sits: `Input::appearance(false)` drops
    /// `gpui-component`'s own border and background, and the padding it lays
    /// out with goes at the same time, because a box that is invisible and
    /// still six pixels wide moves the text exactly as far as a visible one
    /// did. The face, the size, the ink and both alignments come from
    /// [`FlowView::text_edit_ink`], which reads them from the element being
    /// edited — the same four values `render::scene`'s `plan_labels` and
    /// `views::nodes` paint the committed label with.
    ///
    /// The one thing left that a label does not have is the caret, and that is
    /// the point of the reference the captain drew.
    ///
    /// # It is the same shape of text, not just the same ink
    ///
    /// **The field is multi-line and it wraps** (`auto_grow`), because the
    /// label it stands in for does. A one-line field over a label that wraps
    /// onto three is not "the label plus a caret" — it is a different piece of
    /// text in a different place, which is how the two came to be a line apart
    /// on screen. Auto-grow rather than a fixed row count so the field is
    /// exactly as tall as the block it is typing, which is what
    /// [`editor_band`]'s vertical arithmetic assumes; the height is deliberately
    /// **not** set here, so `Input`'s own `h_auto` survives.
    ///
    /// **There is no floor on the band any more, on either axis.** A screen
    /// minimum was right while the field was a control — a three-pixel text box
    /// is not an editor — and is wrong for a caret whose whole contract is that
    /// the words do not move when it opens: a floor is a box that is not
    /// derived from the label's box, and a box that is not derived from the
    /// label's box wraps and aligns somewhere else. A tiny element gets a tiny
    /// caret, exactly as it gets a tiny label, and the two agree.
    fn text_editor_element(&self, fonts: &FontSet, cx: &App) -> Option<Div> {
        let editing = self.editing.as_ref()?;
        // A live element may have moved since the caret opened — an undo, a
        // resize — so the world rectangle is re-read rather than remembered.
        let world = self
            .text_edit_bounds(editing.target)
            .unwrap_or(editing.world);
        let ink = self.text_edit_ink(editing.target, cx);
        // GPUI has no transform on a general element; retaining the angle here
        // keeps the inline renderer on the same authoritative value as the
        // canvas and rich paths, ready for the framework's transform support.
        let _angle = ink.angle;
        let line = editor_line_height(ink.font_size);
        let band = editor_band(
            self.viewport.world_rect_to_screen(world),
            ink.align,
            ink.font_size,
            line,
        );

        Some(
            div()
                // **The context that lets a letter be a letter** — see
                // [`TYPING_CONTEXT`]. Without it every bare-letter binding the
                // canvas registers is on this field's dispatch path and wins,
                // because this element is a descendant of the root that
                // carries `KEY_CONTEXT`.
                .key_context(TYPING_CONTEXT)
                // **Chrome, so the press that places the caret is not also a
                // press on the canvas** — see `chrome`. Without it a click
                // inside the field reaches `EditingText + PointerDown`, which
                // commits and closes the editor a user was aiming into. It is
                // the one thing here that survives from the old box, and it is
                // behaviour rather than paint.
                .occlude()
                .absolute()
                .left(px(band.origin.x))
                .top(px(band.origin.y))
                .w(px(band.size.x))
                .h(px(band.size.y))
                // **The field is the block and the band is what it is
                // aligned in** — the second half of [`editor_band`]'s vertical
                // arithmetic, which is why the band is the label's box grown by
                // one convention's worth and why nothing below sets a height:
                // the field has to be free to be shorter than the band.
                .flex()
                .map(|it| match ink.vertical_align {
                    VerticalAlign::Top => it.items_start(),
                    VerticalAlign::Middle => it.items_center(),
                    VerticalAlign::Bottom => it.items_end(),
                })
                .child(
                    Textarea::new(&editing.input)
                        // No border, no background, no shadow, no corner.
                        .appearance(false)
                        .w_full()
                        // **Layout, not decoration.** `Input` pads itself by
                        // its size step, which is a control's padding and not a
                        // label's: left in, the first letter starts several
                        // pixels right of where the committed label starts.
                        .p_0()
                        .text_size(px(ink.font_size))
                        .text_color(ink.color)
                        .font(fonts.face(ink.family).clone())
                        .map(|it| match ink.align {
                            TextAlign::Left => it.text_left(),
                            TextAlign::Center => it.text_center(),
                            TextAlign::Right => it.text_right(),
                        })
                        .line_height(px(line)),
                ),
        )
    }
}

/// **The label's own text style, for the frame the caret is open on.**
///
/// Four values and a size, all of them read from the element being edited
/// rather than from the theme — see [`FlowView::text_edit_ink`] for why every
/// one of them had to be.
#[derive(Debug, Clone, Copy)]
struct EditorInk {
    /// Screen pixels, quantised onto the LOD ladder wherever the frame has an
    /// answer for this element.
    font_size: f32,
    color: Hsla,
    family: FontFamily,
    align: TextAlign,
    vertical_align: VerticalAlign,
    angle: f32,
}

/// One line of label text, in screen pixels.
///
/// **[`TextPrimitive::LINE_HEIGHT_RATIO`], not `gpui-component`'s.** The widget
/// lays out at `1.25rem`, which is a constant 20 px whatever the text size is —
/// fine for a control, wrong for a label, and *still* wrong once it is scaled
/// by the text size, because `render::painter` flows a committed label at 1.3.
/// A caret that used a different ratio put every line after the first on a
/// different pixel from the label it is standing in for. One number, read from
/// the painter's own model.
fn editor_line_height(font_size: f32) -> f32 {
    (font_size * TextPrimitive::LINE_HEIGHT_RATIO).max(1.0)
}

/// **The box to hand the field so its text lands on the label's own pixels**,
/// in pane-relative screen pixels.
///
/// `label` is the box `render::scene` lays the committed label into — the same
/// rectangle [`FlowView::text_edit_bounds`] projects, which is the whole reason
/// that function mirrors `plan_labels`. This is **not** that box: it is that box
/// plus the two constant differences between how `render::painter` places a
/// block of text and how a `gpui-component` `Input` places one. Both are
/// constants, so both are one arithmetic offset and neither needs a window.
///
/// # The horizontal one: wrap width against align width
///
/// The field wraps at `width - RIGHT_MARGIN` and aligns within `width` — see
/// [`EDITOR_WRAP_MARGIN_PIXELS`]. Handing it a box exactly
/// [`EDITOR_WRAP_MARGIN_PIXELS`] wider than the label's makes the *wrap* widths
/// agree, and sliding that box left by where the alignment puts the slack makes
/// the *runs* agree: `Left` keeps the left edge, `Center` splits the margin, and
/// `Right` gives all of it back. That is exactly [`TextAlign::offset`] over the
/// margin, which is why it is that call rather than three arms.
///
/// # The vertical one: two conventions for how tall a block is
///
/// `render::painter` measures a block of `n` lines as
/// `font_size + (n - 1) * line_height` — see
/// [`TextPrimitive::vertical_offset`], which is deliberate and is what keeps a
/// one-line label on the pixel §9 put it on. A text field measures the same
/// block as `n * line_height`. **The two differ by `line_height - font_size`
/// whatever `n` is**, so a box that much taller than the label's cancels the
/// difference for every `n` at once — which it has to, because the caret cannot
/// know `n` before the field has been laid out.
///
/// Growing the *box* rather than sliding it is the half that took a second go.
/// Sliding it by the same constant gets the arithmetic right and the **clamp**
/// wrong: `VerticalAlign::offset` floors its slack at zero, so a block that
/// outgrows its box starts at the box's top edge, and two boxes of different
/// heights reach that floor at different moments — a one-line label in a
/// three-pixel element was already over it, and the slide showed up as a real
/// offset in the ordinary case. With the box grown instead, the field's slack
/// and the painter's are *the same number*, so they clamp together.
///
/// # What is left over
///
/// Flexbox does not clamp at all: an item taller than its container is centred
/// on it, overflowing both ways, where the painter would have started it at the
/// top. So a label that outgrows its element is the one case where the caret and
/// the committed text disagree, by half the overflow, and only while the caret
/// is open. Stated rather than fixed: closing it needs the line count before
/// layout, which is the one thing this cannot have.
fn editor_band(label: Rect, align: TextAlign, font_size: f32, line: f32) -> Rect {
    let label = label.normalized();
    Rect::new(
        Vec2::new(
            label.origin.x - align.offset(EDITOR_WRAP_MARGIN_PIXELS, 0.0),
            label.origin.y,
        ),
        Vec2::new(
            label.size.x + EDITOR_WRAP_MARGIN_PIXELS,
            (label.size.y + line - font_size).max(0.0),
        ),
    )
}

/// **§13's clean/hand-drawn switch**, as the top-right Clean / Sketch pill.
///
/// Canvas chrome rather than a property-panel row, because it is a setting
/// of the **document**: the panel is a view of the *selection* and has no
/// row for an empty one, so a switch there would be reachable only by
/// first selecting something unrelated. It is an authoring control, not a
/// display preference, so it is not in dodo's Settings either —
/// [`DocumentSettings`](crate::models::DocumentSettings) states the
/// difference. No key binding: `commands::keys` carries none for it.
fn style_island(style: RenderStyle, view: Entity<FlowView>, cx: &App) -> impl IntoElement {
    let selected = match style {
        RenderStyle::Clean => 0,
        RenderStyle::Sketch => 1,
    };
    // The island is the frame, so the control inside it drops its own.
    palette::island(cx).occlude().p(px(2.0)).child(
        dodo_ui::segmented(
            "flow-render-style",
            [flow::Text::StyleClean, flow::Text::StyleSketch].map(|it| (t(it, cx), None)),
            selected,
            move |index, _, cx| {
                let style = match index {
                    0 => RenderStyle::Clean,
                    _ => RenderStyle::Sketch,
                };
                view.update(cx, |this, cx| this.set_render_style(style, cx));
            },
            cx,
        )
        .border_0()
        .bg(gpui_kit::transparent_black()),
    )
}

/// **The zoom pill**, bottom-right: −, the zoom as a percentage, +, and
/// Fit. The percentage is a reading of the viewport, never stored, so a
/// wheel or a pinch moves it as well.
fn zoom_island(percent: u32, view: Entity<FlowView>, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let step = |id: &'static str, icon: IconName, tip: flow::Text, steps: i32| {
        let view = view.clone();
        Button::new(id)
            .ghost()
            .xsmall()
            .size(px(24.0))
            .icon(icon)
            .text_color(theme.muted_foreground)
            .tooltip(t(tip, cx))
            .on_click(move |_, _, cx| {
                view.update(cx, |this, cx| this.zoom_steps(steps, cx));
            })
    };
    palette::island(cx)
        .occlude()
        .gap(px(2.0))
        .px(px(6.0))
        .py(px(3.0))
        .child(step(
            "flow-zoom-out",
            IconName::Minus,
            flow::Text::ZoomOut,
            -1,
        ))
        .child(
            div()
                .min_w(px(44.0))
                .text_center()
                .font_family(theme.mono_font_family.clone())
                .text_size(dodo_ui::scaled(11.0))
                .text_color(theme.muted_foreground)
                .child(t(flow::Text::ZoomPercent(percent), cx)),
        )
        .child(step("flow-zoom-in", IconName::Plus, flow::Text::ZoomIn, 1))
        .child(
            Button::new("flow-zoom-fit")
                .ghost()
                .xsmall()
                .h(px(24.0))
                .px(px(7.0))
                .text_color(theme.muted_foreground)
                .accessibility_label(t(flow::Text::ZoomToFit, cx))
                .child(
                    div()
                        .text_size(dodo_ui::scaled(11.0))
                        .child(t(flow::Text::ZoomToFit, cx)),
                )
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        this.zoom_to_fit();
                        cx.notify();
                    });
                }),
        )
}

/// How far the floating islands sit in from the pane's edges.
const ISLAND_INSET_PIXELS: f32 = 14.0;

/// The space between two floating islands.
const ISLAND_GAP_PIXELS: f32 = 8.0;

impl Focusable for FlowView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for FlowView {
    /// **Deliberately empty of work.** See the module doc: this body runs
    /// whenever anything above the canvas redraws, so everything that costs
    /// something happens in the paint closure instead.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        // A second handle for the prepaint closure: the two closures are moved
        // separately into the `canvas`, so one entity cannot serve both.
        let prepainted = cx.entity();

        self.persist_if_changed(window, cx);

        // **The one piece of frame work this body does, and it is bounded by
        // the screen.** Extraction has to happen here rather than in paint: GPUI
        // builds the element tree in `render` and paints afterwards, so a
        // snapshot extracted during paint would be a frame late for every
        // element built from it.
        //
        // That is safe against the trap the crate doc names — this body runs
        // whenever anything above the canvas redraws — because everything it
        // costs is proportional to the viewport: a 2.3 µs spatial query and a
        // walk of tens of visible elements. The heavy work stayed in paint, and
        // the *geometry* it would rebuild is now cached (§23) rather than
        // rebuilt per frame. What must never appear here is a copy of anything
        // document-sized.
        self.refresh_snapshot();

        // **The panel is a view of the document and the slider is a widget with
        // state of its own**, so the selection's opacity has to be pushed into
        // it. Guarded on the value rather than done every frame: `set_value`
        // notifies, and an unguarded notify from `render` is a repaint loop that
        // never settles. See `opacity_shown`.
        let panel = self.panel_state();
        if let Some(state) = &panel {
            let percent = state.controls.opacity_percent;
            if self.opacity_shown != Some(percent) {
                self.opacity_shown = Some(percent);
                self.opacity.update(cx, |slider, cx| {
                    slider.set_value(percent as f32, window, cx);
                });
            }
        }

        // **Resolved here as well as in paint**, and cheap the second time: the
        // rich half draws its own labels, so it needs the same three faces the
        // painter shapes with. Doing it in `render` rather than reading the
        // cached `self.fonts` is what keeps the *first* frame right — the cache
        // is filled by paint, which has not run yet.
        let fonts = self.sync_fonts(window, cx);

        // Built before the tree, because it reads the viewport and the world
        // and both are `&mut self` borrows the builder below already holds —
        // and after `sync_fonts`, because the caret now types in the label's own
        // face and that is where a face comes from.
        let editor = self.text_editor_element(&fonts, cx);

        let nodes = nodes::nodes(&self.snapshot, self.editor.world(), &fonts, cx);
        let handles = nodes::handles(&self.snapshot, cx);
        let grips = nodes::resize_grips(&self.snapshot, cx);
        let selection = nodes::selection_box(&self.snapshot, cx);
        let boards = self.board_bar(cx.entity(), cx);

        div()
            .id("flow-canvas")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_select_tool))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_group))
            .on_action(cx.listener(Self::on_ungroup))
            .on_action(cx.listener(Self::on_insert_image))
            .on_action(cx.listener(Self::on_toggle_tool_lock))
            .on_action(cx.listener(Self::on_commit_text))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .child(boards)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(
                        canvas(
                            // Prepaint: the hitbox every mouse listener gates on — it
                            // has to exist before paint, because paint is where the
                            // listeners are registered and they capture it — and §10's
                            // pictures, which have to be *laid out* here for the same
                            // structural reason: GPUI allows an element to be
                            // prepainted in this phase and in no other. They are
                            // painted in the paint closure below, at the point in the
                            // paint order the image run occupies.
                            move |bounds, window, cx| {
                                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                                let pictures = prepainted.update(cx, |this, cx| {
                                    this.prepaint_pictures(bounds, window, cx)
                                });
                                (hitbox, pictures)
                            },
                            move |bounds, (hitbox, mut pictures), window, cx| {
                                view.update(cx, |this, cx| {
                                    this.paint(bounds, &hitbox, &mut pictures, window, cx)
                                });
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    // **The rich half.** One layer above the canvas, absolutely
                    // positioned, holding tens of elements — never one per document
                    // node. See `views::nodes`.
                    .child(
                        nodes::layer()
                            .children(nodes)
                            .children(selection)
                            .children(handles)
                            .children(grips),
                    )
                    // **The floating islands** — §45's palette, the Clean / Sketch
                    // pill, the contextual property panel and the zoom pill. Chrome
                    // rather than content, so they sit above the rich layer and are
                    // laid out against the pane rather than the document: a control
                    // anchored in world space would pan away from the user.
                    //
                    // One flex column rather than four absolute boxes, so a narrow
                    // pane cannot stack two islands on top of each other. The top
                    // row centres the palette between two equal growing sides;
                    // when the palette and the pill no longer fit on one line the
                    // pill's side wraps under it, still right-aligned, and the
                    // panel below starts after whichever row is last. The column
                    // itself has no listener and so no hitbox: only the islands,
                    // each `occlude()`d, take a press away from the canvas.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .p(px(ISLAND_INSET_PIXELS))
                            .flex()
                            .flex_col()
                            .gap(px(ISLAND_GAP_PIXELS))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_wrap()
                                    .items_start()
                                    .gap(px(ISLAND_GAP_PIXELS))
                                    .child(div().flex_1())
                                    .child(palette::palette(cx.entity(), self.palette_state(), cx))
                                    .child(
                                        div().flex_1().flex().justify_end().child(style_island(
                                            self.render_style(),
                                            cx.entity(),
                                            cx,
                                        )),
                                    ),
                            )
                            // **The contextual property panel** (Phase 11), on the
                            // right under the pill. `children` rather than `child`
                            // for the same reason the caret is: a canvas with nothing
                            // selected builds no panel at all.
                            .child(div().flex_1().min_h_0().flex().justify_end().children(
                                panel.map(|state| {
                                    div()
                                        .h_full()
                                        .min_h(px(properties::PANEL_MIN_PIXELS))
                                        .child(properties::panel(
                                            cx.entity(),
                                            &state,
                                            self.prompt
                                                .as_ref()
                                                .map(|prompt| (prompt.kind, &prompt.input)),
                                            &self.opacity,
                                            &self.panel_scroll,
                                            cx,
                                        ))
                                }),
                            ))
                            .child(div().flex().justify_end().child(zoom_island(
                                self.zoom_percent(),
                                cx.entity(),
                                cx,
                            ))),
                    )
                    // **§9's caret, above everything.** `children` rather than `child`
                    // so an idle canvas builds no element at all — text editing costs
                    // one `Option` when nobody is typing.
                    .children(editor),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ElementKind;
    use crate::render::painter::to_hsla;
    use gpui_kit::{Entity, EntityInputHandler as _, TestAppContext, VisualTestContext};

    /// A canvas on a test window, with no disk store behind it.
    fn mount(cx: &mut TestAppContext) -> (Entity<FlowView>, VisualTestContext) {
        cx.update(gpui_kit::component::init);
        let opening = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                cx.new(|cx| FlowView::new_unpersisted(window, cx))
            })
        });
        let window = cx.foreground_executor().block_test(opening).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let view: Entity<FlowView> = window.root(&mut cx).unwrap();
        cx.run_until_parked();
        (view, cx)
    }

    /// A readable label size for the placement tests below, and the line
    /// height the painter would flow it at.
    const SAMPLE_SIZE: f32 = 16.0;

    /// Where `render::painter` actually puts the first line of a block of
    /// `lines` label lines inside `box`, restated here as the thing
    /// [`editor_band`] has to agree with.
    ///
    /// It is [`TextPrimitive::vertical_offset`] folded into
    /// `plan_labels`'s origin — `origin.y + lift` — with the two halves
    /// cancelling down to one `VerticalAlign::offset` over the block. Written
    /// out rather than called so the test states the target independently of
    /// the code under test.
    fn painted_block_top(body: Rect, align: VerticalAlign, font_size: f32, lines: u32) -> f32 {
        let line = editor_line_height(font_size);
        let block = font_size + (lines.saturating_sub(1)) as f32 * line;
        body.origin.y + align.offset(body.size.y, block)
    }

    /// **The caret's text lands on the label's own pixels, for any number of
    /// lines and any vertical alignment.**
    ///
    /// This is the whole of `editor_band`'s vertical half. The field measures a
    /// block of `n` lines as `n * line_height`; the painter measures the same
    /// block as `font_size + (n - 1) * line_height`
    /// ([`TextPrimitive::vertical_offset`]). The two differ by a constant, so
    /// one offset places the field's box so that both put the first line on the
    /// same pixel — and it has to hold for every `n`, because the caret cannot
    /// know `n` before the field is laid out.
    #[test]
    fn the_caret_puts_its_first_line_where_the_painter_puts_the_label_s() {
        // Tall enough that neither `VerticalAlign::offset` clamps — the clamp
        // divergence is the one residual `editor_band`'s doc records.
        let body = Rect::new(Vec2::new(40.0, 100.0), Vec2::new(300.0, 400.0));
        let line = editor_line_height(SAMPLE_SIZE);

        for align in VerticalAlign::ALL {
            let band = editor_band(body, TextAlign::Left, SAMPLE_SIZE, line);
            for lines in 1..=6u32 {
                // Where the field puts its block: flexbox aligns a child of
                // `lines * line` inside the band.
                let field = band.origin.y + align.offset(band.size.y, lines as f32 * line);
                let painted = painted_block_top(body, *align, SAMPLE_SIZE, lines);
                assert!(
                    (field - painted).abs() < 1e-3,
                    "{} at {lines} line(s): the caret drew at {field} and the \
                     painter draws at {painted}",
                    align.name()
                );
            }
        }
    }

    /// **And it wraps and aligns on the label's box, not on its own.**
    ///
    /// `gpui-component`'s field breaks its lines at `width -
    /// RIGHT_MARGIN` and aligns them within `width` — two numbers where the
    /// painter has one. Both have to come out as the label's box or the caret
    /// re-wraps the text the moment it opens, which is the other half of the
    /// captain's doubled line.
    #[test]
    fn the_editor_wraps_and_aligns_on_the_label_s_box() {
        let body = Rect::new(Vec2::new(40.0, 100.0), Vec2::new(300.0, 90.0));
        let line = editor_line_height(SAMPLE_SIZE);

        for align in TextAlign::ALL {
            let band = editor_band(body, *align, SAMPLE_SIZE, line);

            assert!(
                (band.size.x - EDITOR_WRAP_MARGIN_PIXELS - body.size.x).abs() < 1e-3,
                "{} wraps at {} rather than at the label's {}",
                align.name(),
                band.size.x - EDITOR_WRAP_MARGIN_PIXELS,
                body.size.x
            );

            // A run of any width lands on the same pixel either way: the field
            // aligns it in `band.size.x` and the painter in `body.size.x`.
            for run in [0.0, 40.0, 299.0, 300.0] {
                let field = band.origin.x + align.offset(band.size.x, run);
                let painted = body.origin.x + align.offset(body.size.x, run);
                assert!(
                    (field - painted).abs() < 1e-3,
                    "{} at a {run}px run: the caret drew at {field} and the \
                     painter draws at {painted}",
                    align.name()
                );
            }
        }
    }

    /// **The band is the label's box, with no floor of its own.**
    ///
    /// A screen minimum was right while the field was a control and is wrong
    /// for a caret: a box that is not the label's box wraps and aligns
    /// somewhere else, so a floor *is* the text moving when the caret opens.
    /// A sliver gets a sliver, exactly as it gets a sliver of a label.
    #[test]
    fn the_band_takes_its_size_from_the_label_and_nothing_else() {
        let sliver = Rect::new(Vec2::new(10.0, 10.0), Vec2::new(4.0, 3.0));
        let line = editor_line_height(SAMPLE_SIZE);
        let band = editor_band(sliver, TextAlign::Left, SAMPLE_SIZE, line);

        assert_eq!(band.size.x, sliver.size.x + EDITOR_WRAP_MARGIN_PIXELS);
        assert_eq!(band.size.y, sliver.size.y + line - SAMPLE_SIZE);
        // The band is never *moved*: growing it is what cancels the two block
        // conventions, and it is why the field's slack and the painter's reach
        // the clamp at the same moment rather than a lead apart.
        assert_eq!(band.origin.y, sliver.origin.y);

        // Which is the point: one line of 16px text does not fit a 3px element,
        // so both clamp, and both start on the element's top edge.
        for align in VerticalAlign::ALL {
            assert_eq!(
                align.offset(band.size.y, line),
                align.offset(sliver.size.y, SAMPLE_SIZE),
                "{} clamps differently for the caret than for the painter",
                align.name()
            );
        }
    }

    /// **The line height is the painter's, and it tracks the zoom.**
    ///
    /// `gpui-component` lays a field out at `1.25rem` — a constant 20 px — and
    /// the painter flows a label at `1.3 × font_size`. A caret on the widget's
    /// number put every line after the first on a different pixel from the
    /// label it stands in for.
    #[test]
    fn the_caret_flows_its_lines_at_the_painter_s_line_height() {
        assert_eq!(
            editor_line_height(20.0),
            20.0 * TextPrimitive::LINE_HEIGHT_RATIO
        );
        assert!(editor_line_height(40.0) > editor_line_height(10.0));
        assert!(editor_line_height(0.0) > 0.0);
    }

    /// **§9's caret has to arrive holding the keyboard, with a selection.**
    ///
    /// The field was focused *before* it was stored on the view, and its
    /// selection was never set, so a double-click left an empty caret at offset
    /// zero: the user typed and watched their keystrokes go somewhere else,
    /// then clicked a second time and it worked. Both halves are asserted here,
    /// on the two kinds that were also losing their labels, and driven through
    /// the real machine transition and the real effect handler so it cannot
    /// pass by calling something the double-click path does not.
    #[gpui_kit::test]
    fn a_double_click_opens_an_editor_that_already_owns_the_keyboard(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);

        for kind in [
            ElementKind::Shape(crate::models::ShapeKind::Rectangle),
            ElementKind::Linear(crate::models::LinearKind::Arrow),
        ] {
            view.update_in(&mut cx, |this, window, cx| {
                let node = this
                    .editor
                    .apply(crate::commands::EditCommand::AddNodes(vec![
                        crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                            crate::models::ElementId::NONE,
                            kind.clone(),
                            Vec2::new(120.0, 120.0),
                            Vec2::new(200.0, 80.0),
                        )),
                    ]))
                    .expect("adding a node cannot fail")
                    .added_nodes[0];
                this.editor.commit_text(TextTarget::Node(node), "seeded");
                this.refresh_snapshot();

                let effect = this.interaction.handle(InteractionEvent::DoubleClick {
                    world: this.editor.world().nodes().bounds(node).center(),
                    target: PointerTarget::Node(node),
                });
                assert_eq!(
                    effect,
                    InteractionEffect::BeginTextEdit(TextTarget::Node(node)),
                    "{kind:?} did not open a caret",
                );
                assert!(this.apply_text_effect(effect, window, cx));

                let editing = this.editing.as_ref().expect("an editor is open");
                assert_eq!(editing.target, TextTarget::Node(node));
                assert!(
                    editing.input.focus_handle(cx).is_focused(window),
                    "{kind:?}: the inline editor does not hold the keyboard",
                );
                assert_eq!(
                    editing.input.read(cx).selected_range(),
                    0.."seeded".len(),
                    "{kind:?}: typing would not replace the existing label",
                );
                assert!(
                    !this.focus_handle.is_focused(window),
                    "{kind:?}: the canvas kept the keyboard",
                );

                // And the box it is drawn in is the element's own: an arrow's
                // is its segment midpoint, not a rectangle it does not have.
                let bounds = this
                    .text_edit_bounds(TextTarget::Node(node))
                    .expect("a live element has editor bounds");
                let expected = match this.editor.world().nodes().connector(node) {
                    Some(connector) => connector.midpoint(),
                    None => this.editor.world().nodes().bounds(node).center(),
                };
                assert!(
                    (bounds.center() - expected).length() < 1e-3,
                    "{kind:?}: the editor opened at {:?} rather than {expected:?}",
                    bounds.center(),
                );

                // Closed the way a click outside closes it: the machine leaves
                // `EditingText` first and the effect it returns carries the
                // target, so the next double-click is answerable again.
                let effect = this.interaction.handle(InteractionEvent::FinishTextEdit);
                assert!(this.apply_text_effect(effect, window, cx));
                assert!(this.editing.is_none());
                assert_eq!(
                    this.editor.text_of(TextTarget::Node(node)),
                    Some("seeded"),
                    "the committed label did not reach the document",
                );
            });
        }
    }

    /// **And still owns it once the press it arrived on is over** — which is
    /// a different claim from the one above, and the one the captain was
    /// actually failing.
    ///
    /// The canvas root carries `track_focus`, and GPUI answers that with a
    /// bubble-phase `MouseDownEvent` listener of its own that focuses the
    /// tracked handle. Bubble listeners run in *reverse* registration order and
    /// the root registers before its children paint, so that listener is the
    /// **last** thing to touch the focus on the very press that opened the
    /// caret: `begin_text_edit` focused the field and the canvas took it back a
    /// moment later, on the same event. The test above cannot see that — it
    /// calls the effect handler directly, so nothing else on the event runs.
    /// This one dispatches the real press.
    ///
    /// **Why the second press by hand rather than through `simulate_event`.**
    /// A focused `gpui_kit::component::Input` cannot be *painted* on a test window:
    /// its render asks the platform window for an `NSView` to hang the content
    /// type on, and GPUI's test window answers that with `unimplemented!`.
    /// `simulate_event` draws before it returns, so the assertion has to happen
    /// on the dispatch — which is where the focus was being taken anyway — and
    /// the caret has to be closed again before the frame that follows.
    /// `Window::dispatch_event` is the same call `simulate_event` makes.
    ///
    /// What is asserted is the focus, not a keystroke, and that is the whole
    /// chain: GPUI routes a keystroke to the focused handle, so a field that
    /// holds the focus when the press is over is a field the next keystroke
    /// reaches.
    #[gpui_kit::test]
    fn the_press_that_opens_a_caret_does_not_hand_the_keyboard_back(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);

        // Away from the palette and the property panel, both of which block the
        // press underneath them (Phase 12.5) — a node under either of them is
        // testing the chrome rather than the caret.
        let node = view.update_in(&mut cx, |this, _window, _cx| {
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Diamond),
                        Vec2::new(500.0, 400.0),
                        Vec2::new(200.0, 80.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.refresh_snapshot();
            node
        });
        cx.run_until_parked();

        let position = view.update(&mut cx, |this, _cx| {
            let screen = this
                .viewport
                .world_to_screen(this.editor.world().nodes().bounds(node).center());
            gpui_kit::point(px(screen.x), px(screen.y))
        });

        // The hitbox every canvas listener gates on is answered from the hit
        // test, and the hit test is recomputed on a move.
        cx.simulate_mouse_move(position, None, gpui_kit::Modifiers::default());
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: gpui_kit::Modifiers::default(),
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            modifiers: gpui_kit::Modifiers::default(),
            button: MouseButton::Left,
            click_count: 1,
        });

        cx.update(|window, cx| {
            window.dispatch_event(
                gpui_kit::PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    modifiers: gpui_kit::Modifiers::default(),
                    button: MouseButton::Left,
                    // The platform's count, which is the only thing that knows
                    // this machine's double-click interval.
                    click_count: 2,
                    first_mouse: false,
                }),
                cx,
            );

            view.update(cx, |this, cx| {
                let editing = this
                    .editing
                    .as_ref()
                    .expect("the double-click opened no caret");
                assert_eq!(editing.target, TextTarget::Node(node));
                assert!(
                    editing.input.focus_handle(cx).is_focused(window),
                    "the canvas took the keyboard back on the press that opened the caret",
                );
                assert!(
                    !this.focus_handle.is_focused(window),
                    "the canvas is focused, so the next letter is a tool binding",
                );

                // Typed through the same call the platform's input handler
                // makes, then committed the way a click away commits: the point
                // is that the words reach the document, not that GPUI can
                // deliver a keystroke.
                editing.input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "Duan", window, cx);
                });
            });

            // Closed inside this same update, before the frame that follows it:
            // see the note above about painting a focused field.
            view.update(cx, |this, cx| {
                let effect = this.interaction.handle(InteractionEvent::FinishTextEdit);
                assert!(this.apply_text_effect(effect, window, cx));
            });
        });
        cx.run_until_parked();

        view.update(&mut cx, |this, _cx| {
            assert!(this.editing.is_none());
            assert_eq!(this.editor.text_of(TextTarget::Node(node)), Some("Duan"));
        });
    }

    /// **`Enter` no longer ends an edit, and `Escape` still does.**
    ///
    /// `Enter` was never a binding: a *single-line* `gpui-component` `Input`
    /// declines that key with `cx.propagate()`, so it fell through to the
    /// canvas's raw key handler, which turned it into `FinishTextEdit`. §9's
    /// caret is a paragraph field now — the key belongs to the field, which
    /// inserts a line break and keeps it — so the fall-through has to go, or a
    /// path where the field *does* propagate (a context menu is open) would
    /// still commit behind the user's back.
    ///
    /// Driven through the real handler with a real event, on both keys,
    /// because either one alone is passed by a mistake: deleting the whole
    /// block satisfies the first assertion and the bug satisfied the second.
    #[gpui_kit::test]
    fn enter_leaves_the_caret_open_and_escape_still_closes_it(cx: &mut TestAppContext) {
        fn press(key: &'static str) -> KeyDownEvent {
            KeyDownEvent {
                keystroke: gpui_kit::Keystroke::parse(key).expect("a real keystroke"),
                is_held: false,
                prefer_character_input: false,
            }
        }

        let (view, mut cx) = mount(cx);
        let node = view.update_in(&mut cx, |this, _window, _cx| {
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Diamond),
                        Vec2::new(500.0, 400.0),
                        Vec2::new(200.0, 80.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.refresh_snapshot();
            node
        });
        cx.run_until_parked();

        let target = TextTarget::Node(node);
        view.update_in(&mut cx, |this, window, cx| {
            // Through the machine, because `Escape` is answered by the machine:
            // opening the caret behind its back leaves it in a state where
            // `Cancel` means nothing.
            let effect = this.interaction.handle(InteractionEvent::DoubleClick {
                world: this.editor.world().nodes().bounds(node).center(),
                target: PointerTarget::Node(node),
            });
            assert!(this.apply_text_effect(effect, window, cx));
            assert!(this.editing.is_some(), "the caret did not open");

            this.on_key_down(&press("enter"), window, cx);
            assert!(
                this.editing.is_some(),
                "`Enter` closed the caret, so the line break a person typed \
                 finished the label instead"
            );
            assert_eq!(
                this.editor.text_of(target),
                None,
                "`Enter` committed the label as well"
            );

            this.on_key_down(&press("escape"), window, cx);
            assert!(
                this.editing.is_none(),
                "`Escape` no longer abandons the edit"
            );
        });
    }

    /// **The caret's field is built in the mode that turns `Enter` into a line
    /// break**, which is the whole of "Enter inserts a newline" on this side of
    /// the boundary.
    ///
    /// The insertion itself is `gpui-component`'s, in `InputState::enter`:
    /// `insert_newline = self.mode.is_multi_line() && (!self.submit_on_enter ||
    /// action.shift)`, and `submit_on_enter` defaults to `false`. One builder
    /// call decides it, and dropping that call is silent — the field simply
    /// goes back to swallowing paragraphs.
    ///
    /// The mode is not readable from outside the widget, so this asks the
    /// question the only way a public API can: a single-line field and this one
    /// must not answer `set_value` the same way. They do not — `reset_selection`
    /// parks the caret at the end of a single-line field and at the start of a
    /// multi-line one — and a build where they *did* would be a build where the
    /// two are the same kind of field, which is exactly what this is guarding
    /// against.
    #[gpui_kit::test]
    fn the_caret_types_into_a_paragraph_field(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);
        let node = view.update_in(&mut cx, |this, _window, _cx| {
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Diamond),
                        Vec2::new(500.0, 400.0),
                        Vec2::new(200.0, 80.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.refresh_snapshot();
            node
        });
        cx.run_until_parked();

        view.update_in(&mut cx, |this, window, cx| {
            this.begin_text_edit(TextTarget::Node(node), window, cx);
            let caret = this
                .editing
                .as_ref()
                .expect("the caret did not open")
                .input
                .clone();

            // A plain one, for the comparison to be against something rather
            // than against a remembered number.
            let single = cx.new(|cx| InputState::new(window, cx));

            let caret_range = caret.update(cx, |state, cx| {
                state.set_value("one\ntwo", window, cx);
                state.selected_range()
            });
            let single_range = single.update(cx, |state, cx| {
                state.set_value("one\ntwo", window, cx);
                state.selected_range()
            });

            assert_ne!(
                caret_range, single_range,
                "the caret's field behaves exactly like a single-line one, so \
                 `Enter` in it escapes to the canvas instead of breaking the line"
            );

            // And the text itself survives, which a single-line field is under
            // no obligation to promise.
            assert_eq!(caret.read(cx).value().as_ref(), "one\ntwo");

            this.cancel_text_edit(window, cx);
        });
    }

    /// macOS reports `NSEvent.magnification` as a relative factor, so a zero
    /// delta must be the identity — a pinch that reported nothing must not
    /// move the zoom.
    #[test]
    fn a_zero_pinch_delta_changes_nothing() {
        assert_eq!(pinch_factor(0.0), 1.0);
    }

    #[test]
    fn a_pinch_apart_zooms_in_and_together_zooms_out() {
        assert!(pinch_factor(0.1) > 1.0);
        assert!(pinch_factor(-0.1) < 1.0);
    }

    /// A malformed or hostile delta must not be able to send the zoom to zero
    /// or to infinity in one event; the viewport clamps too, but a NaN would
    /// get past that.
    #[test]
    fn an_absurd_pinch_delta_is_clamped() {
        assert_eq!(pinch_factor(-5.0), 0.1);
        assert_eq!(pinch_factor(100.0), 10.0);
    }

    /// One line of wheel travel is one zoom notch, and the two directions are
    /// exact reciprocals — so zooming in and back out returns to where it
    /// started rather than drifting.
    #[test]
    fn wheel_zoom_is_geometric_and_reversible() {
        let up = wheel_zoom_factor(SCROLL_LINE_HEIGHT);
        let down = wheel_zoom_factor(-SCROLL_LINE_HEIGHT);

        assert!((up - Viewport::ZOOM_STEP).abs() < 1e-5);
        assert!((up * down - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_wheel_at_rest_does_not_zoom() {
        assert!((wheel_zoom_factor(0.0) - 1.0).abs() < 1e-6);
    }

    /// Cursor-anchored zoom, end to end through the same call the pinch handler
    /// makes: the world point under the pointer must not move. The formula
    /// lives in `Viewport` (§22) and this is the proof that the view uses it
    /// rather than its own.
    #[test]
    fn zooming_by_a_wheel_notch_keeps_the_world_under_the_cursor() {
        let mut viewport = Viewport::new(Vec2::new(37.0, -12.0), 1.0, Vec2::new(1440.0, 900.0));
        let anchor = Vec2::new(300.0, 640.0);
        let before = viewport.screen_to_world(anchor);

        viewport.zoom_by(anchor, wheel_zoom_factor(SCROLL_LINE_HEIGHT));
        let after = viewport.screen_to_world(anchor);

        assert!((after - before).length() < 1e-3, "{before:?} -> {after:?}");
    }

    #[test]
    fn only_the_three_real_buttons_reach_the_state_machine() {
        assert_eq!(
            to_pointer_button(MouseButton::Left),
            Some(PointerButton::Left)
        );
        assert_eq!(
            to_pointer_button(MouseButton::Middle),
            Some(PointerButton::Middle)
        );
        assert_eq!(
            to_pointer_button(MouseButton::Right),
            Some(PointerButton::Right)
        );
        assert_eq!(
            to_pointer_button(MouseButton::Navigate(gpui_kit::NavigationDirection::Back)),
            None
        );
    }

    #[test]
    fn a_theme_colour_survives_the_round_trip_across_the_boundary() {
        let original = Color::rgba(0.3, 0.6, 0.9, 0.5);
        let round_tripped = from_hsla(to_hsla(original));

        assert!((round_tripped.r - original.r).abs() < 1e-3);
        assert!((round_tripped.g - original.g).abs() < 1e-3);
        assert!((round_tripped.b - original.b).abs() < 1e-3);
        assert!((round_tripped.a - original.a).abs() < 1e-3);
    }

    /// A full-height layout carrier must not turn the empty strip below a
    /// content-sized property card into an invisible input shield.
    #[gpui_kit::test]
    fn the_pane_below_the_property_card_still_receives_canvas_presses(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);
        cx.update(|window, _| window.resize(gpui_kit::size(px(900.0), px(1200.0))));

        view.update_in(&mut cx, |this, _window, cx| {
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Rectangle),
                        Vec2::new(500.0, 300.0),
                        Vec2::new(160.0, 80.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.editor.select_only(Some(node));
            cx.notify();
        });
        cx.run_until_parked();

        let card = cx
            .debug_bounds("flow-properties-card")
            .expect("the selected node draws a property card");
        let position = gpui_kit::point(card.left() + px(40.0), card.bottom() + px(40.0));
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            position.y < viewport.height,
            "the test needs canvas below the card"
        );

        cx.simulate_mouse_move(position, None, gpui_kit::Modifiers::default());
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: gpui_kit::Modifiers::default(),
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        });

        view.update(&mut cx, |this, _cx| {
            assert!(
                matches!(
                    this.interaction.state(),
                    crate::interaction::InteractionState::BoxSelecting { .. }
                ),
                "the panel's full-height layout column swallowed a canvas press below the card",
            );
        });
        cx.simulate_event(MouseUpEvent {
            position,
            modifiers: gpui_kit::Modifiers::default(),
            button: MouseButton::Left,
            click_count: 1,
        });
    }

    /// **A shape drawn on a freshly created board paints a body**, not just a
    /// selection box.
    ///
    /// The regression: `load_board_document` replaced the whole viewport with
    /// the board's — zero-sized for a new board — while `self.pane` kept its
    /// measured value, so `sync_pane` (which only re-applies on a *change*)
    /// never restored the size. The visibility query then saw an empty viewport
    /// and extracted no node body, while the selection box still drew from the
    /// selection: handles with nothing under them.
    #[gpui_kit::test]
    fn a_shape_drawn_on_a_new_board_is_extracted_as_a_painted_body(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);
        cx.update(|window, _| window.resize(gpui_kit::size(px(900.0), px(1200.0))));
        cx.run_until_parked();

        view.update(&mut cx, |this, _cx| {
            this.create_board();
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Rectangle),
                        Vec2::new(200.0, 200.0),
                        Vec2::new(160.0, 80.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.refresh_snapshot();

            let painted = this.snapshot.rich().iter().any(|rich| rich.node == node)
                || this
                    .snapshot
                    .canvas()
                    .iter()
                    .any(|canvas| canvas.node == node);
            assert!(
                painted,
                "a node drawn on a new board must reach the paint plan, not just its handles",
            );
        });
    }

    /// Every overlay this view stacks over the canvas, as `(file, source,
    /// builder)` — the function whose *outermost* element is the overlay.
    ///
    /// Listed by hand and read with `include_str!` for the same reason
    /// `lib.rs`'s `PURE_FILES` is: compile-time, so an overlay added and
    /// forgotten here is a visible omission in a diff.
    const OVERLAY_BUILDERS: &[(&str, &str, &str)] = &[
        (
            "views/palette.rs",
            include_str!("palette.rs"),
            "pub fn palette(",
        ),
        (
            "views/properties.rs",
            include_str!("properties.rs"),
            "pub fn panel(",
        ),
        (
            "views/flow.rs",
            include_str!("flow.rs"),
            "fn text_editor_element(",
        ),
        ("views/flow.rs", include_str!("flow.rs"), "fn style_island("),
        ("views/flow.rs", include_str!("flow.rs"), "fn zoom_island("),
    ];

    /// The body of `needle`'s function: from its signature to the first line
    /// that closes it at column zero.
    fn body_of<'a>(source: &'a str, needle: &str) -> &'a str {
        let start = source
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} is not in this file any more"));
        let rest = &source[start..];
        let end = rest.find("\n}\n").unwrap_or(rest.len());
        &rest[..end]
    }

    /// **Every overlay the canvas draws over itself must block the press.**
    ///
    /// The mechanism is in this file's module doc: GPUI's hit test keeps every
    /// hitbox under the pointer, front to back, until one of them blocks — so
    /// an overlay built from a plain `div()` lets the press through to the
    /// canvas underneath, which reads it as a gesture on the document. That
    /// cost a palette press a spurious rectangle and a panel press its own
    /// selection.
    ///
    /// **This is a source assertion, and that is deliberate rather than lazy.**
    /// Whether two hitboxes occlude is a fact about a painted frame; every test
    /// in this crate is windowless, and the crate doc explains why that is
    /// worth keeping. What can be checked without a window is whether each
    /// overlay still *declares* the blocking behaviour, which is exactly the
    /// line that was missing — the same trade `lib.rs`'s
    /// `the_pure_layers_name_no_ui_framework` and dodo's own `i18n_lint` make.
    #[test]
    fn every_overlay_the_canvas_draws_over_itself_blocks_the_press() {
        for (path, source, builder) in OVERLAY_BUILDERS {
            assert!(
                body_of(source, builder).contains(".occlude()"),
                "{path}'s `{builder}` builds an overlay over the canvas without \
                 `.occlude()`, so one press on it is also delivered to the canvas \
                 underneath — see this module's doc"
            );
        }
    }

    /// **The rich half draws its own labels, and must read every text
    /// property the canvas half reads.**
    ///
    /// A rectangle at working zoom is a `RichNode` — a GPUI element — so this
    /// is the renderer a person is looking at while they use the four text
    /// rows. Phase 12.5 caught exactly this shape once already: the element
    /// painted its body from the *theme*, so the whole property panel wrote
    /// fields nothing on screen read, and the report came back as "the
    /// properties only work in sketch mode". A label is the same trap with a
    /// second renderer.
    ///
    /// **A source assertion, for the reason
    /// [`every_overlay_the_canvas_draws_over_itself_blocks_the_press`] gives**:
    /// what colour a `div` drew its text in is a fact about a painted frame,
    /// and this crate buys no windowed harness to read one. What is checkable
    /// with no window is whether the element still *asks* for each property —
    /// which is precisely the line that goes missing. `render::scene`'s
    /// `a_label_is_drawn_in_its_elements_stroke_colour_and_follows_a_change`
    /// and `the_alignment_rows_move_a_label_inside_its_element` assert the
    /// canvas half properly, on the frame.
    #[test]
    fn the_rich_half_reads_every_text_property_the_canvas_half_does() {
        let body = body_of(include_str!("nodes.rs"), "fn decorated(");

        for (property, needle) in [
            ("the element's stroke colour", "text_color()"),
            ("the font family", "fonts.face(font.family)"),
            ("the text alignment", "font.align"),
            ("the vertical alignment", "font.vertical_align"),
            ("the authored size", "rich.label_font_size"),
        ] {
            assert!(
                body.contains(needle),
                "views/nodes.rs draws a rich node's label without reading {property} \
                 (`{needle}`), so that row is dead at working zoom and alive when \
                 you zoom out — see this test's doc"
            );
        }
    }

    /// **The inline editor is not a control, and must not paint like one.**
    ///
    /// The captain's reference is a diamond with the word in it and a caret
    /// after the word — nothing else. What was there was a bordered box on the
    /// theme's background with the theme's corner radius, so every label a
    /// person edited grew an input frame around it, and the frame's padding
    /// moved the words as well as covering them.
    ///
    /// **A source assertion, for the reason
    /// [`every_overlay_the_canvas_draws_over_itself_blocks_the_press`] gives**:
    /// whether a pixel was painted is a fact about a frame, and this crate buys
    /// no windowed harness to read one. What is checkable with no window is
    /// whether the element still *asks* for a box — which is exactly the set of
    /// lines that were there. The two positive needles matter as much as the
    /// five negative ones: `gpui-component`'s `Input` paints its own border and
    /// background unless `appearance(false)` says otherwise, and pads itself by
    /// its size step unless the style overrides it, so dropping the wrapper's
    /// chrome alone would have left the widget's.
    #[test]
    fn the_inline_editor_draws_no_box_around_the_label() {
        let body = body_of(include_str!("flow.rs"), "fn text_editor_element(");

        for (chrome, needle) in [
            ("a background", ".bg("),
            ("a border", ".border_1()"),
            ("a border colour", ".border_color("),
            ("a corner radius", ".rounded("),
            ("a shadow", ".shadow"),
        ] {
            assert!(
                !body.contains(needle),
                "the inline editor draws {chrome} (`{needle}`) around the label —                  while editing there must be nothing on screen but the words and                  a caret, in the label's own ink"
            );
        }

        for (reason, needle) in [
            (
                "gpui-component's own border and background",
                ".appearance(false)",
            ),
            ("the widget's padding, which moves the words", ".p_0()"),
        ] {
            assert!(
                body.contains(needle),
                "the inline editor does not turn off {reason} (`{needle}`), so the                  box is only half gone — see this test's doc"
            );
        }
    }

    /// **And it types in the label's own ink, face, size and alignment.**
    ///
    /// The other half of the same defect. A box that has been made invisible
    /// still moves the text if the text is a different size, a different face
    /// or a different colour from the label underneath it — "no chrome" and
    /// "nothing jumps when editing starts" are one requirement, not two.
    ///
    /// Driven on a real window because the ink is read from the theme as well
    /// as from the document, and asserted against the same five values
    /// `views::nodes` and `render::scene`'s `plan_labels` paint a committed
    /// label with.
    #[gpui_kit::test]
    fn the_caret_types_in_the_labels_own_ink(cx: &mut TestAppContext) {
        let (view, mut cx) = mount(cx);

        let mut style = crate::models::ElementStyle::default();
        style.stroke.color = Some(Color::rgba(0.9, 0.55, 0.1, 1.0));
        style.font.family = FontFamily::HandDrawn;
        style.font.size = crate::models::FontSize::Large;
        style.font.align = TextAlign::Center;
        style.font.vertical_align = VerticalAlign::Bottom;

        view.update_in(&mut cx, |this, _window, cx| {
            let mut spec = crate::runtime::NodeSpec::new(
                crate::models::ElementId::NONE,
                ElementKind::Shape(crate::models::ShapeKind::Diamond),
                Vec2::new(400.0, 300.0),
                Vec2::new(220.0, 140.0),
            );
            spec.style = style.clone();
            let node = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(spec),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.editor.commit_text(TextTarget::Node(node), "Duan");
            // A *first* label is centred on the element it labels, so the two
            // alignment rows are set afterwards — the way the panel sets them,
            // through the one applier — rather than seeded and overwritten.
            this.editor.select_only(Some(node));
            assert!(this.editor.restyle_selection(|style| {
                style.font.align = TextAlign::Center;
                style.font.vertical_align = VerticalAlign::Bottom;
            }));
            this.refresh_snapshot();

            let ink = this.text_edit_ink(TextTarget::Node(node), cx);
            assert_eq!(ink.family, FontFamily::HandDrawn);
            assert_eq!(ink.align, TextAlign::Center);
            assert_eq!(ink.vertical_align, VerticalAlign::Bottom);
            assert_eq!(
                ink.color,
                to_hsla(style.stroke.color.expect("a stroke colour")),
                "the caret would type in the theme's foreground rather than the                  label's ink",
            );

            // **The size the frame shaped the label at**, not the authored one
            // times the zoom: `render::lod` quantises a label onto the ladder,
            // so those two are different numbers at most zooms.
            let drawn = this
                .snapshot
                .rich()
                .iter()
                .find(|rich| rich.node == node)
                .and_then(|rich| rich.label_font_size)
                .or_else(|| {
                    this.snapshot
                        .canvas()
                        .iter()
                        .find(|canvas| canvas.node == node)
                        .and_then(|canvas| canvas.label_font_size)
                })
                .expect("a labelled node on screen is shaped at some size");
            assert_eq!(ink.font_size, drawn);

            // A label the frame has not shaped falls back to the authored size
            // at this zoom, which is what it will be drawn at once it has one.
            let bare = this
                .editor
                .apply(crate::commands::EditCommand::AddNodes(vec![
                    crate::commands::NodeDraft::new(crate::runtime::NodeSpec::new(
                        crate::models::ElementId::NONE,
                        ElementKind::Shape(crate::models::ShapeKind::Rectangle),
                        Vec2::new(900.0, 300.0),
                        Vec2::new(120.0, 60.0),
                    )),
                ]))
                .expect("adding a node cannot fail")
                .added_nodes[0];
            this.refresh_snapshot();
            let ink = this.text_edit_ink(TextTarget::Node(bare), cx);
            assert_eq!(
                ink.font_size,
                this.viewport.world_to_screen_length(
                    this.editor.world().nodes().style(bare).font.world_size()
                )
            );
        });
    }

    /// **Every text field the canvas opens must establish [`TYPING_CONTEXT`].**
    ///
    /// The other half of `views::keymap`'s
    /// `no_canvas_binding_survives_a_text_field_inside_the_canvas`: that test
    /// proves the bindings are dead *given* the context, and this one proves
    /// the fields still declare it. Neither is worth much alone — with the
    /// predicate and no context the letters are eaten again, and with the
    /// context and no predicate nothing changes at all.
    #[test]
    fn every_text_field_inside_the_canvas_establishes_the_typing_context() {
        let fields: &[(&str, &str, &str)] = &[
            (
                "views/flow.rs",
                include_str!("flow.rs"),
                "fn text_editor_element(",
            ),
            (
                "views/properties.rs",
                include_str!("properties.rs"),
                "fn prompt_row(",
            ),
        ];

        for (path, source, builder) in fields {
            assert!(
                body_of(source, builder).contains("key_context(TYPING_CONTEXT)"),
                "{path}'s `{builder}` opens a text field inside the canvas without \
                 `key_context(TYPING_CONTEXT)`, so every bare-letter binding the \
                 canvas registers is still live over it — see `TYPING_CONTEXT`"
            );
        }
    }
}
