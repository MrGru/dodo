//! One JSON document: an editor, its own indent setting and its own error, as
//! a panel in the workspace's dock.
//!
//! The toolbar is the redesign's: Format / Minify / Sort Keys, the indent
//! dropdown and a live validity badge on the left; the Split Tree / Raw Only
//! switch and Copy on the right. The badge and the tree follow the text
//! [`CHECK_DELAY`] after the last keystroke rather than on every one, so a
//! large document does not re-parse per character. Everything that does not
//! need a window lives in [`crate::outline`].
//!
//! The tree sits beside the editor, or under it when the window is narrower
//! than [`NARROW_WIDTH`] — the same breakpoint the design stacks its panes at.

use std::collections::HashSet;
use std::time::Duration;

use dodo_ui::{code_editor, faint, ghost, primary, scaled, segmented, surface, tag};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dock::{
    BasePanel, Panel, PanelControl, PanelEvent, PanelInfo, PanelState, TabGroup,
};
use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{EditorState, InputEvent, Paste, Position};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tree::{TreeEvent, TreeState, tree};
use gpui_kit::component::{ActiveTheme, Icon, IconName, IndexPath, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{Language, LanguageExt, Str, json_formatter, shared, t};
use crate::outline::{self, Key, Kind, Rewrite, Validity};
use crate::persist::{MAX_TAB_BYTES, TAB_PANEL};
use crate::{JsonFormatter, TabData, is_json_document};

/// The indentation width options offered in the dropdown, in spaces.
const INDENT_OPTIONS: [usize; 3] = [2, 3, 4];

/// How long the text must be still before the badge and the tree catch up.
pub(crate) const CHECK_DELAY: Duration = Duration::from_millis(150);

/// Below this window width the tree goes under the editor instead of beside it.
const NARROW_WIDTH: f32 = 960.;

/// One tree level's indent, the pane's side padding, and a row's height: the
/// design's 12px text at a line height of 1.75.
const TREE_INDENT: f32 = 16.;
const TREE_PADDING: f32 = 14.;
const TREE_ROW_HEIGHT: f32 = 21.;

/// The indent dropdown's width, which holds its longest label.
const INDENT_WIDTH: f32 = 150.;

/// A code editor, its toolbar and, unless switched to Raw Only, a tree of the
/// document. Format, Minify and Sort Keys rewrite the editor in place; invalid
/// JSON surfaces the parser error both as a message and as an inline
/// diagnostic (wavy underline) at the offending location.
///
/// The error is kept as a [`Str`] rather than a rendered string so that it is
/// re-translated when the language changes while it is on screen.
pub(crate) struct JsonTab {
    /// The "3" of "JSON 3".
    pub(crate) number: usize,
    pub(crate) workspace: WeakEntity<JsonFormatter>,
    /// The tab's own focus, deliberately not the editor's: selecting a tab
    /// focuses this, which leaves `Cmd+V` outside any text input and so free
    /// to open a new tab. The editor takes focus when it is clicked.
    pub(crate) focus: FocusHandle,
    pub(crate) input: Entity<EditorState>,
    pub(crate) indent: Entity<SelectState<Vec<SharedString>>>,
    pub(crate) error: Option<Str>,
    /// What the badge says, as of the last check.
    pub(crate) validity: Validity,
    /// The keys in the document, while it is valid.
    keys: usize,
    /// The view switch: the editor alone rather than beside the tree.
    pub(crate) raw_only: bool,
    pub(crate) tree: Entity<TreeState>,
    /// The tree holds a document. It keeps the last one that parsed while the
    /// text is invalid, as the design does, so typing does not blank it.
    pub(crate) has_tree: bool,
    /// Pointers of the branches the user folded, kept across edits.
    collapsed: HashSet<SharedString>,
    /// The pending debounced check. Dropping it cancels it.
    check: Option<Task<()>>,
    /// The language the editor placeholder and dropdown labels were built for.
    /// Those live inside library state rather than being rebuilt every frame,
    /// so [`Self::sync_language`] pushes new text into them when this goes stale.
    language: Language,
    _subscriptions: [Subscription; 3],
}

/// A restored panel's saved state. `persist::read` has already refused a file
/// where this would not parse, so the fallback is an empty tab.
pub(crate) fn data_from(info: &PanelInfo) -> TabData {
    let parsed = match info {
        PanelInfo::Panel(value) => serde_json::from_value(value.clone()).ok(),
        _ => None,
    };
    parsed.unwrap_or(TabData {
        number: 1,
        indent: INDENT_OPTIONS[0],
        text: String::new(),
        too_large: false,
        raw_only: false,
    })
}

/// The label of both ways to close a tab: the X and the menu entry.
pub(crate) fn close_label(cx: &App) -> SharedString {
    t(json_formatter::Text::CloseTab, cx)
}

impl JsonTab {
    pub(crate) fn new(
        number: usize,
        workspace: WeakEntity<JsonFormatter>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = Language::current(cx);
        let placeholder = t(json_formatter::Text::JsonPlaceholder, cx);
        let input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .placeholder(placeholder)
        });

        let options = indent_options(cx);
        let indent = cx.new(|cx| SelectState::new(options, Some(IndexPath::default()), window, cx));
        let tree = cx.new(|cx| TreeState::new(cx));

        // `set_value` emits neither, so loading and formatting mark their own.
        let subscriptions = [
            cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.changed(cx);
                    this.schedule_check(cx);
                }
            }),
            cx.subscribe(&tree, |this: &mut Self, _, event: &TreeEvent, _| {
                match event {
                    TreeEvent::Collapsed(id) => this.collapsed.insert(id.clone()),
                    TreeEvent::Expanded(id) => this.collapsed.remove(id),
                };
            }),
            cx.subscribe(
                &indent,
                |this: &mut Self, _, _: &SelectEvent<Vec<SharedString>>, cx| this.changed(cx),
            ),
        ];

        Self {
            number,
            workspace,
            focus: cx.focus_handle(),
            input,
            indent,
            error: None,
            validity: Validity::Empty,
            keys: 0,
            raw_only: false,
            tree,
            has_tree: false,
            collapsed: HashSet::new(),
            check: None,
            language,
            _subscriptions: subscriptions,
        }
    }

    /// A tab as it was saved. The workspace fills in `workspace` once the dock
    /// has finished loading.
    pub(crate) fn restore(data: TabData, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(data.number, WeakEntity::new_invalid(), window, cx);
        if let Some(row) = INDENT_OPTIONS
            .iter()
            .position(|width| *width == data.indent)
        {
            this.indent.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::default().row(row)), window, cx);
            });
        }
        this.input.update(cx, |state, cx| {
            state.set_value(data.text, window, cx);
        });
        this.raw_only = data.raw_only;
        this.refresh(cx);
        if data.too_large {
            this.error = Some(json_formatter::Text::TooLargeToKeep.into());
        }
        this
    }

    /// Something that is saved has changed.
    fn changed(&self, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        // Deferred: the workspace may be the one updating us.
        cx.defer(move |cx| {
            _ = workspace.update(cx, |workspace, cx| workspace.schedule_save(cx));
        });
    }

    /// Asks the workspace to close this tab.
    fn request_close(
        workspace: &WeakEntity<JsonFormatter>,
        tab: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (workspace, tab) = (workspace.clone(), tab.clone());
        // Deferred: the workspace reads every tab, this one included.
        window.defer(cx, move |window, cx| {
            let Some(tab) = tab.upgrade() else {
                return;
            };
            _ = workspace.update(cx, |workspace, cx| {
                workspace.request_close(&tab, window, cx);
            });
        });
    }

    pub(crate) fn offers_close(&self, cx: &App) -> bool {
        self.workspace
            .upgrade()
            .is_some_and(|workspace| workspace.read(cx).tabs.len() > 1)
    }

    /// Re-pushes the localized strings that library widgets hold internally.
    /// Cheap and idempotent: it does nothing unless the language changed.
    fn sync_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        if language == self.language {
            return;
        }
        self.language = language;

        let placeholder = t(json_formatter::Text::JsonPlaceholder, cx);
        self.input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });

        let options = indent_options(cx);
        self.indent.update(cx, |state, cx| {
            let selected = state.selected_index(cx);
            state.set_items(options, window, cx);
            // `set_items` swaps the item list but leaves the trigger showing the
            // old item; re-selecting refreshes it from the new list.
            state.set_selected_index(selected, window, cx);
            cx.notify();
        });
    }

    /// Nothing but whitespace in the editor: a paste may take this tab over.
    pub(crate) fn is_empty(&self, cx: &App) -> bool {
        self.input
            .read(cx)
            .text()
            .chars()
            .all(|c| c.is_whitespace())
    }

    /// Loads text into the editor and formats it in one act. Invalid JSON
    /// surfaces exactly as it does when the user presses Format.
    pub(crate) fn load(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            cx.notify();
        });
        self.format(window, cx);
    }

    /// The paste rule inside the editor: an empty editor takes a JSON document
    /// whole and formats it. `false` means the editor's own paste should run —
    /// it already has text, the clipboard is not JSON, or the focused input is
    /// some other one (the editor's search box).
    pub(crate) fn paste_into_empty_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.input.read(cx).focus_handle(cx).is_focused(window) || !self.is_empty(cx) {
            return false;
        }
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| is_json_document(text))
        else {
            return false;
        };
        self.load(text, window, cx);
        true
    }

    /// The currently selected indent width in spaces (defaults to 2).
    fn indent_width(&self, cx: &App) -> usize {
        self.indent
            .read(cx)
            .selected_index(cx)
            .and_then(|ip| INDENT_OPTIONS.get(ip.row).copied())
            .unwrap_or(INDENT_OPTIONS[0])
    }

    pub(crate) fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rewrite(Rewrite::Format, window, cx);
    }

    /// Format, Minify or Sort Keys, in place. Text that does not parse is
    /// left alone and its error shown, the same for all three.
    pub(crate) fn rewrite(
        &mut self,
        rewrite: Rewrite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.changed(cx);
        let source = self.input.read(cx).value().to_string();
        let width = self.indent_width(cx);

        match outline::rewrite(&source, rewrite, width) {
            Ok(rewritten) => {
                self.error = None;
                self.input.update(cx, |state, cx| {
                    state.set_value(rewritten, window, cx);
                    if let Some(diagnostics) = state.diagnostics_mut() {
                        diagnostics.clear();
                    }
                    cx.notify();
                });
            }
            Err(err) => {
                // serde_json reports 1-based line/column; diagnostics use 0-based.
                let line = (err.line().max(1) - 1) as u32;
                let column = (err.column().max(1) - 1) as u32;
                // `err`'s own wording is serde_json's, in English; the frame
                // around it is ours and is translated.
                let error = json_formatter::Text::InvalidJson {
                    line: err.line(),
                    column: err.column(),
                    detail: err.to_string(),
                };
                let message = t(error.clone(), cx);
                self.error = Some(error.into());

                self.input.update(cx, |state, cx| {
                    let text = state.text().clone();
                    if let Some(diagnostics) = state.diagnostics_mut() {
                        diagnostics.reset(&text);
                        let start = Position::new(line, column);
                        let end = Position::new(line, column.saturating_add(1));
                        diagnostics.push(
                            Diagnostic::new(start..end, message.clone())
                                .with_severity(DiagnosticSeverity::Error),
                        );
                    }
                    cx.notify();
                });
            }
        }

        self.refresh(cx);
    }

    /// Re-checks the text [`CHECK_DELAY`] after the latest edit.
    fn schedule_check(&mut self, cx: &mut Context<Self>) {
        self.check = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_DELAY).await;
            _ = this.update(cx, |this, cx| this.refresh(cx));
        }));
    }

    /// Brings the badge and the tree up to date with the text. Text that now
    /// parses also clears a Format error left from before it was fixed.
    // ponytail: parses on the main thread, ~10 ms per MB; move the parse to
    // the background executor if large documents make typing stutter.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let (validity, value) = outline::check(&text);
        self.validity = validity;
        self.keys = value.as_ref().map_or(0, outline::count_keys);
        match (validity, value) {
            (Validity::Empty, _) => self.set_tree(None, cx),
            (_, Some(value)) => {
                if !self.raw_only {
                    self.set_tree(Some(&value), cx);
                }
                if self.error.take().is_some() {
                    self.input.update(cx, |state, _| {
                        if let Some(diagnostics) = state.diagnostics_mut() {
                            diagnostics.clear();
                        }
                    });
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn set_tree(&mut self, value: Option<&serde_json::Value>, cx: &mut Context<Self>) {
        let items = value.map_or_else(Vec::new, |value| outline::items(value, &self.collapsed));
        self.has_tree = value.is_some();
        self.tree.update(cx, |tree, cx| tree.set_items(items, cx));
    }

    fn set_raw_only(&mut self, raw_only: bool, cx: &mut Context<Self>) {
        if self.raw_only == raw_only {
            return;
        }
        self.raw_only = raw_only;
        self.changed(cx);
        // The tree is not kept up to date while it is hidden.
        self.refresh(cx);
    }

    fn copy(&self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    /// The badge's caption and colour; `None` for an empty editor.
    fn badge(&self, cx: &App) -> Option<(SharedString, Hsla)> {
        match self.validity {
            Validity::Empty => None,
            Validity::Valid { bytes } => Some((
                t(
                    json_formatter::Text::ValidBadge {
                        size: outline::size(bytes),
                    },
                    cx,
                ),
                cx.theme().success,
            )),
            Validity::Invalid { line, column } => Some((
                t(json_formatter::Text::InvalidBadge { line, column }, cx),
                cx.theme().danger,
            )),
        }
    }

    /// The badge's caption, for the shell's status bar.
    pub(crate) fn badge_text(&self, cx: &App) -> Option<SharedString> {
        self.badge(cx).map(|(text, _)| text)
    }

    /// "11 keys", for the status bar; `None` for a document without any.
    pub(crate) fn key_count(&self, cx: &App) -> Option<SharedString> {
        (self.keys > 0).then(|| t(json_formatter::Text::KeyCount(self.keys), cx))
    }

    /// Tells the workspace this is the tab a paste from outside it should
    /// consider. Deferred, because the workspace may be the one updating us.
    fn mark_last_used(&self, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let tab = cx.weak_entity();
        cx.defer(move |cx| {
            _ = workspace.update(cx, |workspace, _| workspace.last = Some(tab));
        });
    }
}

impl BasePanel for JsonTab {
    fn panel_name(&self) -> &'static str {
        TAB_PANEL
    }

    /// Never, as far as the dock is concerned: see the crate doc.
    fn closable(&self, _: &App) -> bool {
        false
    }

    fn dump(&self, cx: &App) -> PanelState {
        let text = self.input.read(cx).text();
        let too_large = text.len() > MAX_TAB_BYTES;
        let data = TabData {
            number: self.number,
            indent: self.indent_width(cx),
            text: if too_large {
                String::new()
            } else {
                text.to_string()
            },
            // An over-limit tab restores empty; it stays marked until it is
            // given text again, or a second restart would drop the notice.
            too_large: too_large
                || (text.len() == 0
                    && self.error == Some(json_formatter::Text::TooLargeToKeep.into())),
            raw_only: self.raw_only,
        };
        PanelState {
            info: PanelInfo::panel(serde_json::to_value(data).unwrap_or_default()),
            ..PanelState::new(TAB_PANEL)
        }
    }

    fn zoomable(&self, _: &App) -> bool {
        false
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.mark_last_used(cx);
        }
    }

    fn on_added_to(&mut self, _: WeakEntity<TabGroup>, _: &mut Window, cx: &mut Context<Self>) {
        // A tab dropped into another group arrives already displayed, and is
        // not told it is active a second time.
        cx.notify();
    }

    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let id = cx.entity_id();
        cx.defer(move |cx| {
            _ = workspace.update(cx, |workspace, _| {
                workspace.tabs.retain(|tab| tab.entity_id() != id);
            });
        });
    }
}

impl Panel for JsonTab {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (workspace, tab) = (self.workspace.clone(), cx.weak_entity());
        let offers_close = self.offers_close(cx);
        h_flex()
            .id(("json-tab-title", self.number))
            .gap_1()
            .text_size(scaled(12.))
            .font_weight(FontWeight::MEDIUM)
            .child(t(json_formatter::Text::TabTitle(self.number), cx))
            .when(offers_close, |this| {
                let (aux_workspace, aux_tab) = (workspace.clone(), tab.clone());
                this.on_aux_click(move |event, window, cx| {
                    if event.is_middle_click() {
                        cx.stop_propagation();
                        Self::request_close(&aux_workspace, &aux_tab, window, cx);
                    }
                })
                .child(
                    Button::new(("close-json-tab", self.number))
                        .icon(IconName::Close)
                        .accessibility_label(close_label(cx))
                        .debug_selector({
                            let number = self.number;
                            move || format!("json-tab-close-{number}")
                        })
                        .xsmall()
                        .ghost()
                        .text_color(faint(cx))
                        .tab_stop(false)
                        .on_click(move |_, window, cx| {
                            // Closing must not also select the tab.
                            cx.stop_propagation();
                            Self::request_close(&workspace, &tab, window, cx);
                        }),
                )
            })
    }

    fn dropdown_menu(
        &mut self,
        menu: PopupMenu,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if !self.offers_close(cx) {
            return menu;
        }
        let (workspace, tab) = (self.workspace.clone(), cx.weak_entity());
        menu.item(
            PopupMenuItem::new(close_label(cx))
                .on_click(move |_, window, cx| Self::request_close(&workspace, &tab, window, cx)),
        )
    }

    fn zoom_control(&self, _: &App) -> Option<PanelControl> {
        None
    }

    fn toolbar_buttons(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<Vec<Button>> {
        Some(vec![
            Button::new("new-json-tab")
                .icon(IconName::Plus)
                .tooltip(t(json_formatter::Text::NewTab, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    // Deferred: the workspace reads every tab, this one included.
                    let workspace = this.workspace.clone();
                    let beside = cx.entity();
                    window.defer(cx, move |window, cx| {
                        _ = workspace.update(cx, |workspace, cx| {
                            workspace.open_empty_tab(&beside, window, cx);
                        });
                    });
                })),
        ])
    }
}

impl EventEmitter<PanelEvent> for JsonTab {}

impl Focusable for JsonTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for JsonTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_language(window, cx);

        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.mark_last_used(cx)))
            // Capture phase: the editor's own `Paste` handler is deeper and
            // would otherwise always win.
            .capture_action(cx.listener(|this, _: &Paste, window, cx| {
                if this.paste_into_empty_editor(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(self.render_toolbar(cx))
            .when_some(
                self.error.clone().map(|error| t(error, cx)),
                |this, error| {
                    this.child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().danger.opacity(0.1))
                            .text_color(cx.theme().danger)
                            .text_size(scaled(12.))
                            .px(px(14.))
                            .py_2()
                            .child(error),
                    )
                },
            )
            .child(self.render_body(window, cx))
    }
}

impl JsonTab {
    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on_rewrite = |rewrite: Rewrite| {
            cx.listener(move |this, _: &ClickEvent, window, cx| this.rewrite(rewrite, window, cx))
        };
        let theme = cx.theme();
        let indent = Select::new(&self.indent)
            .small()
            .title_prefix(format!("{} ", t(json_formatter::Text::IndentLabel, cx)))
            .icon(
                Icon::new(IconName::ChevronsUpDown)
                    .size(px(12.))
                    .text_color(faint(cx)),
            )
            .menu_width(px(150.))
            .h(px(28.))
            .px(px(10.))
            .bg(theme.secondary)
            .border_color(theme.border)
            .text_size(scaled(11.5))
            .text_color(theme.muted_foreground)
            .font_weight(FontWeight::MEDIUM);

        h_flex()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .justify_between()
            .gap_2p5()
            .px(px(14.))
            .py_2p5()
            .bg(surface(cx))
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        primary("format-json", t(shared::Text::FormatButton, cx), false)
                            .h(px(28.))
                            .on_click(on_rewrite(Rewrite::Format)),
                    )
                    .child(
                        ghost(
                            "minify-json",
                            t(json_formatter::Text::Minify, cx),
                            false,
                            cx,
                        )
                        .on_click(on_rewrite(Rewrite::Minify)),
                    )
                    .child(
                        ghost(
                            "sort-json-keys",
                            t(json_formatter::Text::SortKeys, cx),
                            false,
                            cx,
                        )
                        .on_click(on_rewrite(Rewrite::SortKeys)),
                    )
                    .child(div().w(scaled(INDENT_WIDTH)).child(indent))
                    .children(
                        self.badge(cx)
                            .map(|(label, color)| tag(label, Some(color), cx)),
                    ),
            )
            .child(
                h_flex().gap_2().child(self.render_view_switch(cx)).child(
                    ghost("copy-json", t(json_formatter::Text::Copy, cx), false, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                ),
            )
    }

    /// Split Tree | Raw Only.
    fn render_view_switch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = cx.weak_entity();
        segmented(
            "json-view",
            [
                (t(json_formatter::Text::SplitTree, cx), None),
                (t(json_formatter::Text::RawOnly, cx), None),
            ],
            usize::from(self.raw_only),
            move |ix, _, cx| {
                _ = tab.update(cx, |this, cx| this.set_raw_only(ix == 1, cx));
            },
            cx,
        )
    }

    fn render_body(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pane = || div().flex_1().min_h_0().min_w_0();
        let editor = pane().child(code_editor(&self.input, cx));
        if self.raw_only {
            return div().flex().flex_1().min_h_0().child(editor);
        }

        let narrow = window.viewport_size().width < px(NARROW_WIDTH);
        let tree = if self.has_tree {
            self.render_tree(cx).into_any_element()
        } else {
            div()
                .px(px(TREE_PADDING))
                .text_size(scaled(12.))
                .text_color(cx.theme().muted_foreground)
                .child(t(json_formatter::Text::TreePlaceholder, cx))
                .into_any_element()
        };
        div()
            .flex()
            .when(narrow, |this| this.flex_col())
            .flex_1()
            .min_h_0()
            .child(editor)
            .child(
                pane()
                    .map(|this| match narrow {
                        true => this.border_t_1(),
                        false => this.border_l_1(),
                    })
                    .border_color(cx.theme().border)
                    // Level with the editor's first line.
                    .pt(px(7.))
                    .child(tree),
            )
    }

    fn render_tree(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let mono = theme.mono_font_family.clone();
        let syntax = |name: &str, fallback: Hsla| {
            theme
                .highlight_theme
                .style(name)
                .and_then(|style| style.color)
                .unwrap_or(fallback)
        };
        // The editor's own colours, so a value reads the same on both sides.
        let (key, string, number, literal) = (
            syntax("property", theme.cyan),
            syntax("string", theme.green),
            syntax("number", theme.yellow),
            syntax("boolean", theme.magenta),
        );
        let (punctuation, marker) = (faint(cx), theme.muted_foreground);
        tree(&self.tree, move |ix, entry, _selected, _, _| {
            let item = entry.item();
            let chevron = entry.is_folder().then(|| {
                Icon::new(if entry.is_expanded() {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(px(11.))
                .flex_shrink_0()
                .text_color(marker)
            });
            let color = match outline::kind(&item.label) {
                Kind::Container => punctuation,
                Kind::String => string,
                Kind::Number => number,
                Kind::Literal => literal,
            };
            let name = outline::key(&item.id).map(|name| match name {
                Key::Name(name) => (name, key),
                Key::Index(ix) => (ix, punctuation),
            });
            ListItem::new(ix)
                .w_full()
                .h(scaled(TREE_ROW_HEIGHT))
                .py_0()
                .pl(px(TREE_INDENT * entry.depth() as f32 + TREE_PADDING))
                .pr(px(TREE_PADDING))
                .child(
                    h_flex()
                        .gap_1p5()
                        .font_family(mono.clone())
                        .text_size(scaled(12.))
                        .whitespace_nowrap()
                        .children(chevron)
                        .when_some(name, |row, (name, color)| {
                            row.child(
                                h_flex()
                                    .child(div().text_color(color).child(name))
                                    .child(div().text_color(punctuation).child(":")),
                            )
                        })
                        .child(div().text_color(color).child(item.label.clone())),
                )
        })
        .size_full()
    }
}

/// The indent-width dropdown labels in the active language, in `INDENT_OPTIONS`
/// order so a row index still maps to a width.
fn indent_options(cx: &App) -> Vec<SharedString> {
    INDENT_OPTIONS
        .iter()
        .map(|n| t(json_formatter::Text::IndentSpaces(*n), cx))
        .collect()
}
