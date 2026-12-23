---
name: dodo-theming-settings
description: How dodo's themes, font size, border radius and language switching actually work - where vendored theme JSON lives, how it reaches ThemeRegistry, why writing gpui_component::Theme applies live, how to add a language, and which library widgets cache their strings and need sync_language. Load when adding or changing a setting, adding/removing a theme or a language, or when a settings change does not take effect until restart. For adding or changing user-facing text, load `dodo-i18n-text` instead.
---

Two things own all of this: `src/settings/` (the Settings page and the app-level state it edits) and
`crates/dodo-i18n/` (localization).

**Everything on this page is persisted across restarts except one setting.** Theme family and mode, font size,
border radius and language are saved to `session.json` — the captain asked for session restoration
on 2026-08-06 — and re-applied by `settings::apply_session`, which `main` calls after
`session::load` and **before the window opens**, so the first frame is already the user's theme
rather than a flash of the default. `src/session/mod.rs` is the authority; this skill only owns how
the settings themselves work.

**The exception is `Run scripts`, and it is deliberate.** `ScriptPolicy` still resets to the
cautious `Ask for imported` at every launch: it is the gate in front of running code that arrived
inside someone else's collection file, not a preference about how the app looks, and "I allowed
this once" is not "allow it every morning". Its approvals *are* persisted, per script, in
`script-consent.json`. **Do not start persisting it** — that is the captain's call, not an
implementation detail, and a security default that silently stops resetting is exactly the kind of
change nobody notices until it matters.

**Two globals back this page, and a new setting has to pick one.** Appearance and language write to
the `Session` global (`session.json`); the Quick navigation page is built by `src/settings/` but every
value on it lives in the `QuickNav` global (`quick-nav.json`), which predates session restoration
and stays where it is. Either way the arrangement is the same and is the one to copy: a store behind
a trait in a `services/` module, a versioned document that refuses a higher version, load and save
on the background executor, coalesced writes, and a control here that reads and
writes the global. Do **not** add storage to `src/settings/` itself; it has none and deliberately keeps
none.

**The Features page is the one that picks neither, and it is worth knowing why before copying it.**
Which tools the sidebar lists is `Layout`'s state, because changing it has to move the main pane off
a tool that has just stopped being listed — so `settings::page` is handed a `WeakEntity<Layout>` and
the page calls `Layout::set_tool_enabled` / `move_tool`, which persist through `Session` and fix the
open tool as one act. Three consequences, all of which bite:

- **The handle is weak and must not be read while the page is constructed.** `settings::page` is
  called from inside `Layout::show_settings`, with `Layout` leased; a read there panics at runtime with no
  compile error. `gpui-component-recipes` has the general form.
- **A change must `cx.refresh_windows()`.** It was written when the page lived in the dialog layer,
  where `cx.notify()` on `Layout` left the row the user just pressed showing its old value; the page
  is inside the pane now, but the refresh stays because a global-backed control has no entity to
  notify at all. `Layout::tool_list_changed` does it; `QuickNav::edit` does the same for the
  same reason.
- **A row carries a drag handle, a drop target and a position**, so it is not `pages::row`.
  Reordering is gpui's own drag-and-drop (`on_drag` on the handle, `drag_over` + `on_drop` on the
  row — the primitives the library's dock tab bar uses) **plus** move-up/move-down buttons, which
  are the keyboard path a drag has none of. Ship both; the buttons are not a fallback.

**Settings is a page of the main pane, not a dialog.** `Layout::show_settings` swaps the pane to
it and `Layout::activate` swaps it back; `settings::open` is only the menu bar item's way in. Being
inside the pane puts it inside the `Dodo` key context, so `Esc` in normal mode closes it (that is
`Layout::leave_insert_mode`) and the pane's chords keep working while it is open.

**The page does not use the library's `Settings` panel.** `settings/view.rs` draws the left column
(search field, section list) and `settings/pages.rs` has the parts a section is made of: `card`,
`row`, `stacked_row` for a text field, and `segmented` for a single choice. Sizes there are the
design's pixels passed through `scaled`, so the font size setting still scales them.

The rules themselves are nowhere near `src/settings/`: `session::models::features` is pure and holds
all of them, including the floor of one visible tool. Put a new rule there, not in the page.

## Themes

**The setting is a family plus a mode** (Light, Dark, System), and `src/session/models/themes.rs`
is the table: every family names a light and a dark registered theme. To offer a theme, add a row
there and its card line in `appearance.rs`'s `tagline`; a test fails if either half is missing or is
the wrong mode. System is live: `layout::tabs::observe_host` calls `settings::follow_system` from
every window's appearance observer.

Theme JSON is vendored from gpui-component's own `themes/` directory (plus dodo's own `dodo.json`
and the "… Light" halves of Adventure Time, Alduin and Asciinema, which upstream does not have) into
`assets/themes/*.json` and embedded by `src/assets.rs` (`rust-embed`, `#[include =
"themes/**/*.json"]`). `Assets::themes()` iterates them; `settings::init` feeds each file to
`ThemeRegistry::load_themes_from_str`.

**Ordering is load-bearing.** `settings::init(cx)` must run *after* `gpui_component::init(cx)` —
that is what creates the `ThemeRegistry` global (`gpui_component::init` → `theme::init` →
`registry::init` → `cx.set_global(ThemeRegistry::default())`). `src/main.rs` calls them back to
back with a comment saying so.

Three facts that bite:

- **A file is a `ThemeSet`, not a theme.** Each JSON has a `name` for the set and a `themes: []`
  array whose entries carry their own `name`. `FAMILIES` lists those *inner* names, never file
  names. A registered theme no family names ("Adventure") is simply not offered.
- **`load_themes_from_str` silently skips a theme whose name is already registered**
  (`if !self.themes.contains_key(&theme.name)`). Duplicate names mean the first file loaded wins,
  with no error.
- **"Default Light" / "Default Dark" are built in**, from the library's `default-theme.json`, not
  from `assets/themes/`. `theme::init` starts the app on Default Light.

Applying a theme (`appearance::apply_theme`) reads the config out of the registry and calls
`Theme::apply_config`. That method also overwrites `font_size`, `radius` and `radius_lg` from
whatever the theme file specifies, so dodo re-asserts the user's own font size and radius
immediately afterwards. Keep that re-assert if you touch it. It also
fills in `sidebar_foreground` from `muted_foreground` where a theme leaves it out: the library falls
back to the full foreground, and the chrome's quiet text and idle rail icons are drawn in it.

## Font size, radius, and why changes are live

Appearance settings deliberately have **no state struct of dodo's own**. `font_size`, `radius`,
`radius_lg` and every colour are public fields on the library's global `gpui_component::Theme`,
which the whole app already renders from. The page writes the global and repaints:

```rust
fn set_font_size(size: f32, cx: &mut App) {
    Theme::global_mut(cx).font_size = px(size);
    cx.refresh_windows();
}
```

That is the entire "apply live" mechanism — `Theme::global_mut` + `cx.refresh_windows()`. There
is no observer, no event, and nothing to subscribe to.

The bundled fonts (`assets/fonts`, Plus Jakarta Sans and JetBrains Mono) are registered once in
`settings::init`, which then names them in `Theme::font_family` / `mono_font_family`. Only the
weights in that directory exist: a weight dodo does not ship is drawn with the nearest one.

`Theme::font_size` scales the *whole* UI, not just body text: `Root::render` calls
`window.set_rem_size(cx.theme().font_size)`, so every rem-based dimension in every widget
follows it.

`radius_lg` (dialogs, notifications, popovers) is a separate field from `radius`. dodo derives
it from `radius` so that picking 0px squares off overlays too; set only `radius` and dialogs
stay rounded while buttons go square.

A new appearance setting is therefore: a `pages::row` whose control reads `Theme::global(cx)` and
writes `Theme::global_mut(cx)` then calls `cx.refresh_windows()`, plus a `Setting` variant in
`search.rs` so the search field finds it. Stored values are stable identifiers, never localized
labels, so a stored choice does not change meaning when the language does.

## Localization

**Adding or changing a user-facing string is `dodo-i18n-text`'s subject, not this skill's** — the
rule, the steps, the exemptions and the two `cargo test` guards all live there. This section covers
only what localization has to do with *settings*: switching the language, and adding a new one.

**Add a language**: a `Language` variant, a row in `Language::ALL`, arms in `code()` and `label()`,
one arm in the `areas!` dispatch in `crates/dodo-i18n/src/lib.rs`, and one new `<area>/xx.rs` per area — the
compiler enumerates every area and every string you missed, and **no existing translation is
touched**. `dodo-i18n-text` has the file-by-file version. `code()` is the stable dropdown value;
`label()` is the language's name *in* that language, so it is deliberately not translated. Expect
`cargo test i18n` to then fail on any row you filled in by pasting the English text; that is the
guard working.

`Language::set` does `cx.set_global(self)` then `cx.refresh_windows()`, the same live-apply
trick as `Theme`. Because `t()` is called during `render`, already-painted strings pick up the
new column on the next paint — there is no catalogue reload and no missing-key path.

**The catch: some library widgets cache strings instead of re-rendering them.** `InputState`
placeholders and `SelectState` item labels live inside library entities and are *not* rebuilt
each frame, so `refresh_windows()` alone leaves them in the old language. Both tool views hold a
`language: Language` field and call `sync_language(window, cx)` at the top of `render`, which
pushes new text in when that field goes stale (`set_placeholder`; `set_items` followed by
`set_selected_index`, because `set_items` alone leaves the closed dropdown showing the old
label). Any new widget that takes a string at construction time needs the same treatment.
(`dodo-i18n-text` records the one string that is knowingly left out of this and why.)

**gpui-component's own strings cannot be fixed here.** Dialog buttons, context-menu entries
(Copy/Cut/Paste), and the settings search placeholder come from the library's `rust_i18n`
catalogue (`<checkout>/crates/ui/locales/ui.yml`), which ships en/zh-CN/zh-HK/zh-TW/it and no
Vietnamese. The library *does* support an app-supplied catalogue — `<checkout>/docs/docs/i18n.md`
— via an app-side `locales/ui.yml` under a `gpui_component:` namespace, `rust_i18n::i18n!` at our
crate root, `rust_i18n::extend!(gpui_component)` before `gpui_component::init`, and
`rust_i18n::set_locale` wired to `Language::set`. That is a second, separate mechanism; adopt it
only deliberately.
