//! The Docker/Podman management module: Docker Desktop's container workflows in
//! dodo's own design system.
//!
//! **This is a *feature* crate.** It was `src/docker/` until 2026-08-15, when
//! it moved out whole, following the shape `dodo-cleaner` set: the binary
//! links it and names exactly three items — [`DockerPage`], [`DockerView`] and
//! [`init`] — while `main.rs` aliases the crate back to `crate::docker`, so no
//! call site on either side of the seam changed. Its outbound edges were only
//! the three kernel crates (`dodo-app-icon`, `dodo-i18n`, `dodo-paths`), which
//! is what made it extractable at all, and `layout.rs` was its only inbound
//! one. `Cargo.toml` says why each remaining dependency is there. Two seams
//! exist only because of the move: [`paths`] supplies the one impure input
//! `dodo_paths`' pure rules take, and the `app_icon` / `i18n` aliases below
//! keep `crate::app_icon::AppIcon` and `crate::i18n::t` spelled as they were.
//!
//! **The module declarations below say `pub(crate)`, and that is not a
//! narrowing.** Inside a binary crate `pub` already meant "reachable from dodo
//! and nowhere else"; spelling it `pub(crate)` here is what keeps that true
//! now that there is an outside.
//!
//! **27 of the 43 files here name no UI framework**, and that is a contract
//! rather than an accident: `models`, `services` and `state` are tested with
//! no `App` and no frame.
//!
//! It talks to the Docker Engine API (equally, Podman's and Kiri's
//! Docker-compatible sockets) and is the second tool to outgrow one file, so it copies the
//! `api_explorer` layout exactly:
//!
//! - [`models`] — plain data, no GPUI, no `bollard`, unit tested: the container
//!   row, its status, port and relative-time formatting, and the CPU-percent
//!   maths.
//! - [`services`] — the [`DockerEngine`](services::DockerEngine) trait and its
//!   `bollard` implementation. The one place that may name `bollard`, mirroring
//!   how `api_explorer::services::http` is the only place that names `reqwest`.
//!   Also the one place a tokio runtime lives; every call is blocking-by-contract
//!   and runs on GPUI's background executor.
//! - [`state`] — the Containers store, the generic list store, the selection
//!   model and the detail surfaces' load status, all plain data.
//! - [`components`] — the reusable `Toolbar`, `LoadingSkeleton`, `EmptyState`
//!   and `ErrorState`, generic so every page reuses them. Tags, tabs and the
//!   search field are `dodo-ui`'s.
//! - [`views`] — [`DockerView`](views::DockerView), which owns the toolbar row
//!   with its page switcher and the pages it switches between, the pages
//!   themselves, and the read-only detail surface they share — the Containers
//!   drawer, and a dialog on the other three. The sidebar has one flat Docker
//!   row; the switcher is the module's own navigation.
//!
//! # What each round shipped
//!
//! Rounds 1–2 ship Containers in full: the table, then compose grouping
//! ([`state::grouping`]), the multi-filter popover ([`state::filters`]) and bulk
//! actions over the selection. Round 3 replaces the Images, Volumes and Networks
//! placeholder pages with real list pages: `models::{image,volume,network}` rows
//! (plus the shared `models::size` formatting and the `models::usage` "containers
//! using" derivation), one generic store [`state::resource`], and the
//! [`views`](views) siblings, all switched to by the same
//! [`DockerPage`](views::DockerPage) the rail drives. Round 4 adds
//! background polling ([`POLL_INTERVAL`], the incremental merges in
//! [`state::diff`]), keyboard row navigation ([`state::focus`]) and the row
//! context menus, both routed through the actions below.
//!
//! Round 5 turns the two highest-value placeholders into real, read-only
//! surfaces:
//!
//! - **Inspect**, for all four resource types. Four engine endpoints
//!   ([`services::DockerEngine::inspect_container`] and its three siblings), one
//!   model ([`models::inspect`], which reduces the response *as JSON* so every
//!   field rule is testable without a daemon), one surface
//!   ([`views::detail`]) shared by the four pages: key fields plus
//!   the engine's own JSON in the highlighted code editor.
//! - **Container logs**, a bounded non-following tail
//!   ([`services::DockerEngine::container_logs`], reassembled by [`models::logs`])
//!   on the same surface.
//!
//! Round 6 — the last — reshapes how that surface is reached and makes it
//! properly modal:
//!
//! - **The row's identifying cell opens it.** The per-row eye icon (all four
//!   pages) and logs icon (Containers) are gone; the Name / Repository cell is
//!   the click target ([`views::widgets::name_cell`]), `enter` on the highlighted
//!   row is the keyboard route ([`DockerOpenDetail`]), and both context menus
//!   keep their Inspect / View Logs items. Only the detail-opening icons went —
//!   the lifecycle icons, checkboxes and bulk actions are untouched.
//! - **Inspect and Logs are two tabs of one dialog** for a container, each
//!   fetched the first time it is shown ([`state::detail::DetailTabs`]). The
//!   three single-surface kinds render no tab strip at all.
//! - **It is a `window.open_dialog`, not an overlay in the page.** The old
//!   in-page scrim could not block clicks — read
//!   [`views::detail`]'s module doc for why, and for why
//!   `settings::open`'s pattern is the one followed here.
//!
//! Round 7 adds a fifth rail page unrelated to the connected engine's own
//! resources: [`views::runtime::RuntimesView`] automatically detects the
//! container runtimes/daemons on the host machine itself — Docker, Kiri, Podman
//! Machine, Kubernetes, containerd — and offers Start/Stop per row.
//! [`services::runtime`] is a second, independent backend beside
//! [`services::DockerEngine`]: it shells out to each tool's own CLI
//! (`docker`, `kiri`, `podman`, `kubectl`, `systemctl`) rather than talking to
//! `bollard`, because it answers "what is installed and running on this
//! machine" rather than "what does the connected engine report". Kubernetes
//! is deliberately read-only — there is no Start/Stop command correct for
//! every local-cluster provider — and `services::runtime`'s module doc
//! records the platform gaps the others carry (Podman Machine has no
//! meaning on Linux; containerd has no standalone system service on macOS or
//! Windows).
//!
//! # The redesign
//!
//! The screen was then re-laid out to the app-wide redesign without changing
//! what it does: one toolbar row (a segmented page switcher with row counts,
//! Containers' All / Running / Stopped segment, the page's controls and the
//! connected engine's tag — [`views::docker`]); compact tables; a CPU / Mem
//! column whose memory half comes off the stats frame the CPU sweep already
//! reads ([`models::stats::Usage`]); and, on Containers, a Logs / Inspect / Env
//! **drawer** beside the table in place of the detail dialog
//! ([`views::containers`]'s module doc). The engine's identity and version
//! ([`models::engine`]) also feed the shell's status bar.
//!
//! # What is still a placeholder, and where it plugs in
//!
//! These are deliberately disabled controls with a "Coming soon" label, not
//! omissions — each one is a round of its own:
//!
//! - **Open Terminal / Exec** (container context menu). The largest: an
//!   interactive PTY needs `bollard`'s `create_exec`/`start_exec` and a
//!   *bidirectional* stream, so unlike every other call it does not fit
//!   [`services`]' blocking-by-contract shape. It would render in
//!   [`views::detail`] the way Logs does, over a writable stream.
//! - **Create container** (Containers toolbar and empty state) and **Pull** /
//!   **Build** (Images toolbar). Ordinary blocking additions to
//!   [`services::DockerEngine`] (`create_container`, `create_image`,
//!   `build_image`) plus a form; the progress stream a pull reports is the only
//!   novel part.
//! - **Stats beyond live CPU% and memory** (container context menu). The
//!   per-row sweep in [`views::containers`] already reads the full stats frame
//!   ([`models::stats`]); network and block IO are more fields off that same
//!   frame, and a history would need a ring buffer in the store.
//! - **Favorites** (filter popover). A persisted set of container ids; the
//!   predicate seam is [`state::filters`], the persistence seam is the API
//!   Explorer's `DiskCollectionStore`.
//!
//! Log *following*, log filtering and ANSI colour rendering (the codes are
//! stripped today) are noted as future work in [`models::logs`], where the
//! reassembly they would build on lives.

// The icon set and the string catalogue are kernel crates, aliased here for
// exactly the reason `main.rs` aliases them: every call site in this crate
// still reads `crate::app_icon::AppIcon` and `crate::i18n::{docker, t}`,
// unchanged by the move out of the binary.
use dodo_app_icon as app_icon;
use dodo_i18n as i18n;

pub(crate) mod components;
pub(crate) mod models;
pub mod paths;
pub(crate) mod services;
pub(crate) mod state;
pub(crate) mod views;

use std::time::Duration;

use gpui_kit::{App, KeyBinding, actions};

pub use models::port::PortMapping;
pub use models::running::RunningContainer;
pub use views::{DockerPage, DockerView};

/// Every container running on the engine this tool connects to — Docker, Kiri or
/// a Podman machine — with its image, environment and ports. Empty when no
/// engine answers. Blocking: call it off the UI thread. The only entry point
/// another tool reaches, through `main.rs`; see [`models::running`].
pub fn running_containers() -> Vec<RunningContainer> {
    services::engine::BollardEngine::new()
        .running_containers()
        .unwrap_or_default()
}

/// How often the active Docker page re-lists its data in the background, without
/// the user pressing Refresh. Five seconds is Docker Desktop's own list cadence:
/// brisk enough that a container starting or stopping shows up on its own within
/// a beat, slow enough that dozens of rows (each Containers tick also re-measures
/// live CPU) never saturate the background executor. It is a constant rather than
/// a setting on purpose — see `dodo-docker-internals` — polling pauses whenever the Docker
/// section is not the visible view, so an idle cadence never runs.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// The key-binding context the Docker list pages establish on their root. Bindings
/// registered against it in [`init`] fire only while a Docker page holds focus, so
/// row navigation never leaks into another tool — the same scoping
/// `api_explorer`'s `ApiExplorer` context uses for its send shortcut.
pub(crate) const KEY_CONTEXT: &str = "DockerList";

actions!(
    dodo,
    [
        // Keyboard navigation on the list pages.
        DockerMoveUp,
        DockerMoveDown,
        DockerToggleSelect,
        DockerRefreshList,
        // The highlighted row's activate key: opens the detail dialog, the
        // keyboard equivalent of clicking the row's name.
        DockerOpenDetail,
        // Right-click context-menu actions. The lifecycle four mirror the row
        // buttons and act on the right-clicked row; Inspect and Logs open the
        // detail dialog on their respective tabs; Terminal and Stats are the
        // disabled "coming soon" placeholders (see the module doc).
        DockerContextStart,
        DockerContextStop,
        DockerContextRestart,
        DockerContextDelete,
        DockerContextInspect,
        DockerContextLogs,
        DockerContextTerminal,
        DockerContextStats,
    ]
);

/// Registers the Docker list pages' keyboard shortcuts, scoped to [`KEY_CONTEXT`]:
///
/// - `up` / `down` — move the highlighted row.
/// - `space` / `x` — toggle the highlighted row's selection (Containers only).
/// - `enter` — open the highlighted row's detail dialog.
/// - `cmd-r` — refresh the active page (manual Refresh, from the keyboard).
///
/// There is deliberately no `escape` binding here. The detail surface is now a
/// `gpui_kit::component` [`Dialog`](gpui_kit::component::dialog::Dialog), which binds
/// `escape` to its own `CancelDialog` in a context of its own and holds focus
/// while it is open — so dismissing it is the library's job, not this module's,
/// and a second binding would only be a way for the two to disagree.
///
/// Must run after `gpui_kit::component::init`, so a binding registered here wins the
/// tie at equal context depth — the same ordering rule `api_explorer::init` and
/// `settings::init` depend on. The arrow and space keys are only claimed by a
/// focused text input (the search box), whose deeper context takes them first, so
/// they drive row navigation everywhere else on the page. `enter` is *not* one of
/// those: a single-line `Input` propagates it, so each page's handler checks that
/// the list itself holds focus before acting on it.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", DockerMoveUp, Some(KEY_CONTEXT)),
        KeyBinding::new("down", DockerMoveDown, Some(KEY_CONTEXT)),
        KeyBinding::new("space", DockerToggleSelect, Some(KEY_CONTEXT)),
        KeyBinding::new("x", DockerToggleSelect, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", DockerOpenDetail, Some(KEY_CONTEXT)),
        KeyBinding::new("cmd-r", DockerRefreshList, Some(KEY_CONTEXT)),
    ]);
}
