//! The controls dodo's screens share, so that one look is one definition.
//!
//! What is here, and when to reach for it:
//!
//! - [`surface`], [`track`] and [`faint`] — the theme colours the design names
//!   and `cx.theme()` spells less obviously.
//! - [`segmented`] — pick one of a few: a mode, a page, a filter.
//! - [`underline_tabs`] of [`Tab`]s — switch what a pane shows, with an
//!   optional count after each label.
//! - [`tag`] / [`dot_tag`] — a status, a method, an engine.
//! - [`ghost`] / [`ghost_small`] / [`primary`] — the text buttons, and
//!   [`shortcut_chip`] for the keystroke inside one.
//! - [`pane_header`], [`pane_title`], [`table_header`] — the strips above a
//!   pane and a table.
//! - [`search_field`] — a filter box with its magnifier.
//! - [`code_editor`] — an editor that fills its pane.
//!
//! A tool drawn with these runs **edge to edge**: it fills the pane and splits
//! it with hairlines (`theme.border`) into `theme.background` for the canvas
//! and [`surface`] for the sidebars, headers and drawers around it. No outer
//! frame, no gutter — `edge_to_edge` in the binary's `src/layout.rs` is the
//! list of tools that do.
//!
//! Text is the design's pixels at the default font size, given in rems
//! ([`scaled`]) so the Base font size setting scales every screen alike. Every
//! label arrives already translated: this crate knows nothing about language.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, GutterStyle, Input, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
    StyledExt as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, Keystroke, MouseButton, ParentElement as _, Rems, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, black, div, px, relative, rems,
    transparent_black,
};
use std::rc::Rc;

/// The height of a pane's header strip; panes side by side share it so their
/// rules line up.
pub const PANE_HEADER_HEIGHT: f32 = 40.;

/// A design pixel as a rem at the default 16px font size.
pub fn scaled(pixels: f32) -> Rems {
    rems(pixels / 16.)
}

/// The ground of everything that frames the canvas: sidebars, headers, drawers.
pub fn surface(cx: &App) -> Hsla {
    cx.theme().tab_bar
}

/// The quiet ground a control is set into: below the surface in a dark theme,
/// and above it in a light one.
pub fn track(cx: &App) -> Hsla {
    let theme = cx.theme();
    if theme.is_dark() {
        theme.tab_bar_segmented
    } else {
        theme.background
    }
}

/// The third text tone, under `foreground` and `muted_foreground`: captions,
/// counts, line numbers, the choices not chosen.
pub fn faint(cx: &App) -> Hsla {
    cx.theme().sidebar_foreground
}

/// A single-select row of choices on a visible track, the chosen one raised.
/// Each may carry a count, drawn after its label.
///
/// `on_select` gets the clicked index.
pub fn segmented(
    id: &'static str,
    items: impl IntoIterator<Item = (SharedString, Option<usize>)>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let on_select = Rc::new(on_select);
    h_flex()
        .flex_shrink_0()
        .p_0p5()
        .gap_0p5()
        .rounded(theme.radius)
        .bg(track(cx))
        .border_1()
        .border_color(theme.border)
        .children(items.into_iter().enumerate().map(|(ix, (label, count))| {
            let is_selected = ix == selected;
            let on_select = on_select.clone();
            Button::new((id, ix))
                .ghost()
                .selected(is_selected)
                .accessibility_label(label.clone())
                .h_auto()
                .px(px(10.))
                .py(px(4.))
                .rounded((theme.radius - px(2.)).max(px(0.)))
                .text_color(if is_selected {
                    theme.foreground
                } else {
                    faint(cx)
                })
                .bg(if is_selected {
                    theme.secondary
                } else {
                    transparent_black()
                })
                .when(is_selected && theme.shadow, |this| this.shadow_sm())
                .on_click(move |_, window, cx| on_select(ix, window, cx))
                .child(
                    h_flex()
                        .gap_1()
                        .text_size(scaled(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label)
                        .children(count.map(|count| {
                            div()
                                .font_family(theme.mono_font_family.clone())
                                .opacity(0.65)
                                .child(SharedString::from(count.to_string()))
                        })),
                )
        }))
}

/// One tab of [`underline_tabs`].
pub struct Tab {
    label: SharedString,
    count: Option<(SharedString, Option<Hsla>)>,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    close: Option<(SharedString, OnClose)>,
}

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

impl FluentBuilder for Tab {}

impl Tab {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            count: None,
            prefix: None,
            suffix: None,
            close: None,
        }
    }

    /// The badge after the label. `None` leaves it out, so a caller with
    /// nothing to count draws no zero.
    pub fn count(mut self, count: Option<impl Into<SharedString>>) -> Self {
        self.count = count.map(|count| (count.into(), None));
        self
    }

    /// The badge in a status colour — tests passed, or failed.
    pub fn status(mut self, text: impl Into<SharedString>, color: Hsla) -> Self {
        self.count = Some((text.into(), Some(color)));
        self
    }

    /// Something of the tab's own before its label: a request's method.
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    /// Something of the tab's own after its label: a running or unsaved dot.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }

    /// Makes the tab one of the user's own, closed by the button after it
    /// (which `tooltip` names) or by a middle click anywhere on it.
    pub fn on_close(
        mut self,
        tooltip: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.close = Some((tooltip.into(), Rc::new(on_close)));
        self
    }
}

/// A row of tabs, the active one underlined in the accent colour.
///
/// It is the strip that gives way: it takes the width left over and scrolls,
/// so what a caller puts beside it stays reachable; `.flex_initial()` keeps it
/// to its tabs' width instead, for a "+" that belongs right after the last one.
/// The caller owns the row around it — its height, ground and bottom rule.
pub fn underline_tabs(
    id: &'static str,
    tabs: impl IntoIterator<Item = Tab>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let on_select = Rc::new(on_select);
    div()
        .id(id)
        .role(Role::TabList)
        .flex()
        .items_stretch()
        .h_full()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .overflow_x_scroll()
        .children(tabs.into_iter().enumerate().map(|(ix, tab)| {
            let is_selected = ix == selected;
            let on_select = on_select.clone();
            h_flex()
                .relative()
                .flex_shrink_0()
                .child(
                    Button::new((id, ix))
                        .ghost()
                        .role(Role::Tab)
                        .aria_selected(is_selected)
                        .accessibility_label(tab.label.clone())
                        .h_full()
                        .px(px(10.))
                        .when(tab.close.is_some(), |this| this.pr_1())
                        // The label's own colour is the whole hover: a filled
                        // ground behind it would read as a selection.
                        .bg(transparent_black())
                        .text_color(if is_selected {
                            theme.foreground
                        } else {
                            faint(cx)
                        })
                        .on_click(move |_, window, cx| on_select(ix, window, cx))
                        .child(
                            h_flex()
                                .gap(px(5.))
                                .text_size(scaled(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .children(tab.prefix)
                                .child(div().max_w(px(200.)).truncate().child(tab.label))
                                .children(tab.suffix)
                                .children(tab.count.map(|(text, color)| {
                                    div()
                                        .px(px(5.))
                                        .rounded_full()
                                        .bg(color.map_or(theme.secondary, |c| c.opacity(0.13)))
                                        .text_color(color.unwrap_or(faint(cx)))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_size(scaled(10.))
                                        .line_height(relative(1.5))
                                        .child(text)
                                })),
                        ),
                )
                .when_some(tab.close, |this, (tooltip, on_close)| {
                    let middle = on_close.clone();
                    this.on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                        cx.stop_propagation();
                        middle(window, cx);
                    })
                    .child(
                        Button::new(SharedString::from(format!("{id}-close-{ix}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .text_color(faint(cx))
                            .tooltip(tooltip)
                            .on_click(move |_, window, cx| on_close(window, cx)),
                    )
                })
                .when(is_selected, |this| {
                    this.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(px(8.))
                            .right(px(8.))
                            .h(px(2.))
                            .rounded_full()
                            .bg(theme.primary),
                    )
                })
        }))
}

/// The shape every tag shares, in `color` on a wash of itself or — with none —
/// in the quiet tone.
fn tag_frame(color: Option<Hsla>, cx: &App) -> Div {
    let theme = cx.theme();
    let (text, ground, border) = match color {
        Some(color) => (color, color.opacity(0.13), transparent_black()),
        None => (theme.muted_foreground, theme.secondary, theme.border),
    };
    h_flex()
        .flex_shrink_0()
        .gap_1()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(border)
        .bg(ground)
        .text_color(text)
        .font_family(theme.mono_font_family.clone())
        .font_semibold()
        .text_size(scaled(10.5))
        .line_height(relative(1.3))
        .whitespace_nowrap()
}

/// A caption in the colour of what it states. `None` is the quiet tone, for a
/// state that is nothing to notice: stopped, unused, a schema's name.
pub fn tag(label: impl Into<SharedString>, color: Option<Hsla>, cx: &App) -> Div {
    tag_frame(color, cx).child(label.into())
}

/// [`tag`] with a dot before the label — filled for a coloured state, a ring
/// for the quiet one — for something that is up or down.
pub fn dot_tag(label: impl Into<SharedString>, color: Option<Hsla>, cx: &App) -> Div {
    let dot = color.unwrap_or(cx.theme().muted_foreground);
    tag_frame(color, cx)
        .child(
            div()
                .size(px(6.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(dot)
                .when(color.is_some(), |this| this.bg(dot)),
        )
        .child(label.into())
}

fn ghost_frame(
    id: impl Into<ElementId>,
    label: SharedString,
    text: f32,
    disabled: bool,
    cx: &App,
) -> Button {
    let theme = cx.theme();
    Button::new(id)
        .small()
        .disabled(disabled)
        .accessibility_label(label.clone())
        .border_color(theme.border)
        // A caller's own colours outrank the library's disabled ones, so a
        // disabled button is given none and fades as the library fades it.
        .when(!disabled, |this| {
            this.bg(theme.secondary).text_color(theme.muted_foreground)
        })
        .child(
            div()
                .text_size(scaled(text))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
}

/// The everyday text button: quiet until hovered. Chain `.icon(..)`,
/// `.tooltip(..)` and `.on_click(..)` as on any [`Button`].
pub fn ghost(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &App,
) -> Button {
    ghost_frame(id, label.into(), 11.5, disabled, cx)
        .h(px(28.))
        .px(px(10.))
}

/// [`ghost`] at the size that fits a table row or a pane header.
pub fn ghost_small(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &App,
) -> Button {
    ghost_frame(id, label.into(), 11., disabled, cx)
        .h(px(24.))
        .px(px(8.))
}

/// The one action a screen is for. Chain `.h(..)` where the row is not the
/// default 30px.
pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>, disabled: bool) -> Button {
    let label = label.into();
    Button::new(id)
        .small()
        .primary()
        .disabled(disabled)
        .accessibility_label(label.clone())
        .h(px(30.))
        .px(px(13.))
        .child(div().text_size(scaled(12.)).font_semibold().child(label))
}

/// A shortcut's chip inside the button it triggers, in that button's own text
/// colour.
pub fn shortcut_chip(stroke: Keystroke) -> Div {
    div()
        .px_1()
        .rounded(px(4.))
        .bg(black().opacity(0.18))
        .text_size(scaled(10.))
        .child(Kbd::new(stroke).appearance(false))
}

/// The strip across the top of a pane: its title or tabs, then its actions.
pub fn pane_header(cx: &App) -> Div {
    h_flex()
        .w_full()
        .h(px(PANE_HEADER_HEIGHT))
        .flex_shrink_0()
        .px_3()
        .gap_2()
        .justify_between()
        .bg(surface(cx))
        .border_b_1()
        .border_color(cx.theme().border)
}

/// A pane's name in its [`pane_header`].
pub fn pane_title(title: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(scaled(12.))
        .font_semibold()
        .child(title.into())
}

/// A table's caption row. The caller adds the cells, each of its column's
/// width.
pub fn table_header(cx: &App) -> Div {
    h_flex()
        .w_full()
        .flex_shrink_0()
        .gap_2()
        .px_3()
        .py_2()
        .bg(surface(cx))
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(scaled(10.5))
        .line_height(relative(1.4))
        .font_semibold()
        .text_color(faint(cx))
}

/// A code editor that is a pane rather than a field: no frame, on the canvas,
/// its line numbers quieter than its text.
pub fn code_editor(state: &Entity<EditorState>, cx: &App) -> Editor {
    Editor::new(state)
        .appearance(false)
        .gutter_style(
            GutterStyle::default()
                .with_line_number_color(faint(cx).opacity(0.7))
                .with_active_line_number_color(faint(cx)),
        )
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(scaled(12.))
        .size_full()
}

/// A filter box: a magnifier, the field, and a clear button once it has text.
/// The caller gives it its width.
pub fn search_field(state: &Entity<InputState>, cx: &App) -> Input {
    Input::new(state)
        .small()
        .cleanable(true)
        .prefix(
            Icon::new(IconName::Search)
                .size(px(13.))
                .text_color(faint(cx)),
        )
        .h(px(29.))
        .px(px(9.))
        .bg(track(cx))
        .border_color(cx.theme().border)
        .text_size(scaled(12.))
}
