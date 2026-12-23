//! **The tool palette** (§45): the strip that lets a user say what the next
//! press means.
//!
//! # Why this exists at all, which is the interesting part
//!
//! §45 was folded into Phase 2's interaction state machine and never given a
//! home. Seven phases later the canvas could pan, zoom, drag, select, connect,
//! simplify, sketch and undo, and **a user still could not create a single
//! element**. Nothing was broken; there was simply no control that said "now I
//! am drawing a rectangle", and no test could have noticed because no test
//! asks what a person can accomplish. It was found by opening the window.
//!
//! # The glyphs are drawn by the canvas's own outline builders
//!
//! Each button paints its tool's shape through
//! [`shapes::outline_for_node`](crate::render::shapes::outline_for_node) and
//! [`build_path`](crate::render::painter::build_path) — the same two functions
//! that draw the element the button creates. That is not a flourish; it is what
//! makes the palette need **no icon assets and no strings**:
//!
//! - **No assets.** `gpui-component`'s icon set has no square, circle, diamond,
//!   pointer or hand, so an icon palette would mean eight new SVGs in dodo's
//!   `assets/`, an `AppIcon` variant each, and a dependency from this crate on
//!   `dodo-app-icon` — a lot of new surface for eight shapes the crate can
//!   already draw.
//! - **No strings.** Every user-visible string in dodo goes through `dodo-i18n`
//!   (the root `AGENTS.md` invariant), and the canvas's translations are Phase
//!   8's work. A labelled or tooltipped palette now would be English literals
//!   that phase then has to find and remove. A drawn glyph needs no
//!   translation.
//!
//! It also has a property an icon set does not: **the button cannot drift from
//! what it makes.** Change how a diamond is drawn and its button changes with
//! it, because there is one outline builder and both call it.
//!
//! The two navigating tools have no element to borrow a shape from, so
//! [`pointer_glyph`] and [`pan_glyph`] build theirs here, and so do the line and
//! the arrow ([`rising_glyph`]), whose document-sized head is a blot at this
//! size — still as an [`Outline`], so they are ordinary geometry a test can
//! measure.
//!
//! # The strings arrived four phases early, and the key hints came free
//!
//! Phase 7.5 shipped this strip with no labels, no tooltips and therefore no
//! way to learn that `r` is the rectangle, and recorded that as Phase 8's gap.
//! Phase 9 closed it instead, because the alternative was three more phases of
//! English placeholders to find and remove — the whole argument is in
//! [`dodo_i18n::flow`]'s module doc.
//!
//! Each button now carries a tooltip, and **the keystroke beside it is not a
//! string**: `gpui-component`'s `Tooltip::action` looks the binding up from the
//! action and [`KEY_CONTEXT`](crate::views::flow::KEY_CONTEXT), so the hint is
//! rendered from [`commands::keys`](crate::commands::keys)'s real table. A
//! rebind moves the hint with it and there is nothing to keep in step — which
//! is the same reason the glyphs are drawn by the canvas's own outline builders
//! rather than by an icon set.
//!
//! # The actions beside the tools
//!
//! **Insert image**, **the tool lock** and **Delete** sit past a divider,
//! because none of them is a tool: not one changes what the next press means.
//! They are here rather than in a second strip because a palette the user has
//! to find twice is worse than one with a divider in it.
//!
//! The tool lock reuses the active-tool look: tinted means on. A second glyph
//! for the off state would be a second thing to draw, and the state it reports
//! is exactly the one "this button is on" already means.
//!
//! **§13's clean/hand-drawn switch is not here.** It was, as a fourth action;
//! the redesign gave it its own Clean / Sketch pill at the canvas's top-right
//! ([`flow`](crate::views::flow)'s `style_island`), because it is about the
//! document rather than the next press, and a segmented control names both
//! modes where a filled glyph only said "on".
//!
//! Delete is drawn muted and does nothing when the selection is empty. Muted
//! rather than absent, so the control does not move under the pointer, and
//! muted rather than a hidden no-op, so a user who clicks it learns why nothing
//! happened.

use dodo_i18n::{flow, t};
use gpui_kit::component::{ActiveTheme, tooltip::Tooltip};
use gpui_kit::{
    App, Bounds, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, canvas, div, prelude::FluentBuilder, px,
};

use crate::{
    geometry::{Rect, Vec2},
    interaction::CanvasTool,
    models::Color,
    render::{
        painter::{build_path, from_hsla, to_hsla},
        plan::PathPaint,
        shapes::{self, Outline},
    },
    runtime::NodeShape,
    views::{
        FlowView,
        flow::KEY_CONTEXT,
        keymap::{Delete, InsertImage, SelectTool, ToggleToolLock},
    },
};

/// One button's side, in screen pixels: the redesign's 30 px tool icon.
const BUTTON_PIXELS: f32 = 30.0;

/// A button's corner radius, concentric inside [`ISLAND_RADIUS`] less the
/// island's padding.
const BUTTON_RADIUS: f32 = 8.0;

/// **A floating island's look**, shared by every piece of chrome the canvas
/// floats over itself — this palette, the Clean / Sketch pill, the zoom pill
/// and the property panel — so they read as one family. Elevated surface, the
/// strong hairline, a soft drop shadow and a 12 px radius.
pub fn island(cx: &App) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .rounded(px(ISLAND_RADIUS))
        .border_1()
        .border_color(cx.theme().input)
        .bg(cx.theme().popover)
        .shadow_lg()
}

/// An island's corner radius.
pub const ISLAND_RADIUS: f32 = 12.0;

/// The inset the glyph keeps inside its button.
const GLYPH_INSET: f32 = 8.5;

/// The glyph's stroke width, in screen pixels.
const GLYPH_STROKE: f32 = 1.3;

/// **Everything the palette draws**, as one enum.
///
/// The tools borrow their geometry from the canvas; the three that are not
/// tools are built here. One type rather than two so [`strokes`] stays the
/// single place a button's picture is decided, and so
/// [`tests::every_glyph_draws_something`] can walk every button there is —
/// which is what catches a new one added with no `match` arm, the way a blank
/// button would otherwise reach the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Tool(CanvasTool),
    /// The Delete action.
    Trash,
    /// The tool lock, in either state — see the module doc for why one glyph
    /// covers both.
    Lock,
    /// **§10's Insert image action.**
    ///
    /// Beside the tools rather than among them, because it is not one: picking
    /// it opens a file dialog and drops an element in the middle of the view,
    /// and it changes nothing about what the next press means. §45's rule is
    /// what makes that distinction load-bearing — see
    /// [`CanvasTool`](crate::interaction::CanvasTool)'s own doc for why an
    /// image has no tool.
    Picture,
}

impl Glyph {
    /// The glyphs that are not a tool's, for the tests. Every *tool's* comes
    /// from [`CanvasTool::ALL`], so there is no second list of the eight.
    #[cfg(test)]
    const ACTIONS: &'static [Glyph] = &[Glyph::Lock, Glyph::Trash, Glyph::Picture];

    /// A short stable name, for the element id. **Not user-facing** — the
    /// labels are `dodo_i18n::flow`'s.
    fn name(self) -> &'static str {
        match self {
            Glyph::Tool(tool) => tool.name(),
            Glyph::Trash => "delete",
            Glyph::Lock => "tool-lock",
            Glyph::Picture => "insert-image",
        }
    }
}

/// What the palette needs to know about the canvas to draw itself.
///
/// A struct rather than three arguments because two of the three are new this
/// phase and a fourth is Phase 11's; positional `bool`s at a call site are how
/// "locked" and "can delete" end up swapped with nothing to notice it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteState {
    pub tool: CanvasTool,
    pub tool_locked: bool,
    /// Whether anything is selected. The Delete button is muted when not.
    pub can_delete: bool,
}

/// **The palette** (§45), as an element the canvas positions over itself.
///
/// Takes the view entity rather than a `Context<FlowView>` because a click
/// handler is handed an `&mut App` — `gpui-component-recipes` records the same
/// constraint for `Button::on_click`, and the canvas's Clean / Sketch pill
/// captures its entity the same way.
///
/// **[`occlude`](gpui_kit::InteractiveElement::occlude) is the load-bearing line
/// here**, and its absence was the whole of "picking a tool draws a shape
/// immediately". See [`views::flow`](crate::views::flow)'s module doc for the
/// mechanism; the short version is that the canvas registers its listeners on
/// the *window* and gates them on its own hitbox, a `HitboxBehavior::Normal`
/// overlay does not remove that hitbox from the hit test, and so one press on a
/// tool button was delivered twice — once here, arming the tool, and once to
/// the canvas underneath, where the freshly armed tool read it as the start of
/// a creation.
pub fn palette(view: Entity<FlowView>, state: PaletteState, cx: &App) -> impl IntoElement {
    island(cx)
        .occlude()
        .gap(px(3.0))
        .p(px(4.0))
        .children(
            CanvasTool::ALL
                .iter()
                .map(|tool| tool_button(*tool, state.tool, view.clone(), cx)),
        )
        .child(divider(cx))
        .child(image_button(view.clone(), cx))
        .child(lock_button(state.tool_locked, view.clone(), cx))
        .child(delete_button(state.can_delete, view, cx))
}

/// The hairline between the tools and the actions beside them.
fn divider(cx: &App) -> impl IntoElement {
    div()
        .w(px(1.0))
        .h(px(BUTTON_PIXELS - 10.0))
        .mx(px(3.0))
        .bg(cx.theme().border)
}

/// One tool's button.
fn tool_button(
    tool: CanvasTool,
    active: CanvasTool,
    view: Entity<FlowView>,
    cx: &App,
) -> impl IntoElement {
    shell(Glyph::Tool(tool), tool == active, true, cx)
        .tooltip(move |window, cx| {
            Tooltip::new(t(label_for(tool), cx))
                .action(&SelectTool { tool }, Some(KEY_CONTEXT))
                .build(window, cx)
        })
        // A mouse-down rather than a click, so the tool is armed before the
        // press it was picked for can matter. What stops that same press from
        // *also* reaching the canvas is the `occlude()` on the strip — a
        // comment here once claimed the mouse-down did it, and it does not.
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            view.update(cx, |this, cx| this.set_tool(tool, window, cx));
        })
}

/// **§10's Insert image action**: opens the platform's file picker.
///
/// Never muted, unlike Delete — there is no state in which inserting a picture
/// means nothing. A user who changes their mind cancels the dialog, which
/// `views::flow`'s picker treats as no outcome at all rather than as a failure.
fn image_button(view: Entity<FlowView>, cx: &App) -> impl IntoElement {
    shell(Glyph::Picture, false, true, cx)
        .tooltip(move |window, cx| {
            Tooltip::new(t(flow::Text::ActionInsertImage, cx))
                .action(&InsertImage, Some(KEY_CONTEXT))
                .build(window, cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            view.update(cx, |this, cx| this.insert_image(window, cx));
        })
}

/// The tool lock, as a toggle: filled means the tool survives a drawing.
fn lock_button(locked: bool, view: Entity<FlowView>, cx: &App) -> impl IntoElement {
    shell(Glyph::Lock, locked, true, cx)
        .tooltip(move |window, cx| {
            Tooltip::new(t(flow::Text::KeepToolActive, cx))
                .action(&ToggleToolLock, Some(KEY_CONTEXT))
                .build(window, cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            view.update(cx, |this, cx| this.set_tool_locked(!locked, window, cx));
        })
}

/// The Delete action. Muted and inert with nothing selected — see the module
/// doc for why it is not hidden instead.
fn delete_button(enabled: bool, view: Entity<FlowView>, cx: &App) -> impl IntoElement {
    shell(Glyph::Trash, false, enabled, cx)
        .tooltip(move |window, cx| {
            Tooltip::new(t(flow::Text::Delete, cx))
                .action(&Delete, Some(KEY_CONTEXT))
                .build(window, cx)
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !enabled {
                return;
            }
            view.update(cx, |this, cx| this.delete_selection(window, cx));
        })
}

/// The button every entry above is: a fixed square, the active fill, and the
/// glyph inside it.
///
/// The id is the glyph's stable *name* rather than its label — an id must not
/// change when the language does, which is exactly why `dodo-i18n-text`'s rule
/// exempts it.
fn shell(
    glyph: Glyph,
    selected: bool,
    enabled: bool,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let ink = match (selected, enabled) {
        (true, _) => cx.theme().primary,
        (false, true) => cx.theme().muted_foreground,
        (false, false) => cx.theme().muted_foreground.opacity(0.45),
    };

    div()
        .id(glyph.name())
        .size(px(BUTTON_PIXELS))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(BUTTON_RADIUS))
        .when(selected, |this| this.bg(cx.theme().list_active))
        .when(!selected && enabled, |this| {
            let hover = cx.theme().list_hover;
            this.hover(move |this| this.bg(hover))
        })
        .child(paint(glyph, ink))
}

/// One tool's translated name.
///
/// A `match` rather than a method on [`CanvasTool`], because that type is below
/// the UI-framework line and naming a catalogue there would put a *string* in
/// the pure layer — the same boundary `lib.rs`'s
/// `the_pure_layers_name_no_ui_framework` guards, arriving from the other side.
fn label_for(tool: CanvasTool) -> flow::Text {
    match tool {
        CanvasTool::Select => flow::Text::ToolSelect,
        CanvasTool::Hand => flow::Text::ToolHand,
        CanvasTool::Rectangle => flow::Text::ToolRectangle,
        CanvasTool::Diamond => flow::Text::ToolDiamond,
        CanvasTool::Ellipse => flow::Text::ToolEllipse,
        CanvasTool::Arrow => flow::Text::ToolArrow,
        CanvasTool::Line => flow::Text::ToolLine,
        CanvasTool::GraphNode => flow::Text::ToolGraphNode,
        CanvasTool::Text => flow::Text::ToolText,
    }
}

/// One glyph, painted rather than laid out.
///
/// A bare `canvas()` with no hitbox: the button's own `div` is what takes the
/// press, and a second hitbox here would be one more thing to keep in step.
fn paint(glyph: Glyph, ink: Hsla) -> impl IntoElement {
    let color = from_hsla(ink);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let scale_factor = window.scale_factor();
            for (outline, paint) in strokes(glyph, inset(bounds), color) {
                if let Some(path) = build_path(&outline, paint, scale_factor) {
                    window.paint_path(path.path(), to_hsla(paint.color()));
                }
            }
        },
    )
    .size(px(BUTTON_PIXELS))
}

/// The glyph's box: the button's bounds, inset and made pane-relative.
///
/// A canvas paint closure is handed **window** coordinates while
/// `Window::paint_path` also takes window coordinates, so unlike
/// `render::painter`'s anchor there is nothing to subtract — the outline is
/// built where it is painted.
fn inset(bounds: Bounds<Pixels>) -> Rect {
    let origin = Vec2::new(
        bounds.origin.x.as_f32() + GLYPH_INSET,
        bounds.origin.y.as_f32() + GLYPH_INSET,
    );
    let side = (bounds.size.width.as_f32() - GLYPH_INSET * 2.0).max(1.0);
    let height = (bounds.size.height.as_f32() - GLYPH_INSET * 2.0).max(1.0);
    Rect::new(origin, Vec2::new(side, height))
}

/// **Every path one glyph is made of.**
///
/// A `Vec` because several are more than one path — eleven allocations per
/// frame the palette is drawn, over a control that exists once. The canvas's
/// own no-allocation rules (§40 rule 14) are about the per-element loops, not
/// about this one palette.
fn strokes(glyph: Glyph, box_: Rect, ink: Color) -> Vec<(Outline, PathPaint)> {
    let stroke = PathPaint::Stroke {
        color: ink,
        width: GLYPH_STROKE,
    };
    let fill = PathPaint::Fill(ink);

    // The shape tools borrow their own geometry, which is the point of the
    // module: a button cannot draw something other than what it creates.
    let body = |shape: NodeShape| shapes::outline_for_node(shape, box_, 3.0);

    let tool = match glyph {
        Glyph::Tool(tool) => tool,
        Glyph::Trash => return trash_glyph(box_).map(|outline| (outline, stroke)).collect(),
        Glyph::Lock => return lock_glyph(box_).map(|outline| (outline, stroke)).collect(),
        Glyph::Picture => {
            // The frame is the canvas's own rectangle builder, for the module
            // doc's reason: it is the shape the action creates. What the frame
            // *contains* is hand-built, because a picture's contents are the
            // one thing this crate cannot borrow from a painter.
            let mut paths = Vec::with_capacity(3);
            if let Some(outline) = shapes::outline_for_node(NodeShape::Rectangle, box_, 2.0) {
                paths.push((outline, stroke));
            }
            let (hill, sun) = picture_glyph(box_);
            paths.push((hill, stroke));
            paths.push((sun, fill));
            return paths;
        }
    };

    match tool {
        CanvasTool::Select => vec![(pointer_glyph(box_), stroke)],
        CanvasTool::Hand => vec![(pan_glyph(box_), stroke)],
        // A little wider than tall, as a drawn rectangle usually is: a square
        // beside the ellipse's circle reads as a third kind of thing.
        CanvasTool::Rectangle => {
            let squat = Rect::new(
                box_.origin + Vec2::new(0.0, box_.size.y * 0.08),
                Vec2::new(box_.size.x, box_.size.y * 0.84),
            );
            shapes::outline_for_node(NodeShape::Rectangle, squat, 2.0)
                .map(|outline| vec![(outline, stroke)])
                .unwrap_or_default()
        }
        CanvasTool::Diamond => body(NodeShape::Diamond)
            .map(|outline| vec![(outline, stroke)])
            .unwrap_or_default(),
        CanvasTool::Ellipse => body(NodeShape::Ellipse)
            .map(|outline| vec![(outline, stroke)])
            .unwrap_or_default(),
        CanvasTool::Arrow => vec![(rising_glyph(box_, true), stroke)],
        CanvasTool::Line => vec![(rising_glyph(box_, false), stroke)],
        // A rounded body and the two handle dots it is born with — the one
        // glyph that has to say more than its outline does, because a rounded
        // rectangle alone would read as the rectangle tool.
        CanvasTool::GraphNode => {
            let body_box = Rect::new(
                box_.origin + Vec2::new(box_.size.x * 0.22, box_.size.y * 0.15),
                Vec2::new(box_.size.x * 0.56, box_.size.y * 0.7),
            );
            let dot = box_.size.y * 0.14;
            let mid = box_.origin.y + box_.size.y * 0.5;
            let left = Rect::new(
                Vec2::new(box_.origin.x, mid - dot * 0.5),
                Vec2::new(dot, dot),
            );
            let right = Rect::new(
                Vec2::new(box_.origin.x + box_.size.x - dot, mid - dot * 0.5),
                Vec2::new(dot, dot),
            );

            let mut paths = Vec::with_capacity(3);
            if let Some(outline) = shapes::outline_for_node(NodeShape::GraphNode, body_box, 3.0) {
                paths.push((outline, stroke));
            }
            paths.push((shapes::ellipse(left), fill));
            paths.push((shapes::ellipse(right), fill));
            paths
        }
        // **The one tool whose glyph is not its own geometry**, and the module
        // doc's rule survives it rather than being bent: a text element *is*
        // its glyphs, so there is no outline for a button to borrow —
        // `outline_for_node(NodeShape::Text, ..)` answers `None` on purpose. So
        // this is hand-built like the pointer and the pan cross, for the same
        // reason they are, and it is still an `Outline` a test can measure.
        CanvasTool::Text => vec![(text_glyph(box_), stroke)],
    }
}

/// The Delete action's glyph: a lidded bin, stroked.
///
/// Three subpaths rather than one closed outline — the lid crosses the body and
/// a single path would have to double back through it, which reads as a smudge
/// at 14 px. Every coordinate is a fraction of the box, so it is crisp at any
/// button size.
pub fn trash_glyph(box_: Rect) -> impl Iterator<Item = Outline> {
    let (o, s) = (box_.origin, box_.size);
    let at = move |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    // The lid, with the handle standing on it.
    let mut lid = Outline::with_capacity(6);
    lid.move_to(at(0.06, 0.22))
        .line_to(at(0.94, 0.22))
        .move_to(at(0.36, 0.22))
        .line_to(at(0.40, 0.06))
        .line_to(at(0.60, 0.06))
        .line_to(at(0.64, 0.22));

    // The tapered body.
    let mut body = Outline::with_capacity(4);
    body.move_to(at(0.16, 0.22))
        .line_to(at(0.23, 0.96))
        .line_to(at(0.77, 0.96))
        .line_to(at(0.84, 0.22));

    // The two ribs, which are what make it read as a bin rather than a cup.
    let mut ribs = Outline::with_capacity(4);
    ribs.move_to(at(0.40, 0.36))
        .line_to(at(0.43, 0.84))
        .move_to(at(0.60, 0.36))
        .line_to(at(0.57, 0.84));

    [lid, body, ribs].into_iter()
}

/// **The Insert image glyph's contents**: a hill and a sun, inside the frame
/// the caller draws.
///
/// The two-shape picture every icon set uses for "image", because the frame
/// alone is the rectangle tool's glyph and a button that draws what another
/// button draws is worse than no button. Fractions of the box, like every other
/// hand-built glyph here, so it is crisp at any button size.
pub fn picture_glyph(box_: Rect) -> (Outline, Outline) {
    let (o, s) = (box_.origin, box_.size);
    let at = move |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    let mut hill = Outline::with_capacity(4);
    hill.move_to(at(0.08, 0.78))
        .line_to(at(0.36, 0.44))
        .line_to(at(0.62, 0.78))
        .line_to(at(0.74, 0.64))
        .line_to(at(0.92, 0.84));

    let sun = shapes::ellipse(Rect::new(at(0.62, 0.16), Vec2::new(s.x * 0.16, s.y * 0.16)));

    (hill, sun)
}

/// The tool lock's glyph: a padlock, stroked.
///
/// Two subpaths, the shackle and the body. The shackle is a pair of cubics
/// rather than an arc because [`Outline`] has no arc command — a canvas that
/// only ever needed cubics is one fewer primitive for the flattener and the
/// vertex estimate to know about.
pub fn lock_glyph(box_: Rect) -> impl Iterator<Item = Outline> {
    let (o, s) = (box_.origin, box_.size);
    let at = move |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    // The shackle: up the left side, over the top, down the right.
    let mut shackle = Outline::with_capacity(3);
    shackle
        .move_to(at(0.26, 0.46))
        .line_to(at(0.26, 0.30))
        .cubic_to(at(0.26, 0.04), at(0.74, 0.04), at(0.74, 0.30))
        .line_to(at(0.74, 0.46));

    let mut body = Outline::with_capacity(5);
    body.move_to(at(0.12, 0.46))
        .line_to(at(0.88, 0.46))
        .line_to(at(0.88, 0.96))
        .line_to(at(0.12, 0.96))
        .close();

    [shackle, body].into_iter()
}

/// The Line and Arrow tools' glyph: a stroke rising to the right, and for the
/// arrow the open corner it ends in.
///
/// Hand-built rather than borrowed from the canvas because a drawn arrow's head
/// is a solid triangle sized for a document: at 13 px it is a blot.
pub fn rising_glyph(box_: Rect, head: bool) -> Outline {
    let (o, s) = (box_.origin, box_.size);
    let at = |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    let mut outline = Outline::with_capacity(5);
    outline.move_to(at(0.06, 0.94)).line_to(at(0.94, 0.06));
    if head {
        outline
            .move_to(at(0.42, 0.06))
            .line_to(at(0.94, 0.06))
            .line_to(at(0.94, 0.58));
    }
    outline
}

/// The Text tool's glyph: a capital T with a foot, stroked.
///
/// The foot is what keeps it from reading as the Hand tool's cross.
pub fn text_glyph(box_: Rect) -> Outline {
    let (o, s) = (box_.origin, box_.size);
    let at = |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    let mut outline = Outline::with_capacity(6);
    outline
        .move_to(at(0.08, 0.08))
        .line_to(at(0.92, 0.08))
        .move_to(at(0.5, 0.08))
        .line_to(at(0.5, 0.94))
        .move_to(at(0.3, 0.94))
        .line_to(at(0.7, 0.94));
    outline
}

/// The Select tool's glyph: a pointer's head, stroked like every glyph beside
/// it.
///
/// Hand-built because there is no element shaped like a cursor, and expressed as
/// fractions of the box so it is crisp at any button size.
pub fn pointer_glyph(box_: Rect) -> Outline {
    let (o, s) = (box_.origin, box_.size);
    let at = |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    let mut outline = Outline::with_capacity(5);
    outline
        .move_to(at(0.06, 0.04))
        .line_to(at(0.94, 0.42))
        .line_to(at(0.56, 0.56))
        .line_to(at(0.42, 0.96))
        .close();
    outline
}

/// The Hand tool's glyph: a four-way move arrow.
///
/// A move cross rather than a drawn hand. A hand is an outline with eight
/// curves in it and reads as a smudge at 14 px; the four-way arrow is the other
/// universal pan cursor, and it is ten straight lines.
pub fn pan_glyph(box_: Rect) -> Outline {
    let (o, s) = (box_.origin, box_.size);
    let at = |x: f32, y: f32| Vec2::new(o.x + s.x * x, o.y + s.y * y);

    let mut outline = Outline::with_capacity(16);
    outline
        .move_to(at(0.5, 0.0))
        .line_to(at(0.5, 1.0))
        .move_to(at(0.0, 0.5))
        .line_to(at(1.0, 0.5));
    // The head at each end: in along both axes from the tip.
    for (tip, a, b) in [
        ((0.5, 0.0), (0.34, 0.16), (0.66, 0.16)),
        ((0.5, 1.0), (0.34, 0.84), (0.66, 0.84)),
        ((0.0, 0.5), (0.16, 0.34), (0.16, 0.66)),
        ((1.0, 0.5), (0.84, 0.34), (0.84, 0.66)),
    ] {
        outline
            .move_to(at(a.0, a.1))
            .line_to(at(tip.0, tip.1))
            .line_to(at(b.0, b.1));
    }
    outline
}

#[cfg(test)]
pub(super) fn chrome_vertex_bound() -> usize {
    let bounds = Bounds {
        origin: gpui_kit::point(px(0.0), px(0.0)),
        size: gpui_kit::size(px(BUTTON_PIXELS), px(BUTTON_PIXELS)),
    };
    let box_ = inset(bounds);
    CanvasTool::ALL
        .iter()
        .map(|tool| Glyph::Tool(*tool))
        .chain(Glyph::ACTIONS.iter().copied())
        .flat_map(|glyph| strokes(glyph, box_, Color::WHITE))
        .filter_map(|(outline, paint)| build_path(&outline, paint, 2.0))
        .map(|path| path.units() as usize)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect::new(Vec2::new(10.0, 20.0), Vec2::new(14.0, 14.0));

    /// Every button the palette can draw, tools and actions alike.
    fn every_glyph() -> Vec<Glyph> {
        CanvasTool::ALL
            .iter()
            .map(|tool| Glyph::Tool(*tool))
            .chain(Glyph::ACTIONS.iter().copied())
            .collect()
    }

    /// **Every button draws something.** A blank button is exactly the dead
    /// control this palette exists to remove, and an empty outline is how one
    /// would happen — a missing `match` arm returns `Vec::new()` without
    /// complaint.
    #[test]
    fn every_glyph_draws_something() {
        for glyph in every_glyph() {
            let paths = strokes(glyph, BOX, Color::rgb(1.0, 1.0, 1.0));
            assert!(!paths.is_empty(), "{} draws nothing", glyph.name());
            for (outline, _) in &paths {
                assert!(!outline.is_empty(), "{} draws an empty path", glyph.name());
            }
        }
    }

    /// A glyph that escaped its button would overlap its neighbours. Every
    /// outline is built from fractions of the box, so this is the assertion
    /// that the fractions stayed inside `0.0..=1.0`.
    #[test]
    fn no_glyph_leaves_its_button() {
        for glyph in every_glyph() {
            for (outline, _) in strokes(glyph, BOX, Color::rgb(1.0, 1.0, 1.0)) {
                let bounds = outline.bounds().expect("a non-empty outline has bounds");
                assert!(
                    bounds.min().x >= BOX.min().x - 0.01
                        && bounds.min().y >= BOX.min().y - 0.01
                        && bounds.max().x <= BOX.max().x + 0.01
                        && bounds.max().y <= BOX.max().y + 0.01,
                    "{} draws outside its button: {bounds:?} in {BOX:?}",
                    glyph.name()
                );
            }
        }
    }

    /// **Every button's id is its own.** They are element ids, so two buttons
    /// sharing one is a GPUI state collision rather than a cosmetic clash —
    /// and the actions were added beside eight tools that already had names.
    #[test]
    fn no_two_buttons_share_an_id() {
        let names: Vec<&str> = every_glyph().iter().map(|glyph| glyph.name()).collect();
        for (index, name) in names.iter().enumerate() {
            assert!(
                !names[index + 1..].contains(name),
                "two palette buttons are both called {name}"
            );
        }
    }

    /// **Every tool's tooltip is a real string in the catalogue.** The mapping
    /// is a `match`, so the compiler already refuses a missing arm; what it
    /// cannot see is two tools pointing at the same variant, which would put
    /// "Rectangle" under the diamond and read as a translation bug.
    #[test]
    fn every_tool_has_its_own_label() {
        let labels: Vec<flow::Text> = CanvasTool::ALL
            .iter()
            .map(|tool| label_for(*tool))
            .collect();
        for (index, label) in labels.iter().enumerate() {
            assert!(
                !labels[index + 1..].contains(label),
                "two tools share the label {label:?}"
            );
        }
    }

    /// The pointer is the one glyph that is a closed shape: left open, its last
    /// side would be missing.
    #[test]
    fn the_pointer_is_closed() {
        assert!(matches!(
            pointer_glyph(BOX).commands().last(),
            Some(shapes::SubpathCommand::Close)
        ));
    }
}
