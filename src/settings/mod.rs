//! The Settings page, plus the app-level state it edits.
//!
//! There is deliberately no settings struct of our own for appearance: font
//! size, border radius and colours all live on `gpui_kit::component::Theme`, which
//! is already a global the whole app renders from, so the page reads and
//! writes that directly and every change is live. Language is the one setting
//! with no home in `Theme`; it lives in [`crate::i18n::Language`].
//!
//! **Every setting here is persisted across restarts except one**, in
//! `session.json` — see [`crate::session`], which the captain asked for on
//! 2026-08-06. (Quick navigation keeps its own file, `quick-nav.json`, because
//! it was already there and its fields hold text the user typed.)
//!
//! The exception is **Run scripts**, and it is not an omission. `ScriptPolicy`
//! goes back to the cautious `Ask for imported` at every launch because it is
//! the gate in front of running code that arrived inside someone else's
//! collection file, not a preference about how the app looks. The *approvals*
//! it collects are persisted, per script, in `script-consent.json`, which is
//! the right granularity for that memory. `general::run_scripts_control` says the same
//! thing at the control; [`crate::session`]'s module doc argues it.
//!
//! The page is [`view::SettingsView`]: a left column with the search field and
//! the section list, and the open section beside it, held to a readable width.
//! Typing fuzzy-matches every setting and picking a result jumps to it. The
//! library's own settings panel is not used: its sidebar cannot hold a search
//! field of ours, and its groups cannot be the design's one bordered card.
//! [`pages`] has the parts each section is drawn from instead.
//!
//! **It is a page of the main pane, not a dialog.** `Layout` swaps the pane to
//! it ([`open`], `Layout::show_settings`) and back again when a tool is chosen.
//!
//! # One page here is not a setting but an editor
//!
//! **Features** — which tools the sidebar lists and in what order, asked for on
//! 2026-08-06 — is the one page whose state is not a global. It edits `Layout`,
//! because switching a tool off has to move the main pane off it, and that is
//! the pane's business rather than a preference's. [`features::section`] holds a
//! weak handle to the pane, and the reorder rules themselves are nowhere near
//! here — they are pure data in [`crate::session::models::features`].

mod appearance;
mod features;
mod general;
mod pages;
mod quick_nav;
mod search;
mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::*;

use self::view::SettingsView;
use crate::assets::Assets;
use crate::layout::Layout;
pub use appearance::{apply_session, follow_system, status_text, toggle_theme};

/// Key context of the search box. Escape has to be bound *tighter* than the
/// text input's own Escape, which propagates all the way to the pane's
/// leave-insert-mode — see [`view::SettingsView::dismiss_results`].
const SEARCH_CONTEXT: &str = "SettingsSearch";

/// The bundled families (`assets/fonts`), by the name in the font files.
const UI_FONT: &str = "Plus Jakarta Sans";
const MONO_FONT: &str = "JetBrains Mono";

actions!(
    dodo,
    [
        DismissSettingsResults,
        NextSettingsResult,
        PreviousSettingsResult
    ]
);

/// Registers the bundled fonts, the vendored themes with the library's
/// [`ThemeRegistry`], and the key bindings the search box needs.
///
/// Must run after `gpui_kit::component::init`, which creates the registry and binds
/// the library's own keys — Escape resolves by depth first and registration
/// order second, so ours has to be registered last to win the tie.
pub fn init(cx: &mut App) {
    let context = format!("{SEARCH_CONTEXT} > Input");
    cx.bind_keys([
        KeyBinding::new("escape", DismissSettingsResults, Some(&context)),
        KeyBinding::new("down", NextSettingsResult, Some(&context)),
        KeyBinding::new("up", PreviousSettingsResult, Some(&context)),
    ]);

    // The families are named only once they exist: text in a family the text
    // system does not have falls back glyph by glyph, or not at all.
    match cx.text_system().add_fonts(Assets::fonts()) {
        Ok(()) => {
            let theme = Theme::global_mut(cx);
            theme.font_family = UI_FONT.into();
            theme.mono_font_family = MONO_FONT.into();
        }
        Err(error) => eprintln!("failed to load the bundled fonts: {error}"),
    }

    let themes: Vec<_> = Assets::themes().collect();
    let registry = ThemeRegistry::global_mut(cx);

    for (path, data) in themes {
        let Ok(json) = std::str::from_utf8(&data) else {
            eprintln!("theme {path} is not valid UTF-8");
            continue;
        };
        if let Err(err) = registry.load_themes_from_str(json) {
            eprintln!("failed to load theme {path}: {err}");
        }
    }
}

/// Builds the Settings page for the main pane. `Layout::show_settings` is the
/// only caller and the only thing that decides when it is shown.
///
/// `layout` is the pane the Features page edits — which tools the sidebar
/// lists is `Layout`'s state, because changing it has to move the main pane off
/// a tool that has just stopped being listed. It is held **weakly** and never
/// read while this runs: `Layout` is leased to the caller.
pub fn page(layout: WeakEntity<Layout>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| SettingsView::new(layout, window, cx)).into()
}

/// Shows the Settings page in the main window — the menu bar item's way in.
/// Inside the window, the rail and `Cmd`/`Ctrl`+`,` call
/// `Layout::show_settings` directly.
pub fn open(layout: WeakEntity<Layout>, window: &mut Window, cx: &mut App) {
    _ = layout.update(cx, |layout, cx| layout.show_settings(window, cx));
}
