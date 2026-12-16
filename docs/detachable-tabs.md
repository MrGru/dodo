# Detachable tool windows

A sidebar tool can be dragged to a new place in the rail, torn off into its own native window, and
dragged back into the rail at a chosen position. Closing a tool's window puts the tool back where it
was. The tool keeps its state throughout, because it is never rebuilt. This file records what was
built, why it has that shape, and what was and was not verified. The patch the feature depends on
for safe window closing on macOS is `docs/macos-accesskit.md`.

## What a "tab" is

dodo has two unrelated notions: the sidebar rail's **tool sections** (one per row of the `tools!`
table) and per-tool **inner tabs** (Database query tabs, Mermaid diagram tabs). The request names
the vertical sidebar three times and asks for reattachment "at the desired position" in it, so a tab
here is a **tool section**. The code supports that reading: each tool is one live entity in
`Panes`, built once, and the rail already lists them in the Features order. Inner tabs are
untouched.

## Design

**One owner for the panes, several hosts.** `Layout` owns every tool pane. It used to be rebuilt
each time the main window opened, which also rebuilt every tool. It is now created once and kept in
a `Workspace` global (`src/layout/tabs.rs`), so the main window and any number of tool windows are
*hosts* that render the same entities. Tearing off a tool records `View → window` in
`Layout::detached`. The tool window's `Detached` view renders `Layout::tool_pane(view)`, the
same element the main pane renders. Moving a tool between windows changes which window renders it;
the entity, its inputs, scroll positions and any in-flight work stay as they were. As a side
effect, closing the main window and reopening it from the tray now keeps every tool's state, where
before it started them afresh.

**Order has one owner.** A detached tool keeps its Features entry; the rail simply skips detached
tools. A drop in the rail calls `Features::move_before` and `tool_list_changed`, the path the
Features settings page already uses, so the settings list, the rail and `session.json` cannot
disagree. Because the entry never moves while detached, closing the window (red button, Cmd-W, or
the title-bar tab's click) returns the tool to its old place in any close order. Switching a
detached tool off in Features closes its window.

**Dragging.** The rail rows and the tool window's title-bar tab use GPUI's own `on_drag`, which
keeps the mouse captured across native window boundaries. Drag state is one small `Option` on
`Layout`, the insertion line is drawn from the gap index alone, and `notify` fires only when the
gap changes — no render does more work because a drag is in progress. The gap comes from the
rail's real laid-out child bounds (`ScrollHandle::bounds_for_item`), so rem size and display scale
are already applied. Releasing outside the main window tears off; releasing over the rail of the
main window — from the main window or from a tool window — reorders.

**Coordinates across windows** (`src/layout/tabs/coordinates.rs`). A captured drag reports positions
local to the source window. On macOS GPUI's coordinates are display-local points, so they are
translated through the display's Quartz origin (`CGDisplayBounds`); on Windows GPUI divides desktop
pixels by each window's own DPI, so the conversion goes through device pixels and the target
monitor's effective DPI (`GetDpiForMonitor`). Both are a `cfg` gate in front of a platform-only
API; which conversion applies is `cfg!`. Two unit tests check a second-screen origin and a
mixed-DPI drop.

**Geometry.** `session.json` schema 4 adds `tool_windows`, a map from tool code to the same
`WindowRecord` the main window uses, through the same validation, display lookup and coalesced
writer. A first tear-off opens centred under the cursor, clamped to that display's visible area
by `geometry::place`; afterwards the tool reopens at its saved rectangle. Tool windows are not
reopened at launch.

**Window lifecycle.** Cmd-W now closes the key window instead of every window. The tray's Open
Dodo and Settings rows target the main window, whichever window has focus. Quick navigation into a
detached tool acts in that tool's window. Docker keeps polling while its pane is visible in either
host. With every tool detached, the main pane says so. The new strings (`ToolsDetached`,
`ReturnTool`) go through `dodo-i18n` in English and Vietnamese.

**The input method is not a window concern.** Its listener is an app global started by
`input_method::load` before the first window. Each host subscribes to its own window's activation
so that macOS re-checks Accessibility when the app returns from System Settings, as the main window
did before.

**Dependencies.** No new crates; the lockfiles are unchanged by this feature. Features enabled on
existing dependencies: `objc2-foundation`'s `NSGeometry` and `objc2-core-foundation` (the
`NSRect` that `CGDisplayBounds` returns), and `windows-sys`'s `Win32_Graphics_Gdi` and
`Win32_UI_HiDpi` (`GetDpiForMonitor`).

## Verification

macOS 27.2.1 arm64 (Apple Silicon), one BenQ RD280UG at 1920×1280 points, scale 2. Rust 1.100.0,
locked debug build of this branch, isolated app data, driven by synthetic mouse and key events.
Every assertion below was read from the accessibility tree GPUI publishes (rail order, window
titles, editor text) rather than inferred from pixels; screenshots of each step were taken by
window ID as well.

**Lifecycle** — one process, PID 83769, then a relaunch:

| Check | Observed |
|---|---|
| Reorder: Docker dropped above Encoder; JSON dropped after the last row, then above the first | rail order matched each time; `session.json` stored the same order |
| Type `abc123`, tear JSON off | one new window titled *Json formatter*; rail without it; its editor held `abc123` |
| Type `xyz` in the tool window, then drag its tab to the gap above Cleaner | window closed; JSON back in the rail above Cleaner; editor held `abc123xyz`; process alive, no exception |
| Tear off again, type, close with the red button; repeat with Cmd-W | reopened at the remembered rectangle both times; back in place both times; editor `abc123xyz11` |
| Three tools detached at once, closed middle → last → first, then first → last → middle (alternating red button and Cmd-W) | after every close, the closed tool was back at its own position and the rest stayed detached |
| JSON detached, main window closed with Cmd-W, then the tool window closed | no window left, process alive in the tray |
| Tray Open Dodo, then Cmd-W and Open Dodo again | rail restored with JSON in place; editor still `abc123xyz11`; tray Quit exit 0 |
| Relaunch on the same `session.json` (PID 1164) | order kept; JSON torn off at a different point reopened at its saved rectangle; exit 0 |

**Vietnamese input** — PID 2439, Telex `tieengs vieetj ` typed each time: docked → `tiếng việt `;
in the tool window → `tiếng việt tiếng việt `; after dragging back → three copies; after a
close-to-reattach → four. Exit 0, no exception.

**Surfaces** — PID 6486, `footprint` 9 s after each close. A tool window's 1800×1240 drawable is
released when it closes: IOSurface 45 MB with both windows open, 27 MB after each of three closes,
no growth. The 9 MB above the starting 18 MB is the *main* window's third 1660×1400 drawable, by the
per-region listing. Three main-window closes then went to 0 B, and each tray reopen to 18 MB.

**Checks** — on the code at `4f237cc`, macOS arm64, Rust 1.100.0, `--locked`:

| Check | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --locked -- -D warnings` | clean |
| `cargo test --locked --no-fail-fast` (all 15 packages) | 2,960 passed, 0 failed, 1 ignored (the input method's timing report, ignored on `main` too) across 31 test binaries — four more than `main`: the rail-gap reorder, the per-tool window geometry, and the two coordinate tests |

**Not exercised:**

- **Windows.** `cargo xwin build --locked --target x86_64-pc-windows-msvc` compiled and linked a
  debug `dodo.exe` from this Mac (with Rust 1.100.1: the pinned 1.100.0 here has no Windows
  standard library installed). Nothing was run, so drag, DPI conversion and window behaviour on
  Windows are unproven.
- **Typing after a tray reopen.** The run that would type into the docked and detached editor
  after closing the main window could not start: the Mac's session locked, and synthetic input
  does not reach a locked session. Text was shown to survive the reopen; editing after it was not.
- **Multi-monitor.** Only one display was attached. The cross-display translation is unit-tested,
  not exercised.
- **Mixed DPI.** Only scale 2 was exercised; scale 1 and mixed-scale setups were not.
- **Linux** is out of scope.

## Known limitation: focus listeners stay with the first window

GPUI 0.3 re-hosts an entity: rendering, invalidation and `subscribe_in` callbacks follow whichever
window last drew it (`App::current_window_by_entity`). Focus listeners do not.
`cx.on_focus`/`on_blur`/`on_focus_out` store their callback on the `Window` they are given, and
gpui-base's text input registers both when it is built. A pane's startup inputs are built in the
first main window, so once that pane is drawn in a tool window, or in a main window reopened
from the tray, their focus and blur hooks no longer fire. Typing and the input method are
unaffected, and typing restarts the caret's blink; whether the caret shows on a click before any
typing was not checked. What is lost there: blur no longer stops the blink timer, ends an undo
group, clamps a number or emits `InputEvent::Blur`, and the Input & Language page's shortcut
recorder keeps recording when focus leaves it. Inputs built later, such as
dialogs, belong to the window that opened them and are unaffected. A fix belongs in GPUI or
gpui-component (re-registering focus listeners when an entity changes window); rebuilding panes
would discard the state this feature exists to keep.

## What needs a person at the machine

- How the drag preview, the insertion line and the tear-off placement feel with a real mouse and a
  trackpad; synthetic drags cannot judge feel.
- Clicking another dodo window's **title bar**: in these runs a synthetic click there did not make
  that window key (a click in a text field did). Whether a real click behaves the same is GPUI's
  title-bar handling, not this feature, but with several windows it is now noticeable.
- A tear-off and a drag back across two monitors, and across monitors of different scale.
- The whole feature on Windows.
- Typing in a tool after closing the main window and reopening it from the tray, docked and torn
  off, in English and with Telex.

## Left for later

Redesigning the sidebar's look, tearing off inner tabs (Database, Mermaid), a tab overflow or search
UI, reopening tool windows at launch, and anything Linux-specific.
