# The vendored `accesskit_macos` (macOS window close crash)

dodo patches one crate it does not own: `accesskit_macos` 0.26.3, through `[patch.crates-io]` in
the root `Cargo.toml` and in `repro/Cargo.toml`, from `patches/accesskit_macos/`. This file is why,
what exactly differs, how it was proven, and **when to delete it**.

## The crash

On macOS 27.2.1 arm64, dodo at `32de5b3` (GPUI Kit 1.0, Rust 1.100.0) aborted with exit 134 on
this sequence in one process: in the JSON formatter type `abc123`, close the window with the red
button, reopen it from the tray, type `abc123`, press Cmd-W. AppKit threw `NSRangeException`
removing a `_NSTouchBarFinderObservation` observer for `nextResponder`. The same sequence on the
pre-upgrade `3d63a38` survived and quit with exit 0, so the GPUI Kit 1.0 upgrade introduced it on
this hardware. That does not prove every earlier version is unaffected.

The cause is a combination of two fixes. Official `gpui_platform_macos` 0.3.0 drops the window's
AccessKit `SubclassingAdapter` first in `MacWindow::drop`, to break the retain cycle that leaked a
closed window's IOSurfaces (see `docs/gpui-kit-1.0-migration.md`). `accesskit_macos` 0.26.3's
adapter unconditionally restores the content view's previous Objective-C class when dropped, which
displaces the key-value-observing subclass AppKit installed while a text field was first
responder. AppKit later removes an observer from a class that no longer has it.
[AccessKit issue 823](https://github.com/AccessKit/accesskit/issues/823) is the report and
[AccessKit PR 835](https://github.com/AccessKit/accesskit/pull/835) the fix, released in
`accesskit_macos` 0.27.2.

## What ships

- `patches/accesskit_macos/` is the registry package 0.26.3 — manifest, README and sources —
  with exactly one file changed: `src/subclass.rs` is byte-identical to the registry's 0.27.3 file
  (SHA-256 `5c7a77f089b3b38ba244a28cb495fdb2ddd6f054679cb6044bf28e78d75a1b2a`), which differs from
  0.26.3 by precisely PR 835. It keeps an observing subclass in place on teardown and forwards
  accessibility calls safely after the associated adapter is gone. Nothing else in the crate is
  touched.
- Both lockfiles moved nothing: each lost only the `source` and `checksum` lines of
  `accesskit_macos` 0.26.3, which a path patch does not have. `accesskit` stays 0.24.1, and the
  `gpui`, `gpui_platform_macos` and `gpui-kit` requirements are unchanged.
- The root workspace excludes `patches/accesskit_macos` for the same reason it excludes `repro`.

**Why not simply use 0.27.x.** Raising the backend's requirement to `accesskit_macos` 0.27.2 was
tried in a scratch build and cannot compile: 0.27.2 and 0.27.3 require `accesskit` 0.25.2, while
GPUI 0.3.0 and its macOS backend exchange `accesskit` 0.24.1 handlers and `TreeUpdate`s (E0277 for
both handlers, E0308 for the tree update). Using the fix that way needs GPUI itself to move.

## Retiring the patch

**The condition:** a `gpui_platform_macos` release whose `accesskit_macos` requirement admits
0.27.2 or newer — and that GPUI Kit actually selects. Today the newest is 0.3.0, requiring
`^0.26.0`. To check:

```sh
curl -s https://index.crates.io/gp/ui/gpui_platform_macos | python3 -c 'import sys, json
for line in sys.stdin:
    d = json.loads(line)
    print(d["vers"], [x["req"] for x in d["deps"] if x["name"] == "accesskit_macos"])'
```

After a GPUI bump has moved the lockfile, `cargo tree --locked -i accesskit_macos` shows which
adapter is selected; if it is 0.27 or newer, cargo also warns that the `accesskit_macos` patch
"was not used in the crate graph" — the 0.26.3 patch can no longer apply. (A 0.26.x release
carrying PR 835 would equally retire it; none exists today.)

**To remove it:** delete `patches/accesskit_macos/`, the `[patch.crates-io]` entries in `Cargo.toml`
and `repro/Cargo.toml` and the workspace exclusion, rebuild both roots with `--locked`, and review
both lockfile diffs. Then, before landing, all of the following must pass on a real Mac:

1. **The crash repro** above, plus the same sequence typing Telex `tieengs vieetj` (expect
   `tiếng việt` both times), plus a tray **Quit** with a typed editor still open — each with the
   process alive after every close and exit 0 on quit.
2. **Repeated cycles**: ten close/reopen cycles in one process, alternating red close and Cmd-W,
   typing in every cycle.
3. **The leak retest** root `AGENTS.md` asks for on every GPUI bump: `repro/`'s three-cycle
   same-PID `footprint` run, **with its control** still showing the staircase, and dodo's own
   window closed and reopened three times in one process.

## Evidence for the patch

macOS 27.2.1 arm64 (Apple Silicon), one 1920×1280-point display at 2×, Rust 1.100.0, locked debug
builds, isolated app data, driven by synthetic input. 2026-12-16.

| Check | Build | Result |
|---|---|---|
| Crash repro (red close, tray reopen, Cmd-W after typing) | `32de5b3` unpatched | exit 134, `NSRangeException` |
| Crash repro | pre-upgrade `3d63a38` | survived, quit exit 0 |
| Crash repro | patched | survived both closes, quit exit 0 |
| Telex repro | patched | `tiếng việt` in both cycles, survived, quit exit 0 |
| Tray quit with a typed editor open | patched | exit 0 |
| Ten cycles, alternating red close and Cmd-W, typing each time | patched | ten distinct windows, alive after every close, quit exit 0 |
| `repro/` control: `gpui-pre-macos` 0.3.4 with `removeFromSuperview` reverted (runtime shader compilation, as this Mac lacks the standalone Metal compiler) | — | IOSurface after close 7648 KB / 15 MB / 22 MB — the staircase |
| `repro/`, official backend + this patch | patched | 0 B / 0 B / 0 B |
| dodo's own window: Cmd-W, then the tray's Open Dodo, three times in one process | patched | IOSurface 18 MB open, 0 B after each close; physical footprint 53 → 33 → 54 → 34 → 54 → 34 MB |

The detachable tool windows built on top of this were measured the same way; see
`docs/detachable-tabs.md`.
