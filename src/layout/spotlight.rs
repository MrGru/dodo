//! The Spotlight: quick navigation as a centred overlay, opened by
//! `Cmd`/`Ctrl`+`K`.
//!
//! **It presents quick navigation; it does not re-decide it.** The clipboard
//! goes through [`QuickNav::detect`] — the same feature switch, the same
//! [`Detector::ORDER`], the same rule that a switched-off tool is not a paste
//! target (the caller's `allowed`) — so what the first row offers is exactly
//! where `Cmd`+`V` in normal mode would have jumped. The difference is that the
//! overlay shows the answer before anything moves, and one key — `Enter`, with
//! that banner already selected — takes it. `Cmd`+`V` and `p` still jump directly;
//! only `Cmd`/`Ctrl`+`K` opens this.
//!
//! Text typed (or pasted) into the search box is run through the same detector,
//! so pasting a token into the box offers it the same way the clipboard does;
//! anything else filters the tool rows by name. The clipboard's banner is shown
//! only while the box is empty, so a query never leaves `Enter` routing the
//! clipboard rather than the tool the user is typing the name of.
//!
//! **It is a [`Dialog`](gpui_kit::component::dialog), not a hand-drawn
//! layer**, because that is the only modal in this library that blocks the
//! pane underneath, traps focus, gives `Esc` and the backdrop their dismissal,
//! and hands focus back on close (`gpui-component-recipes`). Being in the
//! dialog layer also puts it outside the pane's `Dodo` key context, so none of
//! the pane's chords — `p`, `Cmd`+`V`, `Esc`'s leave-insert-mode — can fire
//! through it.
//!
//! **The body claims the library's `List` key context** and answers its actions
//! itself, rather than being that widget: the widget draws its own search row
//! and gives every row one height, and here the recognised paste is a banner
//! above a handful of rows. `Enter` and the arrows reach it because a
//! single-line input lets them through.
//!
//! Detection runs once on open and once per query change, never in `render`:
//! it is bounded ([`crate::quick_nav::models::detect::MAX_INPUT_BYTES`]) but
//! not free, and a view redraws far more often than its query changes.

use std::rc::Rc;

use dodo_ui::{faint, scaled, tag};
use gpui_kit::base::actions::{Confirm, SelectDown, SelectUp};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Layout, key_chip};
use crate::app_icon::AppIcon;
use crate::i18n::{Str, quick_nav, shell, t};
use crate::quick_nav::QuickNav;
use crate::quick_nav::models::detect::Detector;
use crate::quick_nav::models::route::Route;
use crate::tools::View;

/// The card's preferred width, bezel included. It shrinks to the window, and
/// its rows scroll once the card would pass the window's foot.
const WIDTH: f32 = 620.;
/// The bezel around the card, and the two radii that follow from it.
const BEZEL: f32 = 5.;
const RADIUS: f32 = 18.;
/// What the card keeps clear of the window's edges when it has to shrink.
const EDGE: f32 = 24.;
/// How much of a recognised paste the row previews, in characters.
const SNIPPET_CHARS: usize = 96;

/// Where a confirmed row goes. [`Layout::go`] is the one place that acts on it.
#[derive(Clone)]
pub(super) enum Target {
    Route(Route),
    Tool(View),
    Settings,
}

/// One navigable row other than the paste: a tool, or Settings.
pub(super) struct Entry {
    pub(super) target: Target,
    pub(super) icon: AppIcon,
    pub(super) title: SharedString,
    /// What it is for, after its name.
    pub(super) about: SharedString,
    pub(super) shortcut: Option<SharedString>,
}

/// What a tool is for, in a few words.
pub(super) fn about(view: View) -> quick_nav::Text {
    use quick_nav::Text;
    match view {
        View::ApiExplorer => Text::AboutApiExplorer,
        View::Docker => Text::AboutDocker,
        View::Database => Text::AboutDatabase,
        View::Diagram => Text::AboutDiagram,
        View::Mermaid => Text::AboutMermaid,
        View::Cleaner => Text::AboutCleaner,
        View::JsonFormatter => Text::AboutJsonFormatter,
        View::EncoderDecoder => Text::AboutEncoderDecoder,
        View::InputMethod => Text::AboutInputMethod,
    }
}

/// A recognised paste, with the text its banner shows. Translated once, at
/// detection, rather than per frame.
pub(super) struct Detected {
    route: Route,
    title: SharedString,
    open: SharedString,
    snippet: SharedString,
}

impl Detected {
    pub(super) fn from_clipboard(route: Route, text: &str, cx: &App) -> Self {
        let kind = t(route.detector().kind(), cx).to_string();
        let title = quick_nav::Text::ClipboardDetected { kind };
        Self::new(route, title, text, cx)
    }

    fn from_query(route: Route, text: &str, cx: &App) -> Self {
        let kind = t(route.detector().kind(), cx).to_string();
        Self::new(route, quick_nav::Text::QueryDetected { kind }, text, cx)
    }

    fn new(route: Route, title: quick_nav::Text, text: &str, cx: &App) -> Self {
        let tool = t(View::for_detector(route.detector()).title(), cx).to_string();
        Self {
            route,
            title: t(title, cx),
            open: t(quick_nav::Text::OpenIn { tool }, cx),
            snippet: snippet(text).into(),
        }
    }
}

/// One thing `Enter` can open, as an index into what the view holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Detected,
    Entry(usize),
}

/// The rows for a query: the recognised paste first, if there is one, then
/// every entry whose title contains the query, case-insensitively, in the
/// order given — which is the sidebar's.
fn rows(detected: bool, titles: &[&str], query: &str) -> Vec<Row> {
    let needle = query.to_lowercase();
    detected
        .then_some(Row::Detected)
        .into_iter()
        .chain(
            titles
                .iter()
                .enumerate()
                .filter(|(_, title)| title.to_lowercase().contains(&needle))
                .map(|(ix, _)| Row::Entry(ix)),
        )
        .collect()
}

/// The first non-empty line of `text`, whitespace collapsed, cut to
/// [`SNIPPET_CHARS`] with an ellipsis when it was longer.
fn snippet(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let mut words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((cut, _)) = words.char_indices().nth(SNIPPET_CHARS) {
        words.truncate(cut);
        words.push('…');
    }
    words
}

/// `selected` moved by one among `count`, around the ends.
fn step(selected: usize, count: usize, down: bool) -> usize {
    match (count, down) {
        (0, _) => 0,
        (_, true) => (selected + 1) % count,
        (_, false) => (selected + count - 1) % count,
    }
}

struct Spotlight {
    layout: WeakEntity<Layout>,
    /// The detectors whose tool the sidebar still lists — `Layout`'s answer,
    /// taken at open. Empty while recognising pastes is switched off.
    allowed: Vec<Detector>,
    /// What the clipboard held at open, recognised.
    clipboard: Option<Rc<Detected>>,
    /// What the banner shows now: the clipboard's while the query is empty,
    /// the query's own when it is recognised.
    detected: Option<Rc<Detected>>,
    entries: Vec<Entry>,
    rows: Vec<Row>,
    /// An index into `rows`.
    selected: usize,
    query: Entity<InputState>,
    scroll: ScrollHandle,
    _query_changed: Subscription,
}

impl Spotlight {
    fn new(
        layout: WeakEntity<Layout>,
        clipboard: Option<Detected>,
        allowed: Vec<Detector>,
        entries: Vec<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = t(shell::Text::SpotlightPlaceholder, cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let query_changed = cx.subscribe(&query, |this, query, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = query.read(cx).value();
                this.search(&query, cx);
                cx.notify();
            }
        });
        let mut this = Self {
            layout,
            allowed: if QuickNav::enabled(cx) {
                allowed
            } else {
                Vec::new()
            },
            clipboard: clipboard.map(Rc::new),
            detected: None,
            entries,
            rows: Vec::new(),
            selected: 0,
            query,
            scroll: ScrollHandle::new(),
            _query_changed: query_changed,
        };
        this.search("", cx);
        this
    }

    fn search(&mut self, query: &str, cx: &App) {
        self.detected = if query.is_empty() {
            self.clipboard.clone()
        } else {
            QuickNav::detect(query, &self.allowed, cx)
                .map(|route| Rc::new(Detected::from_query(route, query, cx)))
        };
        let titles: Vec<&str> = self
            .entries
            .iter()
            .map(|entry| entry.title.as_ref())
            .collect();
        self.rows = rows(self.detected.is_some(), &titles, query);
        self.select(0);
    }

    fn select(&mut self, ix: usize) {
        self.selected = ix;
        // The banner is not in the scrolling list.
        match self.rows.get(ix) {
            Some(Row::Entry(_)) => self
                .scroll
                .scroll_to_item(ix - usize::from(self.detected.is_some())),
            _ => self.scroll.scroll_to_item(0),
        }
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        self.select(step(self.selected, self.rows.len(), down));
        cx.notify();
    }

    /// `Enter`, or a click. This view is leased here, `Layout` is not — the
    /// dialog layer is not inside the pane — so the pane is updated directly.
    fn open(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let target = match self.rows.get(ix) {
            Some(Row::Detected) => self
                .detected
                .as_ref()
                .map(|detected| Target::Route(detected.route.clone())),
            Some(&Row::Entry(entry)) => self.entries.get(entry).map(|entry| entry.target.clone()),
            None => None,
        };
        let Some(target) = target else {
            return;
        };
        window.close_dialog(cx);
        _ = self
            .layout
            .update(cx, |layout, cx| layout.go(target, window, cx));
    }

    fn search_row(&self, cx: &App) -> impl IntoElement {
        h_flex()
            .flex_none()
            .gap_2p5()
            .px_4()
            .py(px(8.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                AppIcon::Zap
                    .view()
                    .with_size(px(16.))
                    .text_color(cx.theme().primary),
            )
            .child(
                Input::new(&self.query)
                    .appearance(false)
                    .px_0()
                    .text_size(scaled(14.))
                    .font_medium(),
            )
            .child(key_chip(ESCAPE, cx))
    }

    /// Every format a paste is recognised as, the one found lit. Labels, not
    /// buttons: there is nothing to press.
    fn formats(&self, cx: &App) -> Option<impl IntoElement> {
        let found = self
            .detected
            .as_ref()
            .map(|detected| detected.route.detector());
        (!self.allowed.is_empty()).then(|| {
            h_flex()
                .flex_none()
                .flex_wrap()
                .gap_1p5()
                .px(px(14.))
                .pt_2p5()
                .child(
                    div()
                        .text_size(scaled(11.))
                        .text_color(cx.theme().muted_foreground)
                        .child(t(quick_nav::Text::Recognises, cx)),
                )
                .children(
                    Detector::ORDER
                        .iter()
                        .filter(|detector| self.allowed.contains(detector))
                        .map(|&detector| {
                            let color = (found == Some(detector)).then_some(cx.theme().primary);
                            tag(t(detector.kind(), cx), color, cx)
                        }),
                )
        })
    }

    fn banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let detected = self.detected.clone()?;
        let theme = cx.theme();
        let selected = self.selected == 0;
        Some(
            h_flex()
                .flex_none()
                .gap_3()
                .mx_3()
                .mt_2p5()
                .px_3()
                .py_2p5()
                .rounded(px(10.))
                .bg(theme.primary.opacity(if selected { 0.12 } else { 0.06 }))
                .border_1()
                .border_color(theme.primary.opacity(if selected { 0.28 } else { 0.14 }))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .gap_1()
                                .text_size(scaled(12.))
                                .font_semibold()
                                .text_color(theme.primary)
                                .child(AppIcon::Zap.view().with_size(px(12.)))
                                .child(div().min_w_0().truncate().child(detected.title.clone())),
                        )
                        .child(
                            div()
                                .truncate()
                                .font_family(theme.mono_font_family.clone())
                                .text_size(scaled(11.))
                                .text_color(theme.muted_foreground)
                                .child(detected.snippet.clone()),
                        ),
                )
                .child(
                    Button::new("spotlight-open-detected")
                        .small()
                        .primary()
                        .flex_shrink_0()
                        .h(px(28.))
                        .px(px(13.))
                        .accessibility_label(detected.open.clone())
                        .on_click(cx.listener(|this, _, window, cx| this.open(0, window, cx)))
                        .child(
                            h_flex()
                                .gap_1()
                                .text_size(scaled(12.))
                                .font_semibold()
                                .child(detected.open.clone())
                                .when(selected, |this| this.child(ENTER)),
                        ),
                ),
        )
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        div()
            .id("spotlight-rows")
            .role(Role::ListBox)
            .track_scroll(&self.scroll)
            .flex_initial()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .my_2()
            .children(self.rows.iter().enumerate().filter_map(|(ix, row)| {
                let Row::Entry(entry) = *row else {
                    return None;
                };
                let entry = self.entries.get(entry)?;
                let selected = ix == self.selected;
                Some(
                    h_flex()
                        .id(("spotlight-row", ix))
                        .role(Role::ListBoxOption)
                        .aria_selected(selected)
                        .aria_label(entry.title.clone())
                        .gap_2p5()
                        .px_2p5()
                        .py_2()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(scaled(12.5))
                        .line_height(relative(1.4))
                        .text_color(if selected {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .when(selected, |this| this.bg(theme.list_active))
                        .hover(|this| this.bg(theme.list_hover).text_color(theme.foreground))
                        .on_click(cx.listener(move |this, _, window, cx| this.open(ix, window, cx)))
                        .child(entry.icon.view().with_size(px(15.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(format!("{} — {}", entry.title, entry.about)),
                        )
                        .children(
                            entry
                                .shortcut
                                .clone()
                                .map(|shortcut| key_chip(shortcut, cx)),
                        ),
                )
            }))
            .when(self.rows.is_empty(), |this| {
                this.child(
                    div()
                        .px_2p5()
                        .py_4()
                        .text_center()
                        .text_size(scaled(12.5))
                        .text_color(theme.muted_foreground)
                        .child(t(quick_nav::Text::SpotlightNoMatch, cx)),
                )
            })
    }

    fn hints(&self, cx: &App) -> impl IntoElement {
        let hint = |keys: &'static str, does: quick_nav::Text| {
            h_flex()
                .gap_1p5()
                .child(key_chip(keys, cx))
                .child(t(Str::from(does), cx))
        };
        h_flex()
            .flex_none()
            .gap_4()
            .px_4()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .text_size(scaled(11.))
            .text_color(faint(cx))
            .child(hint(ARROWS, quick_nav::Text::HintMove))
            .child(hint(ENTER, quick_nav::Text::HintOpen))
            .child(hint(ESCAPE, quick_nav::Text::HintClose))
    }
}

/// The keys as they are printed, the same in every language.
const ENTER: &str = "↵";
const ESCAPE: &str = "ESC";
const ARROWS: &str = "↑↓";

impl Render for Spotlight {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("List")
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.step(true, cx)))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.open(this.selected, window, cx)),
            )
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(RADIUS - BEZEL))
            .bg(cx.theme().sidebar)
            .child(self.search_row(cx))
            .children(self.formats(cx))
            .children(self.banner(cx))
            .child(self.list(cx))
            .child(self.hints(cx))
    }
}

/// Opens the Spotlight over the window, with the banner already selected when
/// the clipboard was recognised and the first tool selected otherwise.
pub(super) fn open(
    layout: WeakEntity<Layout>,
    clipboard: Option<Detected>,
    allowed: Vec<Detector>,
    entries: Vec<Entry>,
    window: &mut Window,
    cx: &mut App,
) {
    let spotlight = cx.new(|cx| Spotlight::new(layout, clipboard, allowed, entries, window, cx));
    spotlight
        .read(cx)
        .query
        .clone()
        .update(cx, |query, cx| query.focus(window, cx));

    window.open_dialog(cx, move |dialog, window, cx| {
        let viewport = window.viewport_size();
        let top = viewport.height / 7.;
        let width = px(WIDTH).min(viewport.width - px(EDGE * 2.));
        let height = viewport.height - top - px(EDGE + BEZEL * 2.);
        let spotlight = spotlight.clone();
        dialog
            .w(width)
            .p(px(BEZEL))
            .margin_top(top)
            .rounded(px(RADIUS))
            .bg(cx.theme().popover)
            .border_color(cx.theme().input)
            .close_button(false)
            .content(move |content, _, _| {
                content.child(
                    v_flex()
                        .w(width - px(BEZEL * 2. + 2.))
                        .max_h(height)
                        .child(spotlight.clone()),
                )
            })
    });
}

#[cfg(test)]
mod tests {
    use super::{Row, SNIPPET_CHARS, rows, snippet, step};

    const TITLES: [&str; 4] = ["API Explorer", "Docker", "JSON Formatter", "Settings"];

    #[test]
    fn an_empty_query_lists_every_entry_after_the_paste() {
        assert_eq!(
            rows(true, &TITLES, ""),
            [
                Row::Detected,
                Row::Entry(0),
                Row::Entry(1),
                Row::Entry(2),
                Row::Entry(3)
            ]
        );
        assert_eq!(rows(false, &TITLES, "").first(), Some(&Row::Entry(0)));
    }

    /// The paste row is always first, so `Enter` with nothing moved routes it —
    /// the one-key path.
    #[test]
    fn a_query_filters_by_name_case_insensitively_and_keeps_the_order() {
        assert_eq!(
            rows(false, &TITLES, "o"),
            [Row::Entry(0), Row::Entry(1), Row::Entry(2)]
        );
        assert_eq!(rows(false, &TITLES, "json"), [Row::Entry(2)]);
        assert_eq!(rows(true, &TITLES, "DOCK"), [Row::Detected, Row::Entry(1)]);
        assert_eq!(rows(false, &TITLES, "zzz"), []);
    }

    #[test]
    fn the_arrows_go_around_the_ends() {
        assert_eq!(step(0, 3, true), 1);
        assert_eq!(step(2, 3, true), 0);
        assert_eq!(step(0, 3, false), 2);
        assert_eq!(step(0, 0, true), 0);
        assert_eq!(step(0, 0, false), 0);
    }

    #[test]
    fn the_snippet_is_one_collapsed_line_cut_on_a_character() {
        assert_eq!(snippet("\n\n  curl   -X POST\n  -d x"), "curl -X POST");
        assert_eq!(snippet(""), "");

        let long = "é".repeat(SNIPPET_CHARS + 10);
        let cut = snippet(&long);
        assert_eq!(cut.chars().count(), SNIPPET_CHARS + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(
            snippet(&"a".repeat(SNIPPET_CHARS)),
            "a".repeat(SNIPPET_CHARS)
        );
    }
}
