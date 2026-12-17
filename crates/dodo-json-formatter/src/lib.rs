//! dodo's JSON formatter tool: a workspace of JSON tabs.
//!
//! The binary consumes [`JsonFormatter`] and aliases this crate back to
//! `crate::json_formatter`, so its tool-table call site is unchanged.
//!
//! Tabs, their order, dragging them between groups, splitting and closing are
//! all gpui-component's `DockArea`; this crate only supplies the panel
//! ([`tab`]) and decides **where a pasted document lands**:
//!
//! - In an editor that has text, `Cmd+V` / `Ctrl+V` is the editor's own paste.
//! - In an empty tab's editor, a JSON document fills that tab, formatted.
//! - Outside any text input, a JSON document fills the focused tab if it is
//!   empty and otherwise opens a new tab beside it.
//! - Clipboard text that is not a JSON object or array is never claimed here.
//!   It goes wherever it went before: the editor, quick navigation, or nowhere.
//!
//! Nothing is persisted. The dock entity lives as long as the tool's view, so
//! tabs and splits survive switching tools and end with the process.

use dodo_i18n as i18n;

mod tab;

#[cfg(test)]
mod tests;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::dock::{
    DockArea, DockLayout, DockPlacement, DockSkin, InsertTarget, PaneRef, PanelId, PanelStyle,
    panel_handle,
};
use gpui_kit::*;

use crate::tab::JsonTab;

actions!(
    json_formatter,
    [
        /// Open the clipboard's JSON document in a tab. Propagates when the
        /// clipboard holds anything else.
        PasteJson
    ]
);

const KEY_CONTEXT: &str = "JsonFormatter";

/// Focus is inside this tool and in no text input. See `quick_nav`'s module
/// doc in the binary for why `!Input` is the way to say the second half.
const PASTE_CONTEXT: &str = "JsonFormatter && !Input";

/// Registers the tool's paste bindings. Call after `gpui_kit::component::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-v", PasteJson, Some(PASTE_CONTEXT)),
        KeyBinding::new("ctrl-v", PasteJson, Some(PASTE_CONTEXT)),
    ]);
}

/// Whether `text` is a JSON object or array. A bare `42` or `"word"` parses as
/// JSON too, and is not something anybody means to open a tab for.
fn is_json_document(text: &str) -> bool {
    matches!(text.trim_start().as_bytes().first(), Some(b'{' | b'['))
        && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// The JSON formatter tool: a dock of independent [`JsonTab`]s.
pub struct JsonFormatter {
    dock: Entity<DockArea>,
    /// Every open tab. The dock owns their arrangement; this is only for
    /// finding the one a paste is aimed at. Never empty: the dock refuses to
    /// close its last panel.
    tabs: Vec<Entity<JsonTab>>,
    /// The tab last displayed or clicked, for a paste arriving while focus is
    /// outside every tab.
    last: Option<WeakEntity<JsonTab>>,
    next_number: usize,
    focus: FocusHandle,
}

impl JsonFormatter {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (dock, skin) = DockSkin::dock_area("json-formatter", None, window, cx);
        skin.set_panel_style(PanelStyle::TabBar, cx);
        skin.set_close_button_visible(true, cx);
        skin.set_toggle_button_visible(false, cx);

        let mut this = Self {
            dock,
            tabs: Vec::new(),
            last: None,
            next_number: 1,
            focus: cx.focus_handle(),
        };
        let first = this.build_tab(window, cx);
        this.dock.update(cx, |dock, cx| {
            let layout = DockLayout::tabs().panel_view(panel_handle(first), cx);
            dock.set_center(layout, window, cx);
        });
        this
    }

    fn build_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<JsonTab> {
        let number = self.next_number;
        self.next_number += 1;
        let workspace = cx.weak_entity();
        let tab = cx.new(|cx| JsonTab::new(number, workspace, window, cx));
        self.tabs.push(tab.clone());
        tab
    }

    /// Adds an empty tab to the tab group that holds `beside`, displayed.
    fn new_tab(
        &mut self,
        beside: &Entity<JsonTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<JsonTab> {
        let tab = self.build_tab(window, cx);
        let id = PanelId::from(tab.entity_id());
        let beside = PanelId::from(beside.entity_id());
        self.dock.update(cx, |dock, cx| {
            let tree = dock.layout(DockPlacement::Center);
            let group = tree.and_then(|tree| tree.find_panel_node(beside));
            // `add_panel_view` can only add to the first group, so what that
            // group displays is put back after the tab moves on to its own.
            let mut first = None;
            if let Some(tree) = tree {
                tree.root().walk(&mut |node| {
                    if let PaneRef::Tabs { panels, active_ix } = node.kind()
                        && first.is_none()
                    {
                        first = Some((node.id(), panels.get(active_ix).copied()));
                    }
                });
            }

            dock.add_panel_view(
                panel_handle(tab.clone()),
                DockPlacement::Center,
                None,
                window,
                cx,
            );
            if let (Some(node), Some((first, displayed))) = (group, first)
                && node != first
            {
                let target = InsertTarget::Tabs {
                    node,
                    ix: None,
                    activate: true,
                };
                dock.move_panel(id, target, window, cx);
                if let Some(displayed) = displayed {
                    dock.select_panel(displayed, window, cx);
                }
            }
        });
        self.last = Some(tab.downgrade());
        tab
    }

    /// The tab bar's `+`. The new editor takes focus, ready to type or paste.
    fn open_empty_tab(
        &mut self,
        beside: &Entity<JsonTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.new_tab(beside, window, cx);
        let editor = tab.read(cx).input.focus_handle(cx);
        window.focus(&editor, cx);
    }

    /// The focused tab, or the last one used when focus is elsewhere.
    fn target(&self, window: &Window, cx: &App) -> Option<Entity<JsonTab>> {
        let last = self.last.as_ref().and_then(WeakEntity::upgrade);
        self.tabs
            .iter()
            .find(|tab| tab.read(cx).focus.contains_focused(window, cx))
            .or_else(|| self.tabs.iter().find(|tab| Some(*tab) == last.as_ref()))
            .or(self.tabs.first())
            .cloned()
    }

    /// Loads `text` into the target tab if that is empty, else into a new tab
    /// beside it, and formats it. Returns the tab that took it.
    fn open_text(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<JsonTab>> {
        let target = self.target(window, cx)?;
        let tab = if target.read(cx).is_empty(cx) {
            let id = PanelId::from(target.entity_id());
            self.dock
                .update(cx, |dock, cx| dock.select_panel(id, window, cx));
            target
        } else {
            self.new_tab(&target, window, cx)
        };
        tab.update(cx, |tab, cx| tab.load(text, window, cx));
        Some(tab)
    }

    /// Quick navigation's entry point. Text routed here that does not parse
    /// still opens, with the same banner and diagnostic Format would show.
    pub fn accept_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text(text, window, cx);
    }

    /// Takes the clipboard if it holds a JSON document. `false` leaves the
    /// keystroke to whoever is next, so the caller should propagate it.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| is_json_document(text))
        else {
            return false;
        };
        let Some(tab) = self.open_text(text, window, cx) else {
            return false;
        };
        // The tab, not its editor: the next paste should open another tab.
        let focus = tab.read(cx).focus.clone();
        window.focus(&focus, cx);
        true
    }
}

impl Render for JsonFormatter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .overflow_hidden()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PasteJson, window, cx| {
                if !this.paste(window, cx) {
                    cx.propagate();
                }
            }))
            .child(self.dock.clone())
    }
}
