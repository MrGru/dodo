# GPUI Kit 0.6 → 1.0 migration

The audit behind moving dodo from `gpui-kit` 0.6.0 to 1.0.0, written before any code moved.
Sources: the [GPUI Kit release notes](https://gpui-kit.com/releases/) for every version from
0.6.1 to 1.0.0, the crates.io index entries of the 1.0.0 packages, and the tree itself.

## What dodo depends on today

- **The facade.** `gpui-kit` 0.6.0 (locked), declared `default-features = false, features =
  ["component"]` in fourteen manifests: the root package twice (`[dependencies]`, and
  `[dev-dependencies]` adding `test-support`) and every crate except `dodo-paths` and
  `dodo-ime-core`. `dodo-i18n` takes it optionally behind its own `gpui` feature. Six crates add
  `test-support` in their dev-dependencies. Nothing depends on `gpui-component`, `gpui-base` or
  `gpui` directly; every import goes through `gpui_kit::*` and `gpui_kit::component::*`.
- **Feature flags dodo re-exports.** The root package's `syntax-highlighting` (default) forwards
  `gpui-kit/tree-sitter`, `-html`, `-yaml` and `-javascript`; `sql-highlighting` (default) forwards
  `gpui-kit/tree-sitter` and `-sql`. No crate enables `assets`: `src/assets.rs` is dodo's only asset
  source and `assets/icons` carries the shared SVGs individually.
- **The GPUI backend the graph resolves.** The `gpui-pre` 0.3.4 snapshot family (`gpui-pre`,
  `-platform`, `-apple`, `-macros`, `-util`, `-scheduler`, `-sum-tree`, `-wgpu`, `-linux`,
  `-windows`, `-web`, `-http-client`, `-reqwest-client`, …), with `gpui-pre-macos` 0.3.4 replaced by
  the vendored `patches/gpui-pre-macos` through `[patch.crates-io]`. The 0.6 facade switched the
  platform crate's `x11`, `wayland`, `font-kit` and `runtime_shaders` on unconditionally.
- **Custom components built on kit widgets.** `crates/*/src/components/` in API Explorer,
  Database and Docker (empty/later/notice states, status tags and badges, the key/value table,
  the Docker toolbar and search bar); the `IconNamed` impl for `AppIcon`; `TableDelegate`s in the
  Cleaner results table and the Database result grid; `ListDelegate`s in Settings search, Database
  history, saved queries and catalog search; Flow's property panel; the Settings dialog, which
  hides the kit `Settings` header and draws its own search box over it (`src/settings/view.rs`);
  the dialog slot; and `DodoApp`, which paints the dialog and notification layers by hand.

## The 1.0.0 target

`gpui-kit` 1.0.0 moves the default backend from the `gpui-pre` snapshots to the **official
standalone GPUI 0.3.0** crates, pinned exactly: `gpui`, `gpui_platform`, `gpui_platform_apple`,
`gpui_platform_web` `=0.3.0`. The macOS backend becomes **`gpui_platform_macos` 0.3.0**, so
`gpui-pre-macos` leaves the graph altogether. Two kit-side crates still name the snapshot macros
(`gpui-pre-macros` `=0.3.16`, renamed to `gpui_macros`); that is the kit's own choice and costs no
second runtime.

## Breaking changes, cumulative, and what each means for dodo

Only changes that survive to 1.0.0 are listed; WebView, GPUI Shell, charts, mobile, dock, wasm and
GPUI Fast items are omitted because dodo uses none of them.

| Change | Since | dodo |
|---|---|---|
| Backend is a feature: `gpui-pre` (now selecting official GPUI) is a default feature, so `default-features = false` builds **no backend** unless it is asked for | 0.12 | **Affected** — every manifest adds `gpui-pre` |
| Linux X11 is a default feature `x11`; Wayland stays on | 0.11 | **Affected** — add `x11` to keep the X11 build dodo ships today |
| `web-threads` default feature | 0.12 | wasm only; not needed |
| `bundled` feature on `gpui-kit-assets` for embedded icons | 1.0 | Not affected — dodo never enables `assets` |
| `App::open_window` is asynchronous with a `'static` builder and returns a `Task` | 0.13 (gpui-pre 0.3.16), official GPUI 0.3.0 | **Affected** — `src/main.rs`'s window open and tray reopen, the Settings tests, two in-crate tests and seven examples |
| Manual overlay layers removed: `Root::render_dialog_layer` / `render_notification_layer` / `render_sheet_layer`; `Root` hosts dialogs, sheets and notifications itself | 0.7 | **Affected** — `src/app.rs` and the Settings test harness paint them by hand; that is now obsolete code to delete |
| `WindowExt::open_dialog` / `open_alert_dialog` return a `DialogId` | 0.13 | **Affected** where a closure must return `()` and ends in the call |
| `KeyBinding::new` / `Keystroke::parse` need `&'static str`; `Modifiers::secondary()` needs `&App`; `Keystroke::unparse` takes an OS | 0.8.1 | Check — every binding is a literal except Flow's keymap rows |
| `PlatformInput::ScrollWheel` → `Scroll`, scroll events gain a `source` | 0.8.1 | Check — Flow and Mermaid listen for `ScrollWheelEvent` |
| `Window::text_system()` returns `&Rc<WindowTextSystem>` | 0.9 | Check — Flow's painter and font list |
| Theme structs `#[non_exhaustive]` | 0.9 | Not affected — no struct literals |
| `IconName` `#[non_exhaustive]` | 1.0 | Not affected — no `IconName` match; dodo's icons are `AppIcon` |
| `Colorize::mix` weights `other` on every channel | 1.0 | Not affected — no `mix` call |
| Every `Element` gets a blanket `IntoElement`; `Path` not generic; `WindowBounds::centered(Option<DisplayId>)` | 0.11 | Check — `session::default_window_bounds` calls `WindowBounds::centered` |
| Table positional selection getters report only the active selection type | 0.7 | Already handled — Database maps `selected_cell()` before `selected_row()` |
| `PopupMenuItem` variants gain fields; `Sheet::title` `'static`; `TextMark` / `BlockNode` fields; `DatePicker` / `Calendar` on `jiff`; `InputMode::Extras`; `SelectionFormat`, `TabVariant` arms; `ResizeHandle::on_drag`; tree-sitter 0.27 grammar types; plot primitives | 0.7–1.0 | Not affected — dodo uses only `PopupMenuItem` builders and none of the rest |

### Behaviour changes with no signature change

These compile unchanged, so they are checked by reading rather than by the compiler:

- **Scroll bounce on macOS (0.8).** Scrollable areas, `List`, `DataTable`, `Tree`, `Select`,
  `Textarea`, `Editor`, the settings page and scrollable `TextView` bounce on precise scrolling, and
  nested scroll areas no longer scroll together — the innermost area under the pointer takes the
  whole gesture. This is the kit following the platform, not a dodo choice; it changes the feel of
  every scrolling pane on macOS and needs a human pass.
- **Focus scrolls into view (1.0).** Tab, arrows, Home/End and Page keys scroll kit scroll areas
  just far enough to show the focused control. No opt-out.
- **Pasting several lines into a single-line input** turns each break into one space instead of
  joining the lines (1.0) — relevant to quick navigation's paste box and every single-line field.
- **Read-only or disabled inputs clear and stop recording undo history** (1.0) — read-only editors
  in Docker inspect and API Explorer responses.
- **Dialogs focus their first control on open** and return focus only when nothing else took it
  (0.12).
- **`Select` emits `DismissEvent` after closing**, also after `Confirm` (0.7); dodo subscribes to
  neither.
- **Default `TextView` typography** (0.7.3) — paragraph gap 0.75rem, heading sizes follow the
  inherited size. Only the updater's release-notes Markdown uses `TextView`.

## The macOS window-lifecycle patch

`patches/gpui-pre-macos` overrides the package that 1.0.0 no longer resolves. Left in place, the
`[patch.crates-io]` entry would be silently unused — cargo only warns — and the leak fix would be
gone without a compile error. Official `gpui_platform_macos` 0.3.0 rewrote `MacWindow::drop`: it
now drops the AccessKit `SubclassingAdapter` first, breaking a different retain cycle
(`MacWindowState → adapter → content view → GPUIView → MacWindowState`), but it still installs the
`GPUIView` with `addSubview:` and still never calls `removeFromSuperview`. Whether that alone
releases the view is a runtime question, so `repro/` answered it: three cycles in one process,
`footprint` sampled 10 s after each true close, macOS arm64, 2026-12-15.

| Backend | IOSurface after close 1 / 2 / 3 |
|---|---|
| `gpui-pre-macos` 0.3.4 with the fix reverted (control) | 3824 KB / 7648 KB / 11 MB — the staircase |
| official `gpui_platform_macos` 0.3.0, **unpatched** | 0 B / 0 B / 0 B |

The control proves the harness still detects the leak on this machine; the second row is upstream
releasing the window's surfaces on its own. The patch is therefore obsolete with 1.0, and its
`[patch.crates-io]` entry, workspace exclusion and directory go — subject to the same retest
passing on dodo's own window after the migration.

## Improvements in scope

Adopted only where 1.0 replaces something dodo hand-rolls or works around:

- **`Root` hosts overlays** (0.7) — replaces `DodoApp`'s hand-painted dialog and notification
  layers and the same layer in the test harness and examples.
- **Accessibility** — names, roles and states for buttons, menus, dialogs, lists, inputs, the
  sidebar and Settings arrive with the components themselves; nothing in dodo opts out.

Not adopted, and why — each would add behaviour dodo does not have today:

- `Settings::searchable` / `SettingsState::query` could replace the hand-rolled search box over
  the Settings header, but dodo's box searches across pages with its own result list and
  highlight; moving it onto the kit search is a behaviour change, so it is follow-up work.
- `PopupMenuItem::danger` for "Delete connection", `Field::error`, `DataTable` multi-column sort
  and frozen rows for the Cleaner and Database grids, the editor whole-word search toggle, spell
  checking, `LiveRegion` announcements, and `TextView::on_selection_change` are new capabilities,
  recorded here as candidates and left out.
