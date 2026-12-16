---
name: dodo-build-validate
description: How to build, test and actually verify a change in dodo - the edition-2024/toolchain requirement, what the four git-sourced dependencies mean for first builds and for cargo update, the gpui glob-import that breaks #[test] and how to write unit tests anyway, and what can and cannot be checked without a human at the window. Load before running cargo for the first time in a session, before adding tests, when a build or `cargo test` fails oddly, or when asked whether a UI change works.
---

## Toolchain

`edition = "2024"` in `Cargo.toml` and `.rustfmt.toml`, and official GPUI 0.3 (under GPUI Kit
1.0) uses `std`'s `drop_guard`, so Rust **1.100 or newer** — an older `rustc` fails inside `gpui`
with `E0658 use of unstable library feature drop_guard`. There is no `rust-toolchain.toml`;
whatever `rustc` is on PATH is used. macOS is the only platform exercised so far. On macOS, 1.100
strips a release binary with the toolchain's own `rust-objcopy`, which needs the `llvm-tools`
component (`rustup component add llvm-tools`): without it cargo prints `stripping debug info with
rust-objcopy failed` as a *warning* and the binary is left unstripped.

## The GPUI stack comes from crates.io, pinned by `Cargo.lock`

`gpui-kit` 1.0 is the only GPUI-family crate dodo names; it brings `gpui-component`, `gpui-base`
and the official `gpui` 0.3.0 family (pinned exactly by the kit). The requirement is `"1.0"`, so
**`cargo update` would take the newest 1.x**, and GPUI Kit ships GPUI upgrades — with GPUI API
changes — in its minor releases. Update deliberately, alone, in its own commit, after reading the
kit's release notes; `docs/gpui-kit-1.0-migration.md` is the last such audit. A first build
compiles ~900 crates; budget tens of minutes and several GB in `target/`.

## Unit tests: `#[test]` resolves to gpui's macro, not std's

`cargo test` with any plain `#[test]` in a module that does `use gpui::*;` fails with
`recursion limit reached while expanding #[test]`, and raising `recursion_limit` turns that into
a rustc **SIGBUS** stack overflow inside `libgpui_macros`. This is not a broken toolchain.

Root cause: `gpui` re-exports `gpui_macros::test` (`pub use gpui_macros::{.., test};`). Every
dodo tool module starts with `use gpui::*;`, and `mod tests { use super::*; }` pulls that glob in,
so `#[test]` resolves to gpui's proc macro, which re-emits `#[test]` and recurses forever.

**Unit tests are perfectly viable** — just keep the glob out of the test module by importing what
you need by name:

```rust
#[cfg(test)]
mod tests {
    use super::{decode_hex, encode_hex};   // NOT `use super::*`

    #[test]
    fn hex_roundtrip() {
        assert_eq!(encode_hex(b"hi"), "6869");
        assert_eq!(decode_hex("6869").unwrap(), "hi");
    }
}
```

Verified: this compiles and runs (`test encoder_decoder::tests::hex_roundtrip ... ok`).
`#[::core::prelude::v1::test]` also works if you truly need `use super::*`. Use `#[gpui::test]`
deliberately when you want a `TestAppContext`, never by accident. There is no reason to reach for
a scratch crate to test pure logic.

The localization guards live in `crates/dodo-i18n/src/tests.rs` (`cargo test -p dodo-i18n`, which
compiles the catalogue alone and is the fast loop for a string change) and in `src/i18n_lint.rs`
(`cargo test i18n_lint`); see `dodo-i18n-text` for what they enforce. The pure, testable logic that is
still uncovered sits at the bottom of the tool modules — `encode_hex`, `decode_hex`,
`decode_base64`, `decode_url`, `split_jwt`, `JsonFormatter::pretty_print`.

## Verifying a change

```sh
cargo build       # type/borrow/trait errors — the only fully automated gate
cargo run         # opens a 900x620 centered window
```

`cargo build` is the real safety net here: the widget builders are strongly typed, so a
misused API is a compile error, and `Layout`'s `match self.active` is exhaustive. It cannot
catch layout collapse, an unmounted overlay layer (see `gpui-component-recipes`), a
silently-empty icon, or a theme colour with no contrast.

For a visual check without a human, `cargo run` in the background and then
`screencapture -x <path>.png` produces a usable full-screen grab on macOS — enough to confirm the
window opened, the sidebar rendered and the right pane is populated. Driving clicks
(open the Settings dialog, switch tools, type into an editor) is **not** automatable here; when a
change is only observable behind an interaction, say so and ask for a human pass rather than
claiming it verified.

Three things learned the hard way while screenshotting the API Explorer:

- **Capture the window, not the screen.** A full-screen grab catches whatever the human is
  doing. Get dodo's window id from `CGWindowListCopyWindowInfo` (a ~15-line `swift` script run
  with `/usr/bin/swift`, no project needed) and pass it to `screencapture -x -o -l<id>`.
- **An unfocused, occluded window returns a stale frame.** macOS does not refresh the backing
  store of a window nobody is looking at, so `-l` hands back the last frame it painted — which
  looks exactly like a hung UI. Capture within the first couple of seconds, while the freshly
  launched window is still frontmost, or you will "reproduce" bugs that do not exist.
- **`osascript`/System Events is unavailable** (no Apple Events permission), so the window
  cannot be raised or clicked programmatically. To see a state that needs interaction, add a
  temporary harness in `Layout::new` / a view constructor, screenshot, then revert it — and
  grep the tree afterwards to prove the harness is gone.

A `cargo run` left in the background is a live window on the human's desktop; they may resize or
click it, which shows up as an inexplicable layout change in a later capture. `pkill -f
"target/debug/dodo"` between runs.

`cargo fmt --check` currently **fails on pre-existing code** (`src/encoder_decoder.rs`,
`src/json_formatter.rs`, `src/layout.rs`). Do not treat that as regression from your change, and
do not reformat those files as a drive-by — it buries the real diff.
