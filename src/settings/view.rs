use std::{cell::Cell, rc::Rc};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::appearance::{self, Swatches, swatches};
use super::general::{self, StartupStatus};
use super::pages::{Section, heading, highlighted, scaled, track};
use super::quick_nav::{self, PatternField, pattern_fields};
use super::search::{Setting, find};
use super::{
    DismissSettingsResults, NextSettingsResult, PreviousSettingsResult, SEARCH_CONTEXT, features,
};
use crate::app_icon::AppIcon;
use crate::i18n::{Language, LanguageExt as _, shell, t};
use crate::layout::Layout;

/// The left column's width, and what it gives up on a page too narrow to hold
/// it beside a row of controls.
const COLUMN_WIDTH: f32 = 224.;
const NARROW_COLUMN_WIDTH: f32 = 200.;
const NARROW_PAGE: f32 = 640.;
/// The section's own padding and the widest it is laid out.
const CONTENT_PADDING_X: f32 = 28.;
const NARROW_CONTENT_PADDING_X: f32 = 16.;
const CONTENT_PADDING_Y: f32 = 22.;
const CONTENT_MAX_WIDTH: f32 = 760.;

/// The left column's width, the section's side padding and the section's own
/// width, on a page this wide.
pub(super) fn columns(page: Pixels) -> (Pixels, Pixels, Pixels) {
    let (column, padding) = if page < px(NARROW_PAGE) {
        (px(NARROW_COLUMN_WIDTH), px(NARROW_CONTENT_PADDING_X))
    } else {
        (px(COLUMN_WIDTH), px(CONTENT_PADDING_X))
    };
    let content = page - column - padding * 2.;
    (column, padding, content.min(px(CONTENT_MAX_WIDTH)))
}

/// The Settings page: the search field and section list on the left, the open
/// section on the right.
pub(super) struct SettingsView {
    search: Entity<InputState>,
    /// What the query finds, best first, and which one Enter takes. Listed in
    /// the left column in place of the sections while there is a query.
    results: Vec<Setting>,
    selected: usize,
    /// The pane the Features section edits. See [`super::page`] for why it is
    /// weak.
    layout: WeakEntity<Layout>,
    section: Section,
    /// Where the last jump landed, marked until the next one so the setting is
    /// obvious on arrival.
    highlight: Option<Setting>,
    patterns: Vec<PatternField>,
    /// This field-local snapshot keeps the OS reader out of render.
    start_with_os: Rc<Cell<StartupStatus>>,
    /// The theme cards' colours, resolved once per open rather than per frame.
    swatches: Rc<[Swatches]>,
    /// The language the search field's placeholder was last set in.
    language: Language,
}

impl SettingsView {
    pub(super) fn new(
        layout: WeakEntity<Layout>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(shell::Text::SearchSettingsPlaceholder, cx))
        });
        cx.subscribe_in(
            &search,
            window,
            |this, search, event, window, cx| match event {
                InputEvent::Change => {
                    this.results = find(&search.read(cx).value(), cx);
                    this.selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(setting) = this.results.get(this.selected).copied() {
                        this.navigate_to(setting, window, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();

        let start_with_os = Rc::new(Cell::new(StartupStatus::Loading));

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let start_with_os = start_with_os.clone();
            cx.spawn(async move |_, cx| {
                // SMAppService's headers do not mark these selectors as
                // main-thread-only, so this (and Windows' registry read) can
                // run off the UI thread. The first Settings frame therefore
                // paints before the potentially slow OS query completes.
                let status = cx
                    .background_executor()
                    .spawn(async move { StartupStatus::read_once(crate::tray::startup::enabled) })
                    .await;
                cx.update(|cx| {
                    start_with_os.set(status);
                    cx.refresh_windows();
                });
            })
            .detach();
        }

        Self {
            search,
            results: Vec::new(),
            selected: 0,
            layout,
            section: Section::Appearance,
            highlight: None,
            patterns: pattern_fields(window, cx),
            start_with_os,
            swatches: swatches(cx),
            language: Language::current(cx),
        }
    }

    pub(super) fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.highlight = None;
        cx.notify();
    }

    /// Opens the setting's section, marks it, and gives the section list back.
    fn navigate_to(&mut self, setting: Setting, window: &mut Window, cx: &mut Context<Self>) {
        self.section = setting.section();
        self.highlight = Some(setting);
        self.clear_search(window, cx);
    }

    /// `set_value` suppresses the `Change` event, so the results go by hand.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.results.clear();
        cx.notify();
    }

    fn searching(&self, cx: &App) -> bool {
        !self.search.read(cx).value().trim().is_empty()
    }

    /// Escape with a query dismisses it; Escape without one propagates, letting
    /// the input and finally the pane handle it as before.
    fn dismiss_results(
        &mut self,
        _: &DismissSettingsResults,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.searching(cx) {
            self.clear_search(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn next_result(&mut self, _: &NextSettingsResult, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = (self.selected + 1).min(self.results.len().saturating_sub(1));
        cx.notify();
    }

    fn previous_result(
        &mut self,
        _: &PreviousSettingsResult,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = self.selected.saturating_sub(1);
        cx.notify();
    }

    /// An `InputState` keeps the placeholder it was given, so a language change
    /// has to hand it the new one.
    fn sync_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        if self.language != language {
            self.language = language;
            self.search.update(cx, |search, cx| {
                let placeholder = t(shell::Text::SearchSettingsPlaceholder, cx);
                search.set_placeholder(placeholder, window, cx);
            });
        }
    }

    fn left_column(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let entries: Vec<AnyElement> = if self.searching(cx) {
            self.results
                .iter()
                .enumerate()
                .map(|(ix, &setting)| {
                    column_button(("settings-result", ix), ix == self.selected, cx)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate_to(setting, window, cx);
                        }))
                        .child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .text_size(scaled(12.5))
                                .child(div().w_full().truncate().child(t(setting.label(), cx)))
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_size(scaled(10.5))
                                        .text_color(theme.sidebar_foreground)
                                        .child(t(setting.section().title(), cx)),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        } else {
            Section::ALL
                .into_iter()
                .enumerate()
                .map(|(ix, section)| {
                    column_button(("settings-section", ix), section == self.section, cx)
                        .on_click(cx.listener(move |this, _, _, cx| this.show(section, cx)))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(9.))
                                .text_size(scaled(12.5))
                                .child(section.icon().view().with_size(px(15.)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(t(section.title(), cx)),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        };
        let nothing_found = self.searching(cx) && self.results.is_empty();

        v_flex()
            .key_context(SEARCH_CONTEXT)
            .on_action(cx.listener(Self::dismiss_results))
            .on_action(cx.listener(Self::next_result))
            .on_action(cx.listener(Self::previous_result))
            .flex_shrink_0()
            .w(width)
            .h_full()
            .bg(theme.tab_bar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .h(px(40.))
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(scaled(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(shell::Text::Settings, cx)),
            )
            .child(
                div().px_2().pt_2().pb_1().child(
                    Input::new(&self.search)
                        .small()
                        .h(px(29.))
                        .bg(track(cx))
                        .border_color(theme.border)
                        .text_size(scaled(12.))
                        .prefix(
                            AppIcon::Search
                                .view()
                                .with_size(px(13.))
                                .text_color(theme.sidebar_foreground),
                        ),
                ),
            )
            .child(
                v_flex()
                    .id("settings-column")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .py(px(10.))
                    .gap_0p5()
                    .children(entries)
                    .when(nothing_found, |this| {
                        this.child(
                            div()
                                .px(px(10.))
                                .text_size(scaled(11.5))
                                .text_color(theme.sidebar_foreground)
                                .child(t(shell::Text::NoSettingsMatch, cx)),
                        )
                    }),
            )
    }

    fn content(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let highlight = self.highlight;
        let heading = heading(self.section, cx);
        let content = v_flex()
            .debug_selector(|| "settings-content".into())
            .w(width)
            .gap(px(18.));
        match self.section {
            // The mode sits by the title because it is about every card below.
            Section::Appearance => content
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .justify_between()
                        .gap_2()
                        .child(heading.flex_1().min_w(px(180.)))
                        .child(
                            appearance::mode_control(cx)
                                .when(highlight == Some(Setting::ThemeMode), |this| {
                                    highlighted(this, cx)
                                }),
                        ),
                )
                .children(appearance::section(&self.swatches, width, highlight, cx)),
            Section::General => {
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                let startup = Some(general::start_with_os_control(
                    self.start_with_os.clone(),
                    cx,
                ));
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let startup = None;
                content
                    .child(heading)
                    .child(general::section(startup, highlight, cx))
            }
            Section::QuickNavigation => {
                content
                    .child(heading)
                    .child(quick_nav::section(&self.patterns, highlight, cx))
            }
            Section::Features => {
                content
                    .child(heading)
                    .child(features::section(&self.layout, highlight, cx))
            }
        }
    }
}

/// One entry of the left column, a section or a search result.
fn column_button(id: impl Into<ElementId>, active: bool, cx: &App) -> Button {
    let theme = cx.theme();
    Button::new(id)
        .ghost()
        .selected(active)
        .w_full()
        .min_w_0()
        .h_auto()
        .px(px(10.))
        .py_2()
        .rounded(theme.radius)
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active {
            theme.sidebar_accent_foreground
        } else {
            theme.muted_foreground
        })
        .bg(if active {
            theme.sidebar_accent
        } else {
            transparent_black()
        })
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_language(window, cx);
        let page = self
            .layout
            .upgrade()
            .map_or(window.viewport_size().width, |layout| {
                layout.read(cx).page_width(window)
            });
        let (column, padding, content) = columns(page);

        h_flex()
            .size_full()
            .items_stretch()
            .child(self.left_column(column, cx))
            .child(
                div()
                    // Per section, so each opens at its own top.
                    .id(("settings-page", self.section as usize))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(padding)
                    .py(px(CONTENT_PADDING_Y))
                    .overflow_y_scrollbar()
                    .child(self.content(content, cx)),
            )
    }
}
