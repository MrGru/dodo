//! The Settings page, plus the app-level state it edits.
//!
//! There is deliberately no settings struct of our own for appearance: font
//! size, border radius and colours all live on `gpui_kit::component::Theme`, which
//! is already a global the whole app renders from, so the dialog reads and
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
//! the right granularity for that memory. [`general::run_scripts_field`] says the same
//! thing at the control; [`crate::session`]'s module doc argues it.
//!
//! The page is [`view::SettingsView`]: a quick-navigation search box above the
//! library's own settings panel. Typing fuzzy-matches every setting and picking
//! a result jumps to it.
//!
//! **It is a page of the main pane, not a dialog.** It was a 760px modal, which
//! clipped its own rows (see [`quick_nav::pattern_field`]) and could not grow
//! with the window; `Layout` now swaps the pane to it ([`open`],
//! `Layout::show_settings`) and back again when a tool is chosen. Each page
//! names itself once — the page header — and its groups carry no second copy
//! of that title, so neither the panel nor its sidebar repeats a heading.
//!
//! # One page here is not a setting but an editor
//!
//! **Features** — which tools the sidebar lists and in what order, asked for on
//! 2026-08-06 — is the one page whose state is not a global. It edits `Layout`,
//! because switching a tool off has to move the main pane off it, and that is
//! the pane's business rather than a preference's. [`features::features_page`] carries the
//! consequences: a hand-built row instead of a [`gpui_kit::component::setting::SettingField`], a weak handle
//! to the pane instead of a `&mut App` closure pair, and the reorder rules
//! themselves nowhere near here — they are pure data in
//! [`crate::session::models::features`].

mod appearance;
mod features;
mod general;
mod pages;
mod quick_nav;
mod search;
mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::ThemeRegistry;
use gpui_kit::*;

use self::view::SettingsView;
use crate::assets::Assets;
use crate::layout::Layout;
pub use appearance::{apply_session, toggle_theme};

/// Width of the settings panel's own sidebar. Each setting row is the pane's
/// width less this and the page's own `px_4`;
/// `tests::row_layout::a_pattern_row_stays_inside_the_pane` does that
/// arithmetic against a real frame — see [`quick_nav::pattern_field`] for why
/// it matters.
const SIDEBAR_WIDTH: Pixels = px(200.);

/// Key context of the search box. Escape has to be bound *tighter* than the
/// text input's own Escape, which propagates all the way to the pane's
/// leave-insert-mode — see [`view::SettingsView::dismiss_results`].
const SEARCH_CONTEXT: &str = "SettingsSearch";

actions!(dodo, [DismissSettingsResults]);

/// Registers the vendored themes with the library's [`ThemeRegistry`], and the
/// one key binding the search box needs.
///
/// Must run after `gpui_kit::component::init`, which creates the registry and binds
/// the library's own keys — Escape resolves by depth first and registration
/// order second, so ours has to be registered last to win the tie.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        DismissSettingsResults,
        Some(&format!("{SEARCH_CONTEXT} > Input")),
    )]);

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
