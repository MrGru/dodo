//! One JSON document: an editor, its own indent setting and its own error, as
//! a panel in the workspace's dock.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dock::{BasePanel, Panel, PanelControl, PanelEvent, TabGroup};
use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{Editor, EditorState, Paste, Position};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{ActiveTheme, IconName, IndexPath, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use serde::Serialize as _;

use crate::i18n::{Language, LanguageExt, Str, json_formatter, shared, t};
use crate::{JsonFormatter, is_json_document};

/// The indentation width options offered in the dropdown, in spaces.
const INDENT_OPTIONS: [usize; 3] = [2, 3, 4];

/// A code editor plus a "Format" button and an indent-width dropdown.
/// Formatting pretty-prints the editor contents in place; invalid JSON surfaces
/// the parser error both as a message and as an inline diagnostic (wavy
/// underline) at the offending location.
///
/// The error is kept as a [`Str`] rather than a rendered string so that it is
/// re-translated when the language changes while it is on screen.
pub(crate) struct JsonTab {
    /// The "3" of "JSON 3".
    number: usize,
    workspace: WeakEntity<JsonFormatter>,
    /// The tab's own focus, deliberately not the editor's: selecting a tab
    /// focuses this, which leaves `Cmd+V` outside any text input and so free
    /// to open a new tab. The editor takes focus when it is clicked.
    pub(crate) focus: FocusHandle,
    pub(crate) input: Entity<EditorState>,
    pub(crate) indent: Entity<SelectState<Vec<SharedString>>>,
    error: Option<Str>,
    /// The language the editor placeholder and dropdown labels were built for.
    /// Those live inside library state rather than being rebuilt every frame,
    /// so [`Self::sync_language`] pushes new text into them when this goes stale.
    language: Language,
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

        Self {
            number,
            workspace,
            focus: cx.focus_handle(),
            input,
            indent,
            error: None,
            language,
        }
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

    fn pretty_print(value: &serde_json::Value, width: usize) -> String {
        let indent = " ".repeat(width);
        let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
        let mut buf = Vec::new();
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
        // Serializing a `serde_json::Value` into a String is infallible.
        value
            .serialize(&mut ser)
            .expect("serializing serde_json::Value cannot fail");
        String::from_utf8(buf).expect("serde_json emits valid UTF-8")
    }

    pub(crate) fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.input.read(cx).value().to_string();
        let width = self.indent_width(cx);

        match serde_json::from_str::<serde_json::Value>(&source) {
            Ok(value) => {
                let formatted = Self::pretty_print(&value, width);
                self.error = None;
                self.input.update(cx, |state, cx| {
                    state.set_value(formatted, window, cx);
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

        cx.notify();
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
        "JsonTab"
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
        t(json_formatter::Text::TabTitle(self.number), cx)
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
            .px_2()
            .pb_2()
            .gap_2()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.mark_last_used(cx)))
            // Capture phase: the editor's own `Paste` handler is deeper and
            // would otherwise always win.
            .capture_action(cx.listener(|this, _: &Paste, window, cx| {
                if this.paste_into_empty_editor(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("format-json")
                            .primary()
                            .label(t(shared::Text::FormatButton, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.format(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child(t(json_formatter::Text::IndentLabel, cx)),
                    )
                    .child(Select::new(&self.indent).small().w(px(120.))),
            )
            .when_some(
                self.error.clone().map(|error| t(error, cx)),
                |this, error| {
                    this.child(
                        div()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().danger)
                            .bg(cx.theme().danger.opacity(0.1))
                            .text_color(cx.theme().danger)
                            .text_sm()
                            .px_3()
                            .py_2()
                            .child(error),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        Editor::new(&self.input)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(cx.theme().mono_font_size)
                            .size_full(),
                    ),
            )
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
