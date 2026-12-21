//! The Spotlight: quick navigation as a centred overlay, opened by
//! `Cmd`/`Ctrl`+`K`, the title bar's omnibar and the rail's Quick Nav entry.
//!
//! **It presents quick navigation; it does not re-decide it.** The clipboard
//! goes through [`QuickNav::detect`] — the same feature switch, the same
//! [`Detector::ORDER`], the same rule that a switched-off tool is not a paste
//! target (the caller's `allowed`) — so what the first row offers is exactly
//! where `Cmd`+`V` in normal mode would have jumped. The difference is that the
//! overlay shows the answer before anything moves, and one key — `Enter`, with
//! that row already selected — takes it. `Cmd`+`V` and `p` still jump directly;
//! only the omnibar's chord opens this.
//!
//! Text typed (or pasted) into the search box is run through the same detector,
//! so pasting a token into the box offers it the same way the clipboard does;
//! anything else filters the tool rows by name. The clipboard's row is shown
//! only while the box is empty, so a query never leaves `Enter` routing the
//! clipboard rather than the tool the user is typing the name of.
//!
//! **It is a [`Dialog`](gpui_kit::component::dialog), not a hand-drawn
//! layer**, because that is the only modal in this library that blocks the
//! pane underneath, traps focus, gives `Esc` and the backdrop their dismissal,
//! and hands focus back on close (`gpui-component-recipes`). Being in the
//! dialog layer also puts it outside the pane's `Dodo` key context, so none of
//! the pane's chords — `p`, `Cmd`+`V`, `Esc`'s leave-insert-mode — can fire
//! through it. The body is the library's searchable [`List`], which already
//! owns the query input, `Up`/`Down`, `Enter` and clicks.
//!
//! Detection runs once on open and once per query change, never in `render`:
//! it is bounded ([`crate::quick_nav::models::detect::MAX_INPUT_BYTES`]) but
//! not free, and a list redraws far more often than its query changes.

use std::rc::Rc;

use gpui_kit::component::list::{List, ListDelegate, ListItem, ListState};
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::*;

use super::{Layout, key_chip};
use crate::app_icon::AppIcon;
use crate::i18n::{quick_nav, shell, t};
use crate::quick_nav::QuickNav;
use crate::quick_nav::models::detect::Detector;
use crate::quick_nav::models::route::Route;
use crate::tools::View;

/// The card's preferred width and height. Both shrink to the window: the
/// list inside needs a definite height to lay its rows out in, so the card
/// is a fixed box rather than one that grows with its results.
const WIDTH: f32 = 600.;
const HEIGHT: f32 = 400.;
/// What the card keeps clear of the window's edges when it has to shrink.
const EDGE: f32 = 24.;
/// Every row is this tall — the list virtualizes on one row height — and a
/// recognised paste's two lines are what set it.
const ROW_HEIGHT: f32 = 44.;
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
    pub(super) shortcut: Option<SharedString>,
}

/// A recognised paste, with the text its row shows. Translated once, at
/// detection, rather than per frame.
pub(super) struct Detected {
    route: Route,
    title: SharedString,
    snippet: SharedString,
}

impl Detected {
    pub(super) fn new(route: Route, text: &str, cx: &App) -> Self {
        let detector = route.detector();
        let title = t(
            quick_nav::Text::OpenIn {
                kind: t(detector.kind(), cx).to_string(),
                tool: t(View::for_detector(detector).title(), cx).to_string(),
            },
            cx,
        );
        Self {
            route,
            title,
            snippet: snippet(text).into(),
        }
    }
}

/// One row of the list, as an index into what the delegate holds.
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

struct SpotlightDelegate {
    layout: WeakEntity<Layout>,
    /// The detectors whose tool the sidebar still lists — `Layout`'s answer,
    /// taken at open.
    allowed: Vec<Detector>,
    /// What the clipboard held at open, recognised.
    clipboard: Option<Rc<Detected>>,
    /// What the paste row shows now: the clipboard's while the query is empty,
    /// the query's own when it is recognised.
    detected: Option<Rc<Detected>>,
    entries: Vec<Entry>,
    rows: Vec<Row>,
    selected: Option<IndexPath>,
}

impl SpotlightDelegate {
    fn search(&mut self, query: &str, cx: &App) {
        self.detected = if query.is_empty() {
            self.clipboard.clone()
        } else {
            QuickNav::detect(query, &self.allowed, cx)
                .map(|route| Rc::new(Detected::new(route, query, cx)))
        };
        let titles: Vec<&str> = self
            .entries
            .iter()
            .map(|entry| entry.title.as_ref())
            .collect();
        self.rows = rows(self.detected.is_some(), &titles, query);
    }

    fn target(&self, row: Row) -> Option<Target> {
        match row {
            Row::Detected => Some(Target::Route(self.detected.as_ref()?.route.clone())),
            Row::Entry(ix) => Some(self.entries.get(ix)?.target.clone()),
        }
    }
}

impl ListDelegate for SpotlightDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.search(query, cx);
        Task::ready(())
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.rows.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let theme = cx.theme();
        let content = match *self.rows.get(ix.row)? {
            Row::Detected => {
                let detected = self.detected.as_ref()?;
                h_flex()
                    .gap_2p5()
                    .child(
                        AppIcon::Zap
                            .view()
                            .with_size(px(16.))
                            .text_color(theme.primary),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .text_ellipsis()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.primary)
                                    .child(detected.title.clone()),
                            )
                            .child(
                                div()
                                    .text_ellipsis()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(detected.snippet.clone()),
                            ),
                    )
                    .child(key_chip("↵", cx))
            }
            Row::Entry(entry) => {
                let entry = self.entries.get(entry)?;
                h_flex()
                    .gap_2p5()
                    .child(entry.icon.view().with_size(px(16.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .child(entry.title.clone()),
                    )
                    .children(
                        entry
                            .shortcut
                            .clone()
                            .map(|shortcut| key_chip(shortcut, cx)),
                    )
            }
        };
        Some(
            ListItem::new(ix.row)
                .h(px(ROW_HEIGHT))
                .child(content.w_full().items_center()),
        )
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        h_flex()
            .size_full()
            .justify_center()
            .px_4()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(t(quick_nav::Text::SpotlightNoMatch, cx))
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = ix;
    }

    /// `Enter`, or a click. The list is leased here, `Layout` is not — the
    /// dialog layer is not inside the pane — so the pane is updated directly.
    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let Some(target) = self
            .selected
            .and_then(|ix| self.rows.get(ix.row).copied())
            .and_then(|row| self.target(row))
        else {
            return;
        };
        window.close_dialog(cx);
        _ = self
            .layout
            .update(cx, |layout, cx| layout.go(target, window, cx));
    }
}

/// Opens the Spotlight over the window, with the paste row already selected
/// when the clipboard was recognised and the first tool selected otherwise.
pub(super) fn open(
    layout: WeakEntity<Layout>,
    clipboard: Option<Detected>,
    allowed: Vec<Detector>,
    entries: Vec<Entry>,
    window: &mut Window,
    cx: &mut App,
) {
    let clipboard = clipboard.map(Rc::new);
    let list = cx.new(|cx| {
        let mut delegate = SpotlightDelegate {
            layout,
            allowed,
            clipboard,
            detected: None,
            entries,
            rows: Vec::new(),
            selected: None,
        };
        delegate.search("", cx);
        ListState::new(delegate, window, cx).searchable(true)
    });
    list.update(cx, |state, cx| {
        state.set_selected_index(Some(IndexPath::default()), window, cx);
        state.focus(window, cx);
    });

    let placeholder = t(shell::Text::OmnibarPlaceholder, cx);
    window.open_dialog(cx, move |dialog, window, _| {
        let viewport = window.viewport_size();
        let top = viewport.height / 7.;
        let width = px(WIDTH).min(viewport.width - px(EDGE * 2.));
        let height = px(HEIGHT)
            .min(viewport.height - top - px(EDGE))
            .max(px(ROW_HEIGHT * 3.));
        let list = list.clone();
        let placeholder = placeholder.clone();
        dialog
            .w(width)
            .p_0()
            .margin_top(top)
            .close_button(false)
            .content(move |content, _, _| {
                content.child(
                    div()
                        .w(width)
                        .h(height)
                        .child(List::new(&list).search_placeholder(placeholder.clone())),
                )
            })
    });
}

#[cfg(test)]
mod tests {
    use super::{Row, SNIPPET_CHARS, rows, snippet};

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
