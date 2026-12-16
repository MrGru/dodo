# GPUI Kit 0.6 → 1.0 migration

The audit behind moving dodo from `gpui-kit` 0.6.0 to 1.0.0, written before any code moved and
completed with what the migration found and what was verified. Sources: the
[GPUI Kit release notes](https://gpui-kit.com/releases/) for every version from 0.6.1 to 1.0.0,
the crates.io index entries of the 1.0.0 packages, the 1.0.0 and official GPUI 0.3.0 sources,
and the tree itself.

## What dodo depended on at 0.6

- **The facade.** `gpui-kit` 0.6.0 (locked), declared `default-features = false, features =
  ["component"]` in fourteen manifests: the root package twice (`[dependencies]`, and
  `[dev-dependencies]` adding `test-support`) and every crate except `dodo-paths` and
  `dodo-ime-core`. `dodo-i18n` takes it optionally behind its own `gpui` feature. Seven crates and
  the root add dev-only features (`test-support`, grammars for their example launchers). Nothing
  depends on `gpui-component`, `gpui-base` or `gpui` directly; every import goes through
  `gpui_kit::*` and `gpui_kit::component::*`.
- **Feature flags dodo re-exports.** The root package's `syntax-highlighting` (default) forwards
  `gpui-kit/tree-sitter`, `-html`, `-yaml` and `-javascript`; `sql-highlighting` (default) forwards
  `gpui-kit/tree-sitter` and `-sql`. No crate enables `assets`: `src/assets.rs` is dodo's only asset
  source and `assets/icons` carries the shared SVGs individually.
- **The GPUI backend the graph resolved.** The `gpui-pre` 0.3.4 snapshot family (`gpui-pre`,
  `-platform`, `-apple`, `-macros`, `-util`, `-scheduler`, `-sum-tree`, `-wgpu`, `-linux`,
  `-windows`, `-web`, `-http-client`, `-reqwest-client`, …), with `gpui-pre-macos` 0.3.4 replaced by
  the vendored `patches/gpui-pre-macos` through `[patch.crates-io]`. The 0.6 facade switched the
  platform crate's `x11`, `wayland`, `font-kit` and `runtime_shaders` on unconditionally.
- **Custom components built on kit widgets.** `crates/*/src/components/` in API Explorer,
  Database and Docker (empty/later/notice states, status tags and badges, the key/value table,
  the Docker toolbar and search bar); the `IconNamed` impl for `AppIcon`; `TableDelegate`s in the
  Cleaner results table and the Database result grid; `ListDelegate`s in Settings search, Database
  history, saved queries and catalog search; Flow's property panel and palette glyphs; the
  Settings dialog, which hid the kit `Settings` header and draws its own search box over it; the
  dialog slot; and `DodoApp`, which painted the dialog and notification layers by hand.

## The 1.0.0 target

`gpui-kit` 1.0.0 moves the default backend from the `gpui-pre` snapshots to the **official
standalone GPUI 0.3.0** crates, pinned exactly: `gpui`, `gpui_platform`, `gpui_platform_apple`,
`gpui_platform_web` `=0.3.0`. The macOS backend becomes **`gpui_platform_macos` 0.3.0**, so
`gpui-pre-macos` leaves the graph altogether. Two kit-side crates still name the snapshot macros
(`gpui-pre-macros` `=0.3.16`, renamed to `gpui_macros`); that is the kit's own choice and costs no
second runtime. Official GPUI 0.3 uses `std`'s `drop_guard`, so **Rust 1.100 is the new floor**.

## Breaking changes, cumulative, and what each meant for dodo

Only changes that survive to 1.0.0 are listed; WebView, GPUI Shell, charts, mobile, dock, wasm and
GPUI Fast items are omitted because dodo uses none of them. Rows marked *found* were not in the
release notes the audit started from; the compiler or a test surfaced them.

| Change | Since | dodo |
|---|---|---|
| Backend is a feature: `gpui-pre` (now selecting official GPUI) is a default, so `default-features = false` builds **no backend** unless asked | 0.12 | Every manifest names `gpui-pre` |
| Linux X11 is a default feature `x11`; Wayland stays on | 0.11 | Every manifest names `x11`, keeping the X11 build dodo shipped |
| `web-threads`, `bundled` (asset crate) defaults | 0.12, 1.0 | Not needed — wasm only; dodo never enables `assets` |
| `App::open_window` is asynchronous with a `'static` builder and returns a `Task` | 0.13 / GPUI 0.3 | `src/main.rs` opens through `gpui_kit::open_window` and awaits it; the tray's **Settings…** now waits for a rebuilt window before opening the dialog; tests drive the task or use `TestAppContext::open_window`; examples detach it |
| Manual overlay layers removed; `Root` hosts dialogs, sheets and notifications | 0.7 | `src/app.rs` (`DodoApp`) deleted — `Layout` is the window content; the Settings test harness and examples no longer paint layers |
| `WindowExt::open_dialog` / `open_alert_dialog` return a `DialogId` | 0.13 | No closure needed a `;` |
| `KeyBinding::new` takes `&'static str` and no longer accepts `secondary-` | 0.8.1 / GPUI 0.3 | `layout::init` spells `cmd-1`…`ctrl-9` out; Flow's keymap test mirrors the kit's `cmd-enter`/`ctrl-enter` |
| `ScrollWheelEvent` renamed `ScrollEvent` (deprecated alias) | GPUI 0.3 | Flow and Mermaid use the new name |
| `WindowBounds::centered` takes `Option<DisplayId>` | 0.11 | `session::default_window_bounds` passes `None` — the primary display, as before |
| `Tree::context_menu` hands the builder `Context<PopupMenu>` | *found* | Database's `connection_menu` takes `&App` |
| `gpui_kit::Path` is opaque — no tessellation, no `vertices`, no tolerance | GPUI 0.3, *found* | Flow's path engine re-based — see below |
| `rust-embed`'s `include-exclude` arrived only by feature unification through the 0.6 asset crate | *found* | dodo's `rust-embed` line names the feature |
| Theme structs and `IconName` `#[non_exhaustive]`; `Colorize::mix`; `Sheet::title`; `PopupMenuItem` fields; `TextMark`/`BlockNode`; `DatePicker` on `jiff`; `InputMode::Extras`; tree-sitter 0.27 grammar types; plot primitives | 0.7–1.0 | Not affected — no literals, matches or calls |
| Table positional selection getters report only the active selection type | 0.7 | Already handled — Database maps `selected_cell()` before `selected_row()` |

### Behaviour changes with no signature change

These compile unchanged; each needs a human pass on macOS (see **What needs the captain's eyes**).

- **Scroll bounce on macOS (0.8).** Scrollable areas, `List`, `DataTable`, `Tree`, `Select`,
  `Textarea`, `Editor`, the settings page and scrollable `TextView` bounce on precise scrolling,
  and nested scroll areas no longer scroll together — the innermost area under the pointer takes
  the whole gesture. The kit following the platform, not a dodo choice.
- **Focus scrolls into view (1.0).** Tab, arrows, Home/End and Page keys scroll kit scroll areas
  just far enough to show the focused control. No opt-out.
- **Pasting several lines into a single-line input** turns each break into one space instead of
  joining the lines (1.0) — quick navigation's paste box and every single-line field.
- **Read-only or disabled inputs clear and stop recording undo history** (1.0) — read-only editors
  in Docker inspect and API Explorer responses.
- **Dialogs focus their first control on open** and return focus only when nothing else took it
  (0.12); `Select` emits `DismissEvent` after closing (0.7) — dodo subscribes to neither event.
- **Default `TextView` typography** (0.7.3) — only the updater's release-notes Markdown uses it.

## Flow's renderer under GPUI 0.3

Official GPUI 0.3 replaced tessellated paths with analytic coverage: a `Path` is an opaque list of
monotone quadratic curves, and `paint_path` bins them into tiles on every paint. Flow's engine was
built on the old model — a vertex budget against a black-window ceiling, a geometry cache that
moved vertex buffers on pan, and a tolerance ladder — so it was carried across, not just
recompiled (`crates/dodo-flow/src/render/painter.rs` and `budgets.rs` carry the detail):

- **The budget unit is now 104 bytes of uploaded path data**, measured exactly: `upload_units`
  runs GPUI's own binning (`PaintedPath`) and counts the paint, tile and curve records it uploads.
  The 256 MiB instance-buffer cap and the frame dropped on overflow both survive in
  `gpui_platform_apple` 0.3.0, so every ceiling keeps its derivation.
- **The cache holds a `BuiltPath`** — GPUI's curves plus the window-space outline — and rebuilds
  and re-measures on a reposition. A pan moved a rounded rectangle's upload from 35 to 33 units
  (tile merging follows sub-pixel alignment), so the count is never carried across one.
- **The planner's estimate was recalibrated** to the new cost: a base, the flattened points and
  the device-pixel length, doubled for strokes, per dash for dashes. A test checks it against
  GPUI's measured upload for every shape, filled, stroked and dashed, at 1× and 2×. Measured: a
  160×90 ellipse and diamond cost 23 and 20 units at 2× — tessellation made the ellipse several
  times the diamond — and a dashed outline still costs about seven times the same line solid.
- **What is owed:** the frame-time numbers in `budgets.rs` (`nanos_per_path`, the per-frame
  targets) were measured on the tessellating renderer. Re-run
  `cargo run --release -p dodo-flow --example flow_paint_fit --locked` with a human at the
  machine. Until then, a very large diagram may switch level of detail at a different size than
  it did; nothing about a small or ordinary diagram depends on it.

## The macOS window-lifecycle patch

`patches/gpui-pre-macos` overrode a package 1.0.0 no longer resolves; left in place the
`[patch.crates-io]` entry would have been silently unused. Official `gpui_platform_macos` 0.3.0
rewrote `MacWindow::drop` — it drops the AccessKit `SubclassingAdapter` first, breaking the
`MacWindowState → adapter → content view → GPUIView → MacWindowState` cycle — but still never
calls `removeFromSuperview`. So it was measured: three true close/reopen cycles in one process,
`footprint` sampled 10 s after each close, macOS arm64, 2026-12-15.

| Run | IOSurface after close 1 / 2 / 3 |
|---|---|
| `repro/`, `gpui-pre-macos` 0.3.4 with the fix reverted (control) | 3824 KB / 7648 KB / 11 MB — the staircase |
| `repro/`, official `gpui_platform_macos` 0.3.0, **unpatched** | 0 B / 0 B / 0 B |
| **dodo's own window**, a debug build of this branch, closed with `remove_window` (the Cmd-W path) and reopened through `open_main_window` (the tray's path) | 0 B / 0 B / 0 B — 19 MB while open; physical footprint 52 → 31 → 53 → 31 → 53 → 31 → 53 MB |

The control proves the harness still detects the leak on this machine. The patch section, its
workspace exclusion and `patches/gpui-pre-macos/` are removed; `repro/` now runs on the official
backend and is the retest root `AGENTS.md` asks for on every GPUI bump. The dodo-window run used a
temporary env-gated harness in `src/main.rs`, reverted before commit.

## Improvements adopted, and the ones left out

Adopted where 1.0 replaces something dodo hand-rolled or worked around:

- **`Root` hosts overlays** (0.7) and **`gpui_kit::open_window`** wraps content in it — replaces
  `DodoApp` and the hand-painted layers in the test harness and examples.
- **`Settings::searchable(false)`** (1.0) — replaces hiding the kit's header with
  `header_style(hidden)` to suppress its search box under dodo's own. The search behaviour is
  dodo's, unchanged.
- **Accessibility** — names, roles and states for buttons, menus, dialogs, lists, inputs, the
  sidebar and Settings arrive with the components; nothing in dodo opts out.

Left out, because each adds behaviour dodo does not have today:

- Moving dodo's cross-page Settings search onto `SettingsState::query`.
- `PopupMenuItem::danger` for "Delete connection", `Field::error`, `DataTable` multi-column sort
  and frozen rows for the Cleaner and Database grids, the editor whole-word search toggle, spell
  checking, `LiveRegion` announcements, `TextView::on_selection_change`.
- Requiring `gpui-kit = "~1.0"` — upstream's suggestion for patch-only updates. With `"1.0"`, the
  `Cargo.lock` discipline root `AGENTS.md` states is what keeps a GPUI-upgrading minor out.

## Dependencies

- **Removed from the graph:** the whole `gpui-pre-*` family (including `gpui-pre-reqwest-client`
  and `gpui-pre-macos`), `lyon` tessellation, `metal`/`cocoa`/`objc` 0.2-era bindings, `syntect`,
  `instant`, `bincode`, `rustybuzz` and others — 982 locked packages before, 964 after. Added: the
  official `gpui*` 0.3.0 crates, `jiff`, and (lock-only, never compiled) the optional GPUI Fast
  backend. 116 packages moved version; every move was forced by a new requirement (`wgpu` 29 → 31,
  `taffy` 0.13 → 0.16, `tree-sitter` 0.26 → 0.27, `notify` 7 → 9, `tokio` 1.53 → 1.54, …), none by a
  `cargo update`.
- **Removed from the root manifest:** `plist`, `object` and `trash`, which `src/` never names —
  they left with the Cleaner's extraction and `dodo-cleaner` declares its own. `cargo shear` now
  reports no unused dependency.
- **The Rust floor rose to 1.100**, and with it macOS stripping moved to the toolchain's own
  `rust-objcopy`, which needs the `llvm-tools` component's `libLLVM.dylib`. Without it cargo only
  warns and the binary ships unstripped (50 MB here instead of 42). The release workflows now
  install `llvm-tools`; locally, `rustup component add llvm-tools`.

## Verification

On macOS arm64 (Apple Silicon), Rust 1.100.0, `--locked`, rerun from a cold target directory on
the final commit.

| Check | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --locked -- -D warnings` | clean |
| `cargo test --locked --no-fail-fast` (all 15 packages) | 2,956 passed, 0 failed, 1 ignored (the input method's timing report, ignored on `main` too) across 31 test binaries |
| `cargo deny --all-features check` | exit 3, as on `main` — 31 distinct errors against 35: four cleared (`instant`, `bincode`, `rustybuzz` unmaintained; a `tokio` unsoundness), none new |
| `cargo audit` | exit 1, as on `main` — the same 20 vulnerabilities; 43 findings against 47, the same four cleared, none new |
| `cargo build --release --locked` | 6 m 45 s; 42,450,016 bytes, stripped (with `llvm-tools` installed) |
| `cargo check --workspace --all-targets --locked --target x86_64-apple-darwin` | clean |
| Leak retest | above |
| Overlays without `DodoApp` | `settings::tests`' real dialog in a real `Root` is drawn and measured |
| Tray **Settings…** after a true close | a temporary harness closed the window with `remove_window`, then called the tray's own Settings path: one window reopened, `has_active_dialog` true |

**Targets.** `aarch64-apple-darwin` was built, tested and run; `x86_64-apple-darwin` was
type-checked, not run. Windows and Linux were **not built** — neither can be from a Mac (`aws-lc-sys`'s C build) — so nothing here claims them; the
platform crates they now use (`gpui_platform_windows`, `gpui_platform_linux`) are new code to dodo
and their first CI run is the first evidence.

## What needs the captain's eyes

No screenshot could be taken in the session that did this work: `screencapture` was refused for
every window, on the old backend as much as the new. Compiling proves none of these:

- The scroll-bounce and nested-scroll changes, in every pane on macOS.
- Flow on a large diagram — the canvas's level-of-detail switches now price GPUI 0.3's real cost.
- How the Settings dialog looks without the kit's hidden header (its search box and page list),
  and the tray's **Settings…** after closing the window — shown to open, not seen.
- Multi-line paste into single-line fields.
- A Windows and a Linux build of this branch.
